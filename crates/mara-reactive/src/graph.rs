//! Dependency edges, marking on write, and pulling stale nodes up to date.
//!
//! A write marks direct subscribers `Dirty` and everything below them `Check`.
//! A `Check` node first updates its sources in the order it read them and only
//! runs if one of them really changed. That is what stops glitches, double
//! runs, and propagation past an equal memo value.

use std::cmp::Reverse;

use crate::runtime::{Context, Edge, Inner, Kind, Node, NodeId, Owner, Site, State, rt, try_rt};

impl Inner {
    /// Records that the running node read `source`.
    pub fn subscribe(&mut self, source: NodeId) {
        let Some((observer, epoch)) = self.observer else {
            return;
        };
        let Some([reader, read]) = self.nodes.get_disjoint_mut([observer, source]) else {
            return;
        };
        if read.read_epoch == epoch {
            return;
        }
        read.read_epoch = epoch;
        read.walk_through |= read.state != State::Clean;
        // Indices fit: 2^32 edges would not fit into memory.
        let at_reader = reader.sources.len() as u32;
        let at_source = read.subscribers.len() as u32;
        reader.sources.push(Edge {
            node: source,
            back: at_source,
        });
        read.subscribers.push(Edge {
            node: observer,
            back: at_reader,
        });
    }

    /// Drops every dependency of `id`.
    fn unsubscribe(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let mut sources = std::mem::take(&mut node.sources);
        while let Some(edge) = sources.pop() {
            // Disposed sources leave a null id behind, which is not found.
            let Some(source) = self.nodes.get_mut(edge.node) else {
                continue;
            };
            let at = edge.back as usize;
            source.subscribers.swap_remove(at);
            if let Some(moved) = source.subscribers.get(at).copied() {
                let list = if moved.node == id {
                    Some(&mut sources)
                } else {
                    self.nodes.get_mut(moved.node).map(|n| &mut n.sources)
                };
                if let Some(end) = list.and_then(|l| l.get_mut(moved.back as usize)) {
                    end.back = edge.back;
                }
            }
        }
        // Hand the allocation back: the node is likely to read as much again.
        if let Some(node) = self.nodes.get_mut(id) {
            node.sources = sources;
        }
    }

    /// Takes a node out of the graph. The caller drops it outside the borrow.
    pub fn remove_node(&mut self, id: NodeId) -> Option<Node> {
        // A live reader of `try_get` can now see a different result.
        self.mark(id);
        self.unsubscribe(id);
        let node = self.nodes.remove(id)?;
        for edge in &node.subscribers {
            // A hole instead of a removal keeps the reader's read order, which
            // decides what may be updated first.
            if let Some(end) = self
                .nodes
                .get_mut(edge.node)
                .and_then(|n| n.sources.get_mut(edge.back as usize))
            {
                end.node = NodeId::default();
            }
        }
        Some(node)
    }

    /// Marks everything that depends on `source` after its value changed.
    pub fn mark(&mut self, source: NodeId) {
        let Some(node) = self.nodes.get(source) else {
            return;
        };
        if node.subscribers.is_empty() {
            return;
        }
        let mut stack = std::mem::take(&mut self.mark_stack);
        stack.extend(node.subscribers.iter().map(|e| (e.node, State::Dirty)));
        let epoch = self.next_epoch();
        while let Some((id, level)) = stack.pop() {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            let was = node.state;
            node.state = was.max(level);
            // An already stale node has stale subscribers, except when flagged.
            let walk = was == State::Clean || (node.walk_through && node.walk_epoch != epoch);
            if !walk {
                continue;
            }
            node.walk_epoch = epoch;
            if node.kind == Kind::Effect {
                self.enqueue(id);
            } else {
                stack.extend(node.subscribers.iter().map(|e| (e.node, State::Check)));
            }
        }
        self.mark_stack = stack;
    }

    pub fn enqueue(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        if node.queued {
            return;
        }
        node.queued = true;
        let entry = (node.seq, id);
        // An effect joins the running round unless it already ran in it or is
        // newer than the round, which guarantees that every round ends.
        if self.flushing && node.seq < self.wave_max_seq && node.ran_wave != self.wave {
            self.current.push(Reverse(entry));
        } else {
            self.pending.push(entry);
        }
    }

    /// Flags stale memos above `id` so later writes still travel through them.
    pub fn poison_upstream(&mut self, id: NodeId) {
        let epoch = self.next_epoch();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let sources: Vec<NodeId> = node.sources.iter().map(|e| e.node).collect();
            for source in sources {
                if let Some(n) = self.nodes.get_mut(source)
                    && n.state != State::Clean
                    && n.walk_epoch != epoch
                {
                    n.walk_epoch = epoch;
                    n.walk_through = true;
                    stack.push(source);
                }
            }
        }
    }

    /// Gives up on updating a node without running it.
    pub fn abandon(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get_mut(id) {
            if node.kind == Kind::Effect {
                node.state = State::Clean;
            } else {
                node.walk_through = true;
            }
            self.poison_upstream(id);
        }
    }
}

fn state_of(id: NodeId) -> Option<State> {
    rt(|i| i.nodes.get(id).map(|n| n.state))
}

/// Brings a memo or effect up to date. `site` is the read that asked for it.
pub(crate) fn update(id: NodeId, site: Site) {
    let Some((state, running, created)) =
        rt(|i| i.nodes.get(id).map(|n| (n.state, n.running, n.created)))
    else {
        return;
    };
    assert!(
        !running,
        "memo created at {created} depends on itself: it was read at {site} while computing"
    );
    if state == State::Clean {
        return;
    }
    if state == State::Check {
        struct Abandon(NodeId);
        impl Drop for Abandon {
            fn drop(&mut self) {
                try_rt(|i| i.abandon(self.0));
            }
        }
        // Copied because updating a source may change the graph.
        let sources: Vec<NodeId> = rt(|i| {
            i.nodes
                .get(id)
                .map(|n| n.sources.iter().map(|e| e.node).collect())
                .unwrap_or_default()
        });
        let unwinding = Abandon(id);
        for source in sources {
            update(source, site);
            if state_of(id) != Some(State::Check) {
                break;
            }
        }
        std::mem::forget(unwinding);
    }
    match state_of(id) {
        Some(State::Dirty) => run(id),
        Some(State::Check) => rt(|i| {
            if let Some(node) = i.nodes.get_mut(id) {
                node.state = State::Clean;
                node.walk_through = false;
            }
        }),
        _ => {}
    }
}

struct RunGuard {
    id: NodeId,
    previous_effect: Option<NodeId>,
    completed: bool,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        try_rt(|i| {
            i.running -= 1;
            i.running_effect = self.previous_effect;
            let Some(node) = i.nodes.get_mut(self.id) else {
                return;
            };
            node.running = false;
            if self.completed {
                node.walk_through |= node.kind == Kind::Memo && node.state != State::Clean;
            } else if node.kind == Kind::Memo {
                // The next read must retry rather than return a stale value.
                node.state = State::Dirty;
                node.walk_through = true;
                i.poison_upstream(self.id);
            } else {
                i.abandon(self.id);
            }
        });
    }
}

/// Runs the closure of a memo or effect and collects its new dependencies.
fn run(id: NodeId) {
    let started = rt(|i| {
        let node = i.nodes.get_mut(id)?;
        let compute = node.compute.clone()?;
        let kind = node.kind;
        let old_scope = node.run_scope.take();
        node.state = State::Clean;
        node.walk_through = false;
        node.running = true;
        i.unsubscribe(id);
        i.running += 1;
        let previous = i.running_effect;
        if kind == Kind::Effect {
            i.running_effect = Some(id);
        }
        Some((compute, old_scope, previous))
    });
    let Some((compute, old_scope, previous_effect)) = started else {
        return;
    };
    let mut guard = RunGuard {
        id,
        previous_effect,
        completed: false,
    };
    if let Some(scope) = old_scope {
        crate::scope::dispose(scope);
    }
    // A cleanup of the previous run may have disposed this node.
    let epoch = rt(|i| i.nodes.contains_key(id).then(|| i.next_epoch()));
    if let Some(epoch) = epoch {
        let _context = Context::enter(Owner::Node(id), Some((id, epoch)));
        // Not borrowed elsewhere: a running node is never run again.
        let changed = (compute.borrow_mut())();
        if changed {
            rt(|i| i.mark(id));
        }
    }
    guard.completed = true;
}
