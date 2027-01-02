//! Merges nodes with equal functions.

use ferrite_aig::{Aig, Lit, Network};
use ferrite_sim::{Signature, mix};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Answer, Solver, Term};

/// Bounds on the work. They count steps and not time, so results do not depend on the machine.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Conflicts after which a proof is given up.
    pub conflicts: u32,
    /// The same once most proofs fail, as in multipliers, where hardly any succeed.
    pub few_conflicts: u32,
    /// Proofs that may fail beyond those that succeed before the limit goes down.
    pub patience: usize,
    /// Gates that two nodes may depend on. Larger questions are not asked.
    pub cone: usize,
    /// Counterexamples to collect before they are simulated.
    pub examples: usize,
    /// Simulations of counterexamples. Each takes time for the whole graph, and without a bound
    /// designs with many signals that are rarely 1 took quadratic time.
    pub splits: usize,
    /// Learned clauses, and also known nodes, after which a new solver is cheaper than the old one.
    pub solver: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            conflicts: 100,
            few_conflicts: 5,
            patience: 16,
            cone: 4000,
            examples: 8,
            splits: 64,
            solver: 4000,
        }
    }
}

/// A graph after sweeping, and what happened.
#[derive(Clone, Debug)]
pub struct Swept {
    /// The network. Nodes that were merged into others are still there, but nothing reads them.
    pub network: Network,
    /// Nodes that were merged into others.
    pub merged: usize,
    /// Questions that showed a difference.
    pub different: usize,
    /// Questions that were given up.
    pub undecided: usize,
}

/// Merges nodes that are equal to an earlier node or its inverse. `signatures` has the candidates.
#[must_use]
pub fn sweep(network: &Network, signatures: &[Signature], limits: Limits) -> Swept {
    let mut sweeper = Sweeper::new(&network.aig, signatures, limits);
    sweeper.run();
    let (map, prover) = (sweeper.map, sweeper.prover);
    let out = network.with_logic(prover.aig, &map);
    Swept {
        network: out,
        merged: sweeper.merged,
        different: sweeper.different,
        undecided: sweeper.failed + sweeper.refused,
    }
}

struct Sweeper<'a> {
    old: &'a Aig,
    limits: Limits,
    /// Key of each node. Nodes with equal keys may be equal.
    keys: Vec<u64>,
    inverted: Vec<bool>,
    /// Nodes that share their key with others, in rising order.
    members: Vec<u32>,
    /// The node with each key that others are compared with: the shallowest one so far.
    first: FxHashMap<u64, u32>,
    /// Each old node in the new graph.
    map: Vec<Lit>,
    prover: Prover,
    /// Inputs for which a question found a difference.
    examples: Vec<Vec<bool>>,
    splits: usize,
    /// Keys of nodes that turned out to differ.
    wrong: FxHashSet<u64>,
    merged: usize,
    different: usize,
    /// Proofs that reached their limit.
    failed: usize,
    /// Questions that were too large to ask.
    refused: usize,
}

impl<'a> Sweeper<'a> {
    fn new(old: &'a Aig, signatures: &[Signature], limits: Limits) -> Self {
        let keys: Vec<u64> = signatures.iter().map(|signature| signature.sum).collect();
        let mut counts: FxHashMap<u64, u32> = FxHashMap::default();
        for &key in &keys {
            *counts.entry(key).or_default() += 1;
        }
        let members = (0..old.len() as u32).filter(|&node| counts[&keys[node as usize]] > 1);
        Self {
            old,
            limits,
            inverted: signatures.iter().map(|signature| signature.inverted).collect(),
            members: members.collect(),
            keys,
            first: FxHashMap::default(),
            map: vec![Lit::FALSE; old.len()],
            prover: Prover::default(),
            examples: Vec::new(),
            splits: 0,
            wrong: FxHashSet::default(),
            merged: 0,
            different: 0,
            failed: 0,
            refused: 0,
        }
    }

    fn run(&mut self) {
        let mut members = std::mem::take(&mut self.members).into_iter().peekable();
        let all: Vec<u32> = members.clone().collect();
        for node in 0..self.old.len() as u32 {
            if let Some(gate) = self.old.fanins(node) {
                let [a, b] = gate.map(|lit| self.map[lit.node() as usize].flip(lit.inverted()));
                self.map[node as usize] = self.prover.aig.and(a, b);
            } else if node > 0 {
                self.map[node as usize] = self.prover.aig.copy_input(self.old, node, &self.map);
            }
            if members.next_if_eq(&node).is_some() {
                self.visit(node, &all);
            }
        }
    }

    /// Tries to merge a node into the shallowest one with the same key.
    fn visit(&mut self, node: u32, all: &[u32]) {
        loop {
            let first = *self.first.entry(self.keys[node as usize]).or_insert(node);
            if first == node || self.old.fanins(node).is_none() {
                return;
            }
            let flip = self.inverted[first as usize] != self.inverted[node as usize];
            let (target, own) = (self.map[first as usize].flip(flip), self.map[node as usize]);
            if target == own {
                return;
            }
            // Merging into a deeper node would save area and cost delay. Later nodes can still merge
            // into this one.
            if self.prover.aig.lit_level(target) > self.prover.aig.lit_level(own) {
                self.first.insert(self.keys[node as usize], node);
                return;
            }
            // Without more simulations, a key that was wrong once stays wrong.
            if self.splits == self.limits.splits && self.wrong.contains(&self.keys[node as usize]) {
                return;
            }
            let Some(answer) = self.ask(target, own) else {
                self.refused += 1;
                return;
            };
            match answer {
                Answer::Impossible => {
                    self.map[node as usize] = target;
                    self.merged += 1;
                    return;
                }
                Answer::Unknown => {
                    self.failed += 1;
                    return;
                }
                Answer::Possible => {
                    self.different += 1;
                    self.wrong.insert(self.keys[node as usize]);
                    if self.splits == self.limits.splits {
                        return;
                    }
                    self.examples.push(self.prover.example());
                    if self.examples.len() < self.limits.examples {
                        return;
                    }
                    self.split(node, all);
                }
            }
        }
    }

    /// Asks whether two literals can differ. Returns `None` if that is too much work.
    fn ask(&mut self, a: Lit, b: Lit) -> Option<Answer> {
        let limits = &self.limits;
        let hopeless = self.failed > self.merged + limits.patience;
        let conflicts = if hopeless { limits.few_conflicts } else { limits.conflicts };
        self.prover.start(limits.solver);
        self.prover.find_cone([a, b], limits.cone).then(|| self.prover.equal(a, b, conflicts))
    }

    /// Simulates the examples, so that the nodes they tell apart get different keys.
    fn split(&mut self, node: u32, all: &[u32]) {
        self.splits += 1;
        let count = self.examples.len();
        let words: Vec<u64> = (0..self.old.inputs().len())
            .map(|input| {
                (0..64).fold(0, |word, place| {
                    // Beside the examples themselves, try some that are similar.
                    let change = place >= count && mix(mix(input as u32) ^ place as u32) % 16 == 0;
                    // An example lacks the inputs that came after its question.
                    let example = self.examples[place % count].get(input).copied();
                    let bit = example.unwrap_or_else(|| mix(input as u32 ^ place as u32) & 1 == 1);
                    word | u64::from(bit != change) << place
                })
            })
            .collect();
        self.examples.clear();
        let values = self.old.simulate(&words);
        self.first.clear();
        for &member in all {
            let at = member as usize;
            let value = if self.inverted[at] { !values[at] } else { values[at] };
            self.keys[at] =
                (self.keys[at].rotate_left(5) ^ value).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if member < node {
                let level = |node: u32| self.prover.aig.lit_level(self.map[node as usize]);
                let first = self.first.entry(self.keys[at]).or_insert(member);
                if level(member) < level(*first) {
                    *first = member;
                }
            }
        }
    }
}

/// Answers questions about the new graph.
#[derive(Default)]
struct Prover {
    aig: Aig,
    solver: Solver,
    /// The variable of each node, where it has one.
    variables: Vec<Option<u32>>,
    /// The nodes that have one.
    known: Vec<u32>,
    /// Nodes that the last question depends on, and their variables.
    cone: Vec<u32>,
    relevant: Vec<u32>,
    /// The number of the last question that reached each node.
    reached: Vec<u32>,
    questions: u32,
}

impl Prover {
    /// Prepares for a question, with a new solver if the old one holds more than `limit`.
    fn start(&mut self, limit: usize) {
        if self.solver.learned() > limit || self.known.len() > limit {
            self.solver = Solver::default();
            for node in self.known.drain(..) {
                self.variables[node as usize] = None;
            }
        }
        self.variables.resize(self.aig.len(), None);
        self.reached.resize(self.aig.len(), 0);
    }

    /// Whether two literals, whose cone was found, can differ. Gives up after `limit` conflicts.
    fn equal(&mut self, a: Lit, b: Lit, limit: u32) -> Answer {
        self.add_cone();
        // Node 0 is the constant 0 and has no variable. A literal differs from a constant if it has
        // the other value.
        let questions = match (a.node(), b.node()) {
            (0, 0) => return Answer::Unknown,
            (0, _) => vec![vec![self.term(b.flip(a.inverted()))]],
            (_, 0) => vec![vec![self.term(a.flip(b.inverted()))]],
            _ => {
                let (a, b) = (self.term(a), self.term(b));
                vec![vec![a, !b], vec![!a, b]]
            }
        };
        for assumed in questions {
            let answer = self.solver.solve(&assumed, &self.relevant, limit);
            if answer != Answer::Impossible {
                return answer;
            }
        }
        Answer::Impossible
    }

    fn term(&self, lit: Lit) -> Term {
        Term::new(self.variables[lit.node() as usize].unwrap_or(0), lit.inverted())
    }

    /// Collects what two literals depend on. Returns whether these are at most `limit` nodes.
    fn find_cone(&mut self, roots: [Lit; 2], limit: usize) -> bool {
        self.questions += 1;
        self.cone.clear();
        let mut stack = roots.map(Lit::node).to_vec();
        while let Some(node) = stack.pop() {
            if node == 0 || self.reached[node as usize] == self.questions {
                continue;
            }
            self.reached[node as usize] = self.questions;
            self.cone.push(node);
            if self.cone.len() > limit {
                return false;
            }
            stack.extend(self.aig.fanins(node).into_iter().flatten().map(Lit::node));
        }
        true
    }

    /// Gives the solver what it does not know yet of the cone.
    fn add_cone(&mut self) {
        self.cone.sort_unstable();
        self.relevant.clear();
        for at in 0..self.cone.len() {
            let node = self.cone[at];
            if self.variables[node as usize].is_none() {
                let variable = self.solver.add_variable();
                self.variables[node as usize] = Some(variable);
                self.known.push(node);
                if let Some([a, b]) = self.aig.fanins(node) {
                    let (both, a, b) = (Term::new(variable, false), self.term(a), self.term(b));
                    self.solver.add_clause(&[!both, a]);
                    self.solver.add_clause(&[!both, b]);
                    self.solver.add_clause(&[both, !a, !b]);
                }
            }
            self.relevant.extend(self.variables[node as usize]);
        }
    }

    /// The inputs of the last question, for which its literals differ.
    fn example(&self) -> Vec<bool> {
        let inputs = self.aig.inputs().iter().map(|&node| {
            let reached = self.reached[node as usize] == self.questions;
            match self.variables[node as usize].filter(|_| reached) {
                Some(variable) => self.solver.value(variable),
                None => mix(node ^ self.questions) & 1 == 1,
            }
        });
        inputs.collect()
    }
}
