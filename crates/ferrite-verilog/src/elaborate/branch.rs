//! Conditions in procedures, and how the branches meet again.

use ferrite_ir::{Bits, Value};
use rustc_hash::FxHashSet;

use super::mask::Mask;
use super::process::{Layer, State};
use super::{Elaborator, Result, ScopeId};
use crate::syntax::tree::{Case, CaseKind, Expr, Stmt};

/// Patterns that are compared pair by pair.
const MAX_PAIRS: usize = 1024;

/// How the arms of a `case` match.
pub(super) struct Hits {
    /// One bit for each arm.
    pub(super) conditions: Vec<Value>,
    /// Whether at most one arm matches.
    pub(super) parallel: bool,
    /// Whether one arm always matches.
    pub(super) complete: bool,
}

/// A constant pattern: the bits that matter, and their values.
pub(super) struct Pattern {
    care: Bits,
    value: Bits,
}

impl Pattern {
    pub(super) fn new(kind: CaseKind, bits: &Bits) -> Self {
        let mut care = Bits::ones(bits.width());
        let mut value = Bits::zero(bits.width());
        for at in 0..bits.width() {
            let any = match kind {
                CaseKind::Plain => false,
                CaseKind::Z => bits.is_z(at),
                CaseKind::X | CaseKind::Inside => bits.get(at).is_none(),
            };
            if any {
                care.set(at, Some(false));
            } else {
                value.set(at, bits.get(at));
            }
        }
        Self { care, value }
    }

    /// Whether the pattern has an `x`, which no signal in hardware equals.
    fn is_impossible(&self) -> bool {
        !self.value.is_known()
    }

    fn excludes(&self, other: &Self) -> bool {
        !self.value.xor(&other.value).and(&self.care).and(&other.care).is_zero()
    }
}

impl<'a> Elaborator<'a> {
    pub(super) fn match_patterns(
        &mut self,
        kind: CaseKind,
        subject: &Expr,
        arms: &[&[Expr]],
        scope: ScopeId,
    ) -> Result<Hits> {
        if kind == CaseKind::Inside {
            let mut conditions = Vec::with_capacity(arms.len());
            for list in arms {
                conditions.push(self.is_inside(subject, list, scope)?);
            }
            return Ok(Hits { conditions, parallel: false, complete: false });
        }
        let (own_width, mut signed) = self.type_of(subject, scope)?;
        let mut width = own_width;
        for pattern in arms.iter().copied().flatten() {
            let (own, own_signed) = self.type_of(pattern, scope)?;
            width = width.max(own);
            signed &= own_signed;
        }
        let subject = self.eval(subject, scope, width, signed)?;
        let mut conditions = Vec::with_capacity(arms.len());
        let mut patterns = Vec::new();
        let mut constant = true;
        for (arm, list) in arms.iter().enumerate() {
            let mut any = self.out.graph.number(1, 0);
            for pattern in *list {
                let value = self.with_z(|this| this.eval(pattern, scope, width, signed))?;
                let bits = self.out.graph.constant_of(value).cloned();
                let hit = if let Some(bits) = bits {
                    let pattern = Pattern::new(kind, &bits);
                    let hit = self.match_constant(subject, &pattern);
                    patterns.push((arm, pattern));
                    hit
                } else {
                    constant = false;
                    self.out.graph.equal(subject, value)
                };
                any = self.out.graph.or(any, hit);
            }
            conditions.push(any);
        }
        patterns.retain(|(_, pattern)| !pattern.is_impossible());
        let parallel = constant && exclude_each_other(&patterns);
        // Numbers without a size make the comparison wider than the subject.
        let complete =
            parallel && !(signed && width > own_width) && cover_all(&patterns, own_width);
        Ok(Hits { conditions, parallel, complete })
    }

    pub(super) fn match_constant(&mut self, subject: Value, pattern: &Pattern) -> Value {
        let graph = &mut self.out.graph;
        if pattern.is_impossible() {
            return graph.number(1, 0);
        }
        let (mut bits, mut wanted) = (Vec::new(), Vec::new());
        let mut at = 0;
        // Runs of bits that matter.
        while at < pattern.care.width() {
            let start = at;
            while pattern.care.get(at) == Some(true) {
                at += 1;
            }
            if at > start {
                bits.push(graph.slice(subject, start, at - start));
                wanted.push(graph.constant(pattern.value.slice(start, at - start)));
            }
            at += 1;
        }
        let (bits, wanted) = (graph.concat(&bits), graph.concat(&wanted));
        graph.equal(bits, wanted)
    }

    pub(super) fn case(&mut self, case: &'a Case, scope: ScopeId) -> Result<()> {
        let arms: Vec<_> = case.arms.iter().filter(|(list, _)| !list.is_empty()).collect();
        let default = case.arms.iter().find(|(list, _)| list.is_empty()).map(|(_, body)| body);
        let patterns: Vec<&[Expr]> = arms.iter().map(|(list, _)| &list[..]).collect();
        let mut hits = self.match_patterns(case.kind, &case.subject, &patterns, scope)?;
        hits.parallel |= case.parallel;
        hits.complete |= case.full && default.is_none();
        let bodies: Vec<&Stmt> = arms.iter().map(|(_, body)| body).collect();
        self.branch(&hits, &bodies, default, scope)
    }

    /// Runs the arms that may be taken, and joins what they assign.
    pub(super) fn branch(
        &mut self,
        hits: &Hits,
        bodies: &[&'a Stmt],
        mut default: Option<&'a Stmt>,
        scope: ScopeId,
    ) -> Result<()> {
        let mut arms = Vec::new();
        let mut complete = hits.complete;
        for (&condition, &body) in hits.conditions.iter().zip(bodies) {
            match self.out.graph.constant_of(condition).map(|bits| bits.get(0) == Some(true)) {
                Some(false) => {}
                Some(true) => {
                    (default, complete) = (Some(body), false);
                    break;
                }
                None => arms.push((condition, body)),
            }
        }
        if arms.is_empty() {
            return match default {
                Some(body) if !complete => self.execute(body, scope),
                _ => Ok(()),
            };
        }
        let mut layers = Vec::with_capacity(arms.len());
        for (condition, body) in arms {
            layers.push((condition, self.run_branch(Some(body), scope)?));
        }
        let default = if complete { None } else { Some(self.run_branch(default, scope)?) };
        for blocking in [true, false] {
            self.join(&layers, default.as_ref(), hits.parallel, blocking);
        }
        Ok(())
    }

    fn run_branch(&mut self, body: Option<&'a Stmt>, scope: ScopeId) -> Result<Layer> {
        self.layers.push(Layer::default());
        if let Some(body) = body {
            self.execute(body, scope)?;
        }
        Ok(self.layers.pop().unwrap_or_default())
    }

    pub(super) fn join(
        &mut self,
        arms: &[(Value, Layer)],
        default: Option<&Layer>,
        parallel: bool,
        blocking: bool,
    ) {
        let layers = arms.iter().map(|(_, layer)| layer).chain(default);
        let mut variables: Vec<_> =
            layers.flat_map(|layer| layer.states(blocking).keys().copied()).collect();
        variables.sort_unstable();
        variables.dedup();
        for variable in variables {
            let before = self.current(variable, blocking);
            let width = self.variables[variable].total;
            let after =
                |layer: &Layer| layer.states(blocking).get(&variable).unwrap_or(&before).clone();
            let mut result = default.map_or_else(
                || State { value: self.out.graph.unknown(width), may: Mask::None, must: Mask::All },
                after,
            );
            let states: Vec<_> = arms.iter().map(|(hit, layer)| (*hit, after(layer))).collect();
            for (_, state) in &states {
                result.may = result.may.union(&state.may, width);
                result.must = result.must.intersect(&state.must, width);
            }
            let values: Vec<_> = states.iter().map(|(hit, state)| (*hit, state.value)).collect();
            let graph = &mut self.out.graph;
            result.value = if parallel {
                graph.one_hot_mux(result.value, &values)
            } else {
                // The first arm that matches wins.
                values.iter().rev().fold(result.value, |rest, &(hit, v)| graph.mux(hit, v, rest))
            };
            self.set(variable, blocking, result);
        }
    }
}

/// Whether no word matches patterns of two arms.
fn exclude_each_other(patterns: &[(usize, Pattern)]) -> bool {
    if patterns.iter().all(|(_, pattern)| pattern.care.is_ones()) {
        let mut seen = FxHashSet::default();
        return patterns.iter().all(|(_, pattern)| seen.insert(&pattern.value));
    }
    patterns.len() <= MAX_PAIRS
        && patterns.iter().enumerate().all(|(at, (arm, pattern))| {
            patterns[..at].iter().all(|(other, before)| arm == other || pattern.excludes(before))
        })
}

/// Whether patterns match every word of `width` bits, which zeros extend to the width of the
/// patterns. Overlaps inside one arm only make this answer no.
fn cover_all(patterns: &[(usize, Pattern)], width: u32) -> bool {
    let reachable: Vec<&Pattern> = patterns
        .iter()
        .map(|(_, pattern)| pattern)
        .filter(|pattern| {
            (width..pattern.value.width()).all(|at| pattern.value.get(at) == Some(false))
        })
        .collect();
    let exclusive = || {
        reachable
            .iter()
            .enumerate()
            .all(|(at, pattern)| reachable[..at].iter().all(|before| pattern.excludes(before)))
    };
    if width >= 64 || reachable.len() > MAX_PAIRS || !exclusive() {
        return false;
    }
    let sizes = reachable.iter().map(|pattern| {
        let free = (0..width).filter(|&at| pattern.care.get(at) == Some(false)).count();
        1u64 << free
    });
    sizes.sum::<u64>() == 1 << width
}
