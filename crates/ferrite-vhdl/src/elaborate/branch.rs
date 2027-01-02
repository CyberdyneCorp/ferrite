//! Conditions in processes, and how the branches meet again.

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};
use rustc_hash::FxHashSet;

use super::mask::Mask;
use super::process::{Layer, State};
use super::types::Type;
use super::{Elaborator, Result, ScopeId, Typed, error};
use crate::syntax::tree::{Case, Expr, ExprKind, Stmt};

/// Patterns with free bits that are compared pair by pair.
const MAX_PAIRS: usize = 1024;
/// Values that one range in a choice may have.
const MAX_VALUES: u64 = 1 << 16;

/// How the arms of a statement match.
pub(super) struct Hits {
    /// One bit for each arm.
    pub(super) conditions: Vec<Value>,
    /// Whether at most one arm matches.
    pub(super) parallel: bool,
    /// Whether one arm always matches.
    pub(super) complete: bool,
}

/// A constant pattern: the bits that matter, and their values.
struct Pattern {
    care: Bits,
    value: Bits,
}

impl Pattern {
    fn new(matching: bool, bits: &Bits) -> Self {
        let mut care = Bits::ones(bits.width());
        let mut value = Bits::zero(bits.width());
        for at in 0..bits.width() {
            if matching && bits.get(at).is_none() {
                care.set(at, Some(false));
            } else {
                value.set(at, bits.get(at));
            }
        }
        Self { care, value }
    }

    /// Whether the pattern has an unknown value, which no signal in hardware equals.
    fn is_impossible(&self) -> bool {
        !self.value.is_known()
    }

    fn excludes(&self, other: &Self) -> bool {
        !self.value.xor(&other.value).and(&self.care).and(&other.care).is_zero()
    }
}

impl<'a> Elaborator<'a> {
    pub(super) fn case(&mut self, case: &'a Case, scope: ScopeId, span: Span) -> Result<()> {
        let subject = self.eval(&case.subject, scope, None)?;
        let others = |choices: &[Expr]| matches!(choices, [Expr { kind: ExprKind::Others, .. }]);
        let mut default = None;
        let mut hits = Hits { conditions: Vec::new(), parallel: true, complete: false };
        let (mut bodies, mut patterns): (Vec<&'a [Stmt]>, Vec<Pattern>) = (Vec::new(), Vec::new());
        for (choices, body) in &case.arms {
            if others(choices) {
                default = Some(&body[..]);
                continue;
            }
            let mut any = self.out.graph.number(1, 0);
            for choice in choices {
                for bits in self.choice_values(choice, &subject, scope)? {
                    let pattern = Pattern::new(case.matching, &bits);
                    if pattern.is_impossible() {
                        let message = "no signal ever has a value other than '0' and '1'";
                        self.problems.warn(choice.span, message);
                        continue;
                    }
                    let hit = self.match_pattern(subject.value, &pattern);
                    any = self.out.graph.or(any, hit);
                    patterns.push(pattern);
                }
            }
            hits.conditions.push(any);
            bodies.push(body);
        }
        if !exclude_each_other(&patterns) {
            return error(span, "two choices of this statement overlap");
        }
        // `patterns` has no value twice here.
        if cover_all(&patterns) {
            // Only a simulation reaches `others` then, with unknown values.
            hits.complete = true;
        } else if default.is_none() {
            if values_of(&subject.ty) != Some(patterns.len() as u64) {
                return error(span, "the choices do not cover all values, so it needs `others`");
            }
            hits.complete = true;
        }
        self.branch(&hits, &bodies, default, scope)
    }

    /// The bits of all values that a choice names.
    pub(super) fn choice_values(
        &mut self,
        choice: &Expr,
        subject: &Typed,
        scope: ScopeId,
    ) -> Result<Vec<Bits>> {
        let width = self.out.graph.width(subject.value);
        if matches!(choice.kind, ExprKind::Others) {
            return error(choice.span, "`others` must stand alone");
        }
        if self.is_range(choice, scope) {
            let (bounds, ty) = self.range(choice, scope)?;
            if !ty.has_same_base(&subject.ty) || bounds.count() > MAX_VALUES {
                return error(choice.span, "this range does not fit the subject");
            }
            return Ok(bounds
                .indices()
                .filter_map(|n| number_bits(n, &subject.ty, width))
                .collect());
        }
        let value = self.eval(choice, scope, Some(&subject.ty))?;
        let (wanted, found) = (subject.ty.name(), value.ty.name());
        if !value.ty.has_same_base(&subject.ty) {
            return error(choice.span, format!("expected `{wanted}`, not `{found}`"));
        }
        if value.ty.is_integer() {
            let Some(number) = self.number_of(&value) else {
                return error(choice.span, "a choice must be constant");
            };
            // Numbers that the subject cannot have never match.
            return Ok(number_bits(number, &subject.ty, width).into_iter().collect());
        }
        let value = self.fit(value, &subject.ty, choice.span)?;
        match self.constant_of(&value) {
            Some(bits) => Ok(vec![bits.clone()]),
            None => error(choice.span, "a choice must be constant"),
        }
    }

    fn match_pattern(&mut self, subject: Value, pattern: &Pattern) -> Value {
        let graph = &mut self.out.graph;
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

    /// Runs the arms that may be taken, and joins what they assign.
    pub(super) fn branch(
        &mut self,
        hits: &Hits,
        bodies: &[&'a [Stmt]],
        mut default: Option<&'a [Stmt]>,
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
                Some(body) if !complete => self.statements(body, scope),
                _ => Ok(()),
            };
        }
        let mut layers = Vec::with_capacity(arms.len());
        for (condition, body) in arms {
            layers.push((condition, self.run_branch(|this| this.statements(body, scope))?));
        }
        let default = if complete {
            None
        } else {
            let body = default.unwrap_or_default();
            Some(self.run_branch(|this| this.statements(body, scope))?)
        };
        self.join(&layers, default.as_ref(), hits.parallel);
        Ok(())
    }

    pub(super) fn run_branch(&mut self, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<Layer> {
        self.layers.push(Layer::default());
        f(self)?;
        Ok(self.layers.pop().unwrap_or_default())
    }

    /// Joins what branches assigned. Without a default, one of the arms is always taken.
    pub(super) fn join(
        &mut self,
        arms: &[(Value, Layer)],
        default: Option<&Layer>,
        parallel: bool,
    ) {
        let layers = arms.iter().map(|(_, layer)| layer).chain(default);
        let mut variables: Vec<_> = layers.flat_map(Layer::variables).collect();
        variables.sort_unstable();
        variables.dedup();
        for variable in variables {
            let before = self.current(variable);
            let width = self.variables[variable].total;
            let after = |layer: &Layer| layer.get(variable).unwrap_or(&before).clone();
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
            self.set(variable, result);
        }
    }
}

/// The bits of a number in the type of a subject, unless it does not have them.
fn number_bits(number: i64, ty: &Type, width: u32) -> Option<Bits> {
    let bits = Bits::from_i64(width, number);
    (bits.to_i64(ty.is_signed()) == Some(number)).then_some(bits)
}

/// Number of values of a type, if choices can cover all of them.
fn values_of(ty: &Type) -> Option<u64> {
    match ty {
        Type::Enumeration(info) if !ty.is_logic() => Some(info.literals.len() as u64),
        Type::Integer { low, high, .. } => Some(high.abs_diff(*low).saturating_add(1)),
        _ => None,
    }
}

/// Whether every word matches one of some patterns that exclude each other.
fn cover_all(patterns: &[Pattern]) -> bool {
    let Some(width) = patterns.first().map(|pattern| pattern.care.width()) else { return false };
    let words = |pattern: &Pattern| {
        let free = (0..width).filter(|&at| pattern.care.get(at) != Some(true)).count();
        1u64 << free
    };
    width < 64 && patterns.iter().map(words).fold(0, u64::saturating_add) == 1 << width
}

/// Whether no word matches two patterns.
fn exclude_each_other(patterns: &[Pattern]) -> bool {
    if patterns.iter().all(|pattern| pattern.care.is_ones()) {
        let mut seen = FxHashSet::default();
        return patterns.iter().all(|pattern| seen.insert(&pattern.value));
    }
    patterns.len() <= MAX_PAIRS
        && patterns
            .iter()
            .enumerate()
            .all(|(at, pattern)| patterns[..at].iter().all(|before| pattern.excludes(before)))
}
