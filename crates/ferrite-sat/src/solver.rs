//! A SAT solver that learns clauses from conflicts.
//!
//! It is made for questions about circuits. Each variable is a signal whose clauses define it from
//! earlier signals. A question then only needs values for the signals that it depends on, as the
//! rest can always follow from them. The search counts conflicts and never looks at a clock, so the
//! same questions give the same answers everywhere.

use std::collections::BinaryHeap;

/// A variable, possibly inverted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Term(u32);

impl Term {
    /// A variable, inverted if `inverted`.
    #[must_use]
    pub fn new(variable: u32, inverted: bool) -> Self {
        Self(variable * 2 + u32::from(inverted))
    }

    /// The variable.
    #[must_use]
    pub fn variable(self) -> u32 {
        self.0 / 2
    }

    fn inverted(self) -> bool {
        self.0 & 1 == 1
    }

    fn at(self) -> usize {
        self.0 as usize
    }
}

impl std::ops::Not for Term {
    type Output = Self;

    fn not(self) -> Self {
        Self(self.0 ^ 1)
    }
}

/// Result of a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// There are values that fit, which [`Solver::value`] tells.
    Possible,
    /// No values fit.
    Impossible,
    /// The limit came first.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Free,
    True,
    False,
}

/// A clause that may act when one of its first two terms becomes false.
#[derive(Clone, Copy, Debug)]
struct Watch {
    clause: u32,
    /// Another term of the clause. If it is true, the clause needs no look.
    other: Term,
}

const NO_REASON: u32 = u32::MAX;
const FIRST_RESTART: u32 = 100;
/// How much each conflict counts more than the one before.
const GROWTH: f64 = 1.0 / 0.95;
const MAX_ACTIVITY: f64 = 1e100;

/// The solver.
#[derive(Debug, Default)]
pub struct Solver {
    terms: Vec<Term>,
    /// Where each clause starts in `terms`, and how long it is.
    clauses: Vec<(u32, u32)>,
    learned: usize,
    /// Clauses to look at when a term becomes false, by that term.
    watches: Vec<Vec<Watch>>,
    /// By term.
    values: Vec<Value>,
    /// The values below are for each variable.
    levels: Vec<u32>,
    reasons: Vec<u32>,
    activity: Vec<f64>,
    /// The value it had last, which is tried first.
    last: Vec<bool>,
    seen: Vec<bool>,
    /// The number of the last question that the variable belongs to.
    question: Vec<u32>,
    questions: u32,
    /// Free variables of the question, the most active first. May hold outdated entries.
    heap: BinaryHeap<(u64, u32)>,
    increment: f64,
    trail: Vec<Term>,
    /// Where each level starts in `trail`.
    starts: Vec<usize>,
    next: usize,
    /// Whether the clauses alone are impossible.
    broken: bool,
}

impl Solver {
    /// Adds a variable and returns its number.
    pub fn add_variable(&mut self) -> u32 {
        let variable = self.levels.len() as u32;
        self.values.extend([Value::Free; 2]);
        self.watches.extend([Vec::new(), Vec::new()]);
        self.levels.push(0);
        self.reasons.push(NO_REASON);
        self.activity.push(0.0);
        self.last.push(false);
        self.seen.push(false);
        self.question.push(0);
        variable
    }

    /// Number of clauses learned so far.
    #[must_use]
    pub fn learned(&self) -> usize {
        self.learned
    }

    /// Adds a clause: at least one of the terms is true. No variable may be in it twice.
    pub fn add_clause(&mut self, clause: &[Term]) {
        self.back_to(0);
        if clause.iter().any(|term| self.values[term.at()] == Value::True) {
            return;
        }
        let free = clause.iter().filter(|term| self.values[term.at()] == Value::Free);
        let free: Vec<Term> = free.copied().collect();
        match free[..] {
            [] => self.broken = true,
            [only] => {
                self.assign(only, NO_REASON);
                self.broken |= self.propagate().is_some();
            }
            _ => {
                self.store(&free);
            }
        }
    }

    /// The value of a variable after [`Answer::Possible`], for variables of the question.
    #[must_use]
    pub fn value(&self, variable: u32) -> bool {
        self.values[Term::new(variable, false).at()] == Value::True
    }

    /// Asks whether all `assumed` terms can be true at once.
    ///
    /// `relevant` has all variables that the assumed ones depend on, with these themselves. The
    /// search gives up after `limit` conflicts.
    pub fn solve(&mut self, assumed: &[Term], relevant: &[u32], limit: u32) -> Answer {
        self.back_to(0);
        if self.broken {
            return Answer::Impossible;
        }
        self.questions += 1;
        self.increment = self.increment.max(1.0);
        self.heap.clear();
        for &variable in relevant {
            self.question[variable as usize] = self.questions;
            self.queue(variable);
        }
        let (mut conflicts, mut restart) = (0, FIRST_RESTART);
        loop {
            if let Some(clause) = self.propagate() {
                if self.starts.is_empty() {
                    self.broken = true;
                    return Answer::Impossible;
                }
                self.learn(clause);
                conflicts += 1;
                if conflicts >= limit {
                    return Answer::Unknown;
                }
                if conflicts >= restart {
                    restart += restart / 2;
                    self.back_to(0);
                }
                continue;
            }
            let wanted = match assumed.get(self.starts.len()) {
                Some(&term) if self.values[term.at()] == Value::False => {
                    return Answer::Impossible;
                }
                Some(&term) => term,
                None => match self.choose() {
                    Some(term) => term,
                    None => return Answer::Possible,
                },
            };
            self.starts.push(self.trail.len());
            // An assumed term that already holds still gets a level, to keep the count.
            if self.values[wanted.at()] == Value::Free {
                self.assign(wanted, NO_REASON);
            }
        }
    }

    fn queue(&mut self, variable: u32) {
        if self.question[variable as usize] == self.questions {
            // For numbers that are not negative, the bits have the same order.
            self.heap.push((self.activity[variable as usize].to_bits(), variable));
        }
    }

    fn choose(&mut self) -> Option<Term> {
        while let Some((_, variable)) = self.heap.pop() {
            let term = Term::new(variable, !self.last[variable as usize]);
            if self.values[term.at()] == Value::Free {
                return Some(term);
            }
        }
        None
    }

    fn store(&mut self, clause: &[Term]) -> u32 {
        let number = self.clauses.len() as u32;
        self.clauses.push((self.terms.len() as u32, clause.len() as u32));
        self.terms.extend_from_slice(clause);
        self.watches[clause[0].at()].push(Watch { clause: number, other: clause[1] });
        self.watches[clause[1].at()].push(Watch { clause: number, other: clause[0] });
        number
    }

    fn assign(&mut self, term: Term, reason: u32) {
        self.values[term.at()] = Value::True;
        self.values[(!term).at()] = Value::False;
        let variable = term.variable() as usize;
        self.levels[variable] = self.starts.len() as u32;
        self.reasons[variable] = reason;
        self.trail.push(term);
    }

    fn back_to(&mut self, level: usize) {
        let Some(&start) = self.starts.get(level) else { return };
        self.starts.truncate(level);
        for at in start..self.trail.len() {
            let term = self.trail[at];
            self.values[term.at()] = Value::Free;
            self.values[(!term).at()] = Value::Free;
            self.last[term.variable() as usize] = !term.inverted();
            self.queue(term.variable());
        }
        self.trail.truncate(start);
        self.next = start;
    }

    /// Follows all consequences. Returns a clause that cannot be true any more, if there is one.
    fn propagate(&mut self) -> Option<u32> {
        while let Some(&term) = self.trail.get(self.next) {
            self.next += 1;
            let gone = !term;
            let mut list = std::mem::take(&mut self.watches[gone.at()]);
            let mut conflict = None;
            let mut kept = 0;
            for at in 0..list.len() {
                let watch = list[at];
                if conflict.is_none() && self.values[watch.other.at()] != Value::True {
                    match self.visit(watch.clause, gone) {
                        Visit::Moved => continue,
                        Visit::Conflict => conflict = Some(watch.clause),
                        Visit::Stays(other) => {
                            list[kept] = Watch { clause: watch.clause, other };
                            kept += 1;
                            continue;
                        }
                    }
                }
                list[kept] = watch;
                kept += 1;
            }
            list.truncate(kept);
            self.watches[gone.at()] = list;
            if conflict.is_some() {
                self.next = self.trail.len();
                return conflict;
            }
        }
        None
    }

    /// Looks at a clause after the watched term `gone` became false.
    fn visit(&mut self, number: u32, gone: Term) -> Visit {
        let (start, len) = self.clauses[number as usize];
        let clause = &mut self.terms[start as usize..(start + len) as usize];
        if clause[0] == gone {
            clause.swap(0, 1);
        }
        let first = clause[0];
        if self.values[first.at()] == Value::True {
            return Visit::Stays(first);
        }
        if let Some(at) = (2..clause.len()).find(|&at| self.values[clause[at].at()] != Value::False)
        {
            clause.swap(1, at);
            let watched = clause[1];
            self.watches[watched.at()].push(Watch { clause: number, other: first });
            return Visit::Moved;
        }
        if self.values[first.at()] == Value::False {
            return Visit::Conflict;
        }
        self.assign(first, number);
        Visit::Stays(first)
    }

    /// Learns from a conflict, goes back, and follows the new clause.
    fn learn(&mut self, conflict: u32) {
        let (clause, level) = self.analyze(conflict);
        self.back_to(level as usize);
        self.increment *= GROWTH;
        let reason = if clause.len() > 1 {
            self.learned += 1;
            self.store(&clause)
        } else {
            NO_REASON
        };
        self.assign(clause[0], reason);
    }

    /// Finds the clause that explains a conflict with a single term of the current level, which
    /// comes first. The second term has the next highest level, which is returned too.
    fn analyze(&mut self, conflict: u32) -> (Vec<Term>, u32) {
        let current = self.starts.len() as u32;
        let mut others = Vec::new();
        let (mut reason, mut open, mut at) = (conflict, 0u32, self.trail.len());
        let first = loop {
            let (start, len) = self.clauses[reason as usize];
            for place in start as usize..(start + len) as usize {
                let term = self.terms[place];
                let variable = term.variable() as usize;
                // True terms are what the clause implied, and are explained by the others.
                if self.values[term.at()] == Value::True
                    || self.seen[variable]
                    || self.levels[variable] == 0
                {
                    continue;
                }
                self.seen[variable] = true;
                self.bump(variable);
                if self.levels[variable] == current {
                    open += 1;
                } else {
                    others.push(term);
                }
            }
            loop {
                at -= 1;
                if self.seen[self.trail[at].variable() as usize] {
                    break;
                }
            }
            let term = self.trail[at];
            self.seen[term.variable() as usize] = false;
            open -= 1;
            if open == 0 {
                break !term;
            }
            reason = self.reasons[term.variable() as usize];
        };
        let needed = others.iter().copied().filter(|&term| !self.is_implied(term));
        let mut clause: Vec<Term> = std::iter::once(first).chain(needed).collect();
        for term in others {
            self.seen[term.variable() as usize] = false;
        }
        let level_of = |term: &Term| self.levels[term.variable() as usize];
        let highest = (1..clause.len()).max_by_key(|&at| level_of(&clause[at]));
        let level = highest.map_or(0, |at| {
            clause.swap(1, at);
            level_of(&clause[1])
        });
        (clause, level)
    }

    /// Whether the other terms of a learned clause already imply this one.
    fn is_implied(&self, term: Term) -> bool {
        let reason = self.reasons[term.variable() as usize];
        if reason == NO_REASON {
            return false;
        }
        let (start, len) = self.clauses[reason as usize];
        self.terms[start as usize..(start + len) as usize].iter().all(|other| {
            let variable = other.variable() as usize;
            other.variable() == term.variable() || self.seen[variable] || self.levels[variable] == 0
        })
    }

    fn bump(&mut self, variable: usize) {
        self.activity[variable] += self.increment;
        if self.activity[variable] > MAX_ACTIVITY {
            for activity in &mut self.activity {
                *activity /= MAX_ACTIVITY;
            }
            self.increment /= MAX_ACTIVITY;
        }
    }
}

enum Visit {
    /// The clause watches another term now.
    Moved,
    /// It still watches the same term, and the given one is true.
    Stays(Term),
    Conflict,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn holds(clauses: &[Vec<(u32, bool)>], values: u32) -> bool {
        clauses.iter().all(|clause| clause.iter().any(|&(v, inv)| (values >> v & 1 == 1) != inv))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

        /// Random clauses over ten variables, asked several times with different assumptions.
        #[test]
        fn agrees_with_trying_all_values(
            clauses in prop::collection::vec(prop::collection::btree_map(0..10u32, any::<bool>(), 1..4), 1..55),
            questions in prop::collection::vec(prop::collection::btree_map(0..10u32, any::<bool>(), 0..4), 1..5),
        ) {
            let clauses: Vec<Vec<_>> = clauses.into_iter().map(|one| one.into_iter().collect()).collect();
            let mut solver = Solver::default();
            let all: Vec<u32> = (0..10).map(|_| solver.add_variable()).collect();
            for clause in &clauses {
                let terms: Vec<Term> = clause.iter().map(|&(v, inv)| Term::new(v, inv)).collect();
                solver.add_clause(&terms);
            }
            for question in questions {
                let assumed: Vec<Term> = question.iter().map(|(&v, &inv)| Term::new(v, inv)).collect();
                let fits = |values: u32| {
                    holds(&clauses, values) && question.iter().all(|(&v, &inv)| (values >> v & 1 == 1) != inv)
                };
                match solver.solve(&assumed, &all, u32::MAX) {
                    Answer::Possible => {
                        let values = all.iter().fold(0, |sum, &v| sum | u32::from(solver.value(v)) << v);
                        prop_assert!(fits(values));
                    }
                    Answer::Impossible => prop_assert!(!(0..1024).any(fits)),
                    Answer::Unknown => prop_assert!(false, "there is no limit"),
                }
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 1500, ..ProptestConfig::default() })]

        /// A circuit that grows between questions, each of which only names what it depends on.
        #[test]
        fn answers_for_parts_of_a_growing_circuit(
            gates in prop::collection::vec(any::<(u32, u32, bool)>(), 1..60),
        ) {
            const INPUTS: usize = 6;
            let mut solver = Solver::default();
            let input = |at: usize| (0..64u64).fold(0, |word, row| word | (row >> at & 1) << row);
            // The values of each signal for all inputs, and the signals it depends on.
            let mut tables: Vec<u64> = (0..INPUTS).map(input).collect();
            let mut cones: Vec<u128> = (0..INPUTS).map(|at| 1 << at).collect();
            for _ in 0..INPUTS {
                solver.add_variable();
            }
            for (a, b, exclusive) in gates {
                let pick = |from: u32| Term::new(from / 2 % tables.len() as u32, from % 2 == 1);
                let table = |tables: &[u64], term: Term| {
                    tables[term.variable() as usize] ^ if term.inverted() { u64::MAX } else { 0 }
                };
                let (a, b) = (pick(a), pick(b));
                if a.variable() == b.variable() {
                    continue;
                }
                let out = Term::new(solver.add_variable(), false);
                let (left, right) = (table(&tables, a), table(&tables, b));
                if exclusive {
                    for clause in [[!out, a, b], [!out, !a, !b], [out, !a, b], [out, a, !b]] {
                        solver.add_clause(&clause);
                    }
                    tables.push(left ^ right);
                } else {
                    for clause in [&[!out, a][..], &[!out, b], &[out, !a, !b]] {
                        solver.add_clause(clause);
                    }
                    tables.push(left & right);
                }
                let parts = cones[a.variable() as usize] | cones[b.variable() as usize];
                cones.push(parts | 1 << out.variable());
                for other in [a, !b] {
                    let cone = cones[out.variable() as usize];
                    let relevant: Vec<u32> =
                        (0..tables.len() as u32).filter(|&at| cone >> at & 1 == 1).collect();
                    let rows = table(&tables, out) & table(&tables, other);
                    match solver.solve(&[out, other], &relevant, u32::MAX) {
                        Answer::Possible => {
                            // Some row must have exactly the values that were found.
                            let fits = relevant.iter().fold(rows, |rows, &at| {
                                rows & table(&tables, Term::new(at, !solver.value(at)))
                            });
                            prop_assert_ne!(fits, 0);
                        }
                        answer => {
                            prop_assert_eq!(answer, Answer::Impossible);
                            prop_assert_eq!(rows, 0);
                        }
                    }
                }
            }
        }
    }

    /// Seven pigeons do not fit into six holes, which needs many conflicts.
    #[test]
    fn hard_questions_end_at_the_limit_or_with_a_proof() {
        let build = || {
            let mut solver = Solver::default();
            let all: Vec<u32> = (0..42).map(|_| solver.add_variable()).collect();
            let sits = |pigeon: u32, hole: u32| Term::new(pigeon * 6 + hole, false);
            for pigeon in 0..7 {
                let holes: Vec<Term> = (0..6).map(|hole| sits(pigeon, hole)).collect();
                solver.add_clause(&holes);
                for other in 0..pigeon {
                    for hole in 0..6 {
                        solver.add_clause(&[!sits(pigeon, hole), !sits(other, hole)]);
                    }
                }
            }
            (solver, all)
        };
        let (mut solver, all) = build();
        assert_eq!(solver.solve(&[], &all, 20), Answer::Unknown);
        assert_eq!(solver.solve(&[], &all, u32::MAX), Answer::Impossible);
        assert!(solver.learned() > 20);
    }
}
