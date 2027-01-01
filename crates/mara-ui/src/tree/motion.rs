//! Replacing the children of fragments, exit motion, and ticking animations.

use super::{NodeId, NodeKind, NodeUpdate, Slot, SlotIdentity, SlotState, Tree};
use crate::anim::Motion;
use crate::style::StateKind;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::time::Instant;

struct Child {
    state: SlotState,
    node: NodeId,
}

/// Removes the items at `indices`, which are in rising order.
fn drop_at<T>(items: &mut Vec<T>, indices: &[usize]) {
    let mut indices = indices.iter().peekable();
    let mut at = 0;
    items.retain(|_| {
        let drop = indices.next_if(|&&i| i == at).is_some();
        at += 1;
        !drop
    });
}

impl Tree {
    /// Takes the children the effect listed. What it no longer lists is removed,
    /// after its exit style where it has one.
    pub(crate) fn apply_slots(&mut self, id: NodeId, new_slots: Vec<Slot>) {
        // Rows of a virtual list come and go with scrolling, at once.
        let instant = self.reduced_motion
            || self
                .nodes
                .get(id)
                .and_then(|n| self.nodes.get(n.parent?))
                .is_some_and(|p| matches!(p.kind, NodeKind::VirtualList(_)));
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let NodeKind::Fragment { slots } = &mut node.kind else {
            return;
        };
        let old: Vec<Child> = std::mem::take(slots)
            .into_iter()
            .zip(std::mem::take(&mut node.children))
            .map(|(state, node)| Child { state, node })
            .collect();

        // A dropped child stays behind the listed one that preceded it.
        let listed: rustc_hash::FxHashSet<u64> = new_slots.iter().map(|s| s.id).collect();
        let mut current: FxHashMap<u64, Child> = FxHashMap::default();
        let mut others: Vec<(Option<u64>, Child)> = Vec::new();
        let mut anchor = None;
        for child in old {
            if !child.state.leaving && listed.contains(&child.state.id) {
                anchor = Some(child.state.id);
                current.insert(child.state.id, child);
            } else {
                others.push((anchor, child));
            }
        }

        // Where each identity waits among the dropped, so that finding the
        // ones coming back does not scan them all for every new child.
        let mut waiting: FxHashMap<SlotIdentity, VecDeque<usize>> = FxHashMap::default();
        for (index, (_, child)) in others.iter().enumerate() {
            waiting
                .entry(child.state.identity.clone())
                .or_default()
                .push_back(index);
        }
        let mut others: Vec<Option<(Option<u64>, Child)>> = others.into_iter().map(Some).collect();

        let mut next = Vec::with_capacity(new_slots.len());
        for slot in new_slots {
            match slot.new {
                None => next.extend(current.remove(&slot.id)),
                Some(new) => {
                    if let Some(replaced) = current.remove(&slot.id) {
                        self.unmount(replaced.node);
                        replaced.state.scope.dispose();
                    }
                    // A later run of the effect may already have dropped it.
                    if !new.scope.is_alive() {
                        continue;
                    }
                    let node = self.mount((new.build)(), id, new.scope);
                    if new.quiet {
                        for n in self.subtree(node) {
                            if let Some(n) = self.nodes.get_mut(n) {
                                n.no_enter = true;
                            }
                        }
                    }
                    if !self.reduced_motion
                        && let Some(index) =
                            waiting.get_mut(&new.identity).and_then(VecDeque::pop_front)
                        && let Some((_, gone)) = others.get_mut(index).and_then(Option::take)
                    {
                        self.resume(gone.node, node);
                        self.unmount(gone.node);
                        gone.state.scope.dispose();
                    }
                    next.push(Child {
                        state: SlotState {
                            id: slot.id,
                            identity: new.identity,
                            scope: new.scope,
                            leaving: false,
                        },
                        node,
                    });
                }
            }
        }
        let mut others: Vec<(Option<u64>, Child)> = others.into_iter().flatten().collect();
        // Listed but never taken, which a dead scope can cause.
        others.extend(current.into_values().map(|c| (None, c)));

        let mut staying: Vec<Option<Child>> = Vec::new();
        // The leaving children that follow each listed one, in order.
        let mut behind: FxHashMap<Option<u64>, Vec<usize>> = FxHashMap::default();
        for (anchor, mut child) in others {
            if !child.state.leaving {
                // The effect has disposed it already; this is for dead scopes.
                child.state.scope.dispose();
                if instant || !self.has_exit(child.node) {
                    self.unmount(child.node);
                    continue;
                }
                child.state.leaving = true;
                self.begin_exit(child.node);
                self.leaving.insert(id);
            }
            behind.entry(anchor).or_default().push(staying.len());
            staying.push(Some(child));
        }

        let mut ordered = Vec::with_capacity(next.len() + staying.len());
        let mut follow = |ordered: &mut Vec<Child>, staying: &mut [Option<Child>], after| {
            for index in behind.remove(&after).into_iter().flatten() {
                ordered.extend(staying[index].take());
            }
        };
        follow(&mut ordered, &mut staying, None);
        for child in next {
            let after = Some(child.state.id);
            ordered.push(child);
            follow(&mut ordered, &mut staying, after);
        }
        // Their anchor is gone.
        ordered.extend(staying.into_iter().flatten());

        if let Some(node) = self.nodes.get_mut(id) {
            node.children = ordered.iter().map(|c| c.node).collect();
            if let NodeKind::Fragment { slots } = &mut node.kind {
                *slots = ordered.into_iter().map(|c| c.state).collect();
            }
        }
        self.restructure(id);
    }

    pub(crate) fn subtree(&self, root: NodeId) -> Vec<NodeId> {
        let mut all = vec![root];
        let mut i = 0;
        while let Some(&id) = all.get(i) {
            if let Some(node) = self.nodes.get(id) {
                all.extend_from_slice(&node.children);
            }
            i += 1;
        }
        all
    }

    fn has_exit(&self, root: NodeId) -> bool {
        self.subtree(root).iter().any(|&id| {
            self.nodes
                .get(id)
                .is_some_and(|n| n.states.iter().any(|(k, _)| *k == StateKind::Exit))
        })
    }

    fn begin_exit(&mut self, root: NodeId) {
        for id in self.subtree(root) {
            if let Some(node) = self.nodes.get_mut(id) {
                node.exiting = true;
                if node.listed {
                    self.keep_picture(id);
                }
                self.mark_style(id);
            }
        }
    }

    /// Lets `new` start where the leaving `old` is, with its speed.
    fn resume(&mut self, old: NodeId, new: NodeId) {
        // A fragment has no style of its own to continue from.
        let Some(old) = self
            .nodes
            .get_mut(old)
            .filter(|n| !matches!(n.kind, NodeKind::Fragment { .. }))
        else {
            return;
        };
        let (computed, anim, placed, uses_parent_size) = (
            old.computed.clone(),
            old.anim.take(),
            old.placed,
            old.uses_parent_size,
        );
        if let Some(node) = self.nodes.get_mut(new)
            && !matches!(node.kind, NodeKind::Fragment { .. })
        {
            node.computed = computed;
            node.uses_parent_size = uses_parent_size;
            node.anim = anim;
            node.placed = placed;
            node.styled = true;
            node.resumed = true;
        }
    }

    /// Removes leaving children that have arrived. Returns whether any went.
    pub fn sweep_exits(&mut self) -> bool {
        if self.leaving.is_empty() {
            return false;
        }
        let mut removed_any = false;
        let fragments: Vec<NodeId> = self.leaving.iter().copied().collect();
        for id in fragments {
            let Some(NodeKind::Fragment { slots }) = self.nodes.get(id).map(|n| &n.kind) else {
                self.leaving.remove(&id);
                continue;
            };
            let children = self.nodes[id].children.clone();
            let done: Vec<usize> = slots
                .iter()
                .zip(&children)
                .enumerate()
                .filter(|(_, (slot, child))| {
                    slot.leaving
                        && self.subtree(**child).iter().all(|&n| {
                            self.nodes
                                .get(n)
                                .is_none_or(|n| !n.style_dirty && n.anim.is_none())
                        })
                })
                .map(|(i, _)| i)
                .collect();
            for &i in &done {
                self.unmount(children[i]);
            }
            if !done.is_empty()
                && let Some(node) = self.nodes.get_mut(id)
            {
                // One pass each: removing one at a time shifts the rest every
                // time, which a long list leaving at once would feel.
                drop_at(&mut node.children, &done);
                if let NodeKind::Fragment { slots } = &mut node.kind {
                    drop_at(slots, &done);
                }
            }
            let waiting = matches!(
                self.nodes.get(id).map(|n| &n.kind),
                Some(NodeKind::Fragment { slots }) if slots.iter().any(|s| s.leaving)
            );
            if !waiting {
                self.leaving.remove(&id);
            }
            if !done.is_empty() {
                removed_any = true;
                self.restructure(id);
            }
        }
        if removed_any {
            self.refresh_layout_children();
        }
        removed_any
    }

    /// Advances every running transition to `now`.
    pub fn tick(&mut self, now: Instant) {
        let running: Vec<NodeId> = self.animating.iter().copied().collect();
        for id in running {
            let Some(anim) = self.nodes.get_mut(id).and_then(|n| n.anim.as_mut()) else {
                self.animating.remove(&id);
                continue;
            };
            // During a delay nothing changes.
            if matches!(anim.motion(now), Motion::Waiting(_)) {
                continue;
            }
            anim.tick(now);
            self.mark_style(id);
            // A glide moves the picture without changing any style.
            self.forget_reach(id);
            self.paint_dirty = true;
        }
    }

    /// Notes which elements scripts are moving: those sent a new transform by
    /// the updates queued after the first `from`. `None` if nothing moves.
    pub fn drive(&mut self, from: Option<usize>) {
        if from.is_none() && self.driven.is_empty() {
            return;
        }
        let before = std::mem::take(&mut self.driven);
        if let Some(from) = from {
            let queue = self.queue.borrow();
            let moved = queue.iter().skip(from).filter_map(|(id, update)| {
                matches!(update, NodeUpdate::Setting { prop, .. } if prop.moves()).then_some(*id)
            });
            self.driven.extend(moved);
        }
        let changed: Vec<NodeId> = before.symmetric_difference(&self.driven).copied().collect();
        for id in changed {
            let driven = self.driven.contains(&id);
            if let Some(node) = self.nodes.get_mut(id) {
                node.driven = driven;
                self.forget_reach(id);
                self.paint_dirty = true;
            }
        }
    }

    pub fn motion(&self, now: Instant) -> Motion {
        self.animating
            .iter()
            .filter_map(|&id| self.nodes.get(id)?.anim.as_ref())
            .fold(Motion::Still, |m, anim| m.and(anim.motion(now)))
    }
}
