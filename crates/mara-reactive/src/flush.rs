//! Running queued effects until the graph is stable.

use std::cmp::Reverse;

use crate::runtime::{Inner, NodeId, Site, State, rt, try_rt};

/// Rounds in which an effect may run again before this counts as a cycle.
const MAX_ROUNDS: u32 = 100;

enum Step {
    Run(NodeId, Site),
    Done,
    Cycle(Vec<Site>),
}

impl Inner {
    fn next_step(&mut self, rounds: &mut u32, first_wave: u64) -> Step {
        loop {
            while let Some(Reverse((_, id))) = self.current.pop() {
                let Some(node) = self.nodes.get_mut(id) else {
                    continue;
                };
                node.queued = false;
                if node.state == State::Clean {
                    continue;
                }
                node.ran_wave = self.wave;
                return Step::Run(id, node.created);
            }
            if self.pending.is_empty() {
                return Step::Done;
            }
            *rounds += 1;
            if *rounds > MAX_ROUNDS {
                return Step::Cycle(self.abort_cycle(first_wave));
            }
            self.wave += 1;
            self.wave_max_seq = self.next_seq;
            self.current.extend(self.pending.drain(..).map(Reverse));
        }
    }

    /// Unqueues everything and returns where the culprits were created.
    fn abort_cycle(&mut self, first_wave: u64) -> Vec<Site> {
        let mut queued = std::mem::take(&mut self.pending);
        queued.sort_unstable();
        let mut writers = Vec::new();
        let mut others = Vec::new();
        for (_, id) in queued {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            node.queued = false;
            // Effects that only read are bystanders of the cycle.
            if node.wrote_wave >= first_wave {
                writers.push(node.created);
            } else {
                others.push(node.created);
            }
            self.abandon(id);
        }
        if writers.is_empty() {
            writers = others;
        }
        writers.truncate(3);
        writers
    }
}

struct Flushing;

impl Drop for Flushing {
    fn drop(&mut self) {
        try_rt(|i| {
            i.flushing = false;
            // Non-empty only when an effect panicked.
            i.pending
                .extend(i.current.drain().map(|Reverse(entry)| entry));
        });
    }
}

#[track_caller]
pub(crate) fn flush() {
    let shared = rt(|i| {
        if i.flushing || i.batch_depth > 0 || i.running > 0 || i.disposing > 0 {
            return None;
        }
        i.flushing = true;
        Some(i.shared.clone())
    });
    let Some(shared) = shared else {
        return;
    };
    let _flushing = Flushing;
    shared.apply_writes();
    let first_wave = rt(|i| i.wave + 1);
    let mut rounds = 0;
    loop {
        match rt(|i| i.next_step(&mut rounds, first_wave)) {
            Step::Run(id, created) => crate::graph::update(id, created),
            Step::Done => break,
            Step::Cycle(sites) => {
                let sites: Vec<String> = sites.iter().map(ToString::to_string).collect();
                panic!(
                    "reactive cycle: effects still triggered each other after {MAX_ROUNDS} \
                     rounds; effect created at {}",
                    sites.join(", and effect created at ")
                );
            }
        }
    }
}
