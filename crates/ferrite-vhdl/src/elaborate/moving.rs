//! Slices whose place is only known when the design runs, such as `word(8 * i + 7 downto 8 * i)`.

use std::collections::BTreeMap;

use ferrite_base::Span;
use ferrite_ir::Value;

use super::place::Step;
use super::types::{Bounds, Type};
use super::{Elaborator, Result, ScopeId, error};
use crate::syntax::tree::{Binary, Expr, ExprKind};

/// A sum of values, each with a factor, and a constant.
#[derive(Debug, Default)]
struct Sum {
    terms: BTreeMap<Value, i64>,
    constant: i64,
}

impl Sum {
    /// Adds another sum, times a factor. `None` if the numbers get too large.
    fn plus(mut self, other: &Self, factor: i64) -> Option<Self> {
        self.constant = self.constant.checked_add(other.constant.checked_mul(factor)?)?;
        for (&value, &times) in &other.terms {
            let sum = self.terms.entry(value).or_default();
            *sum = sum.checked_add(times.checked_mul(factor)?)?;
        }
        self.terms.retain(|_, times| *times != 0);
        Some(self)
    }
}

/// An array that a slice is taken from.
#[derive(Clone, Copy)]
pub(super) struct Sliced<'t> {
    pub(super) ty: &'t Type,
    pub(super) bounds: Bounds,
    /// Bits of an element.
    pub(super) stride: u32,
}

impl Elaborator<'_> {
    /// Takes a slice, if its bounds are not constant.
    pub(super) fn moving_slice(
        &mut self,
        array: Sliced<'_>,
        range: &Expr,
        scope: ScopeId,
    ) -> Result<Option<(Step, Type)>> {
        let ExprKind::Range { bounds: ends, descending } = &range.kind else { return Ok(None) };
        let (left, right) = (self.sum(&ends[0], scope)?, self.sum(&ends[1], scope)?);
        if left.terms.is_empty() && right.terms.is_empty() {
            return Ok(None);
        }
        let (high, low) = if *descending { (left, &right) } else { (right, &left) };
        let Some(length) = high.plus(low, -1).filter(|length| length.terms.is_empty()) else {
            return error(range.span, "the length of this slice must be constant");
        };
        let count = length.constant.saturating_add(1).max(0);
        if count as u64 > array.bounds.count() {
            return error(range.span, "this slice is longer than the array");
        }
        if *descending != array.bounds.descending && count > 1 {
            return error(range.span, "this range has the wrong direction for the array");
        }
        // The element in the lowest bits.
        let first = if *descending || array.ty.is_vector() { &ends[1] } else { &ends[0] };
        let value = self.eval(first, scope, None)?;
        let index = self.element_number(array, value, first.span)?;
        let bounds = if *descending {
            Bounds::down_from(count as u32)
        } else {
            Bounds { left: 0, right: count - 1, descending: false }
        };
        let step =
            Step::Element { index, stride: array.stride, width: count as u32 * array.stride };
        Ok(Some((step, array.ty.with_bounds(Some(bounds)))))
    }

    fn sum(&mut self, expr: &Expr, scope: ScopeId) -> Result<Sum> {
        if let ExprKind::Binary(op @ (Binary::Add | Binary::Sub | Binary::Mul), parts) = &expr.kind
        {
            let (a, b) = (self.sum(&parts[0], scope)?, self.sum(&parts[1], scope)?);
            let result = match op {
                Binary::Add => a.plus(&b, 1),
                Binary::Sub => a.plus(&b, -1),
                _ if a.terms.is_empty() => Sum::default().plus(&b, a.constant),
                _ if b.terms.is_empty() => Sum::default().plus(&a, b.constant),
                _ => return self.term(expr, scope),
            };
            return Self::in_range(result, expr.span);
        }
        self.term(expr, scope)
    }

    fn in_range(sum: Option<Sum>, span: Span) -> Result<Sum> {
        match sum {
            Some(sum) => Ok(sum),
            None => error(span, "this is too large"),
        }
    }

    fn term(&mut self, expr: &Expr, scope: ScopeId) -> Result<Sum> {
        let value = self.eval(expr, scope, None)?;
        // An index may also be a value of an enumeration.
        let value = self.as_integer(value);
        if !value.ty.is_integer() {
            return error(expr.span, "expected an integer or a value of an enumeration");
        }
        Ok(match self.number_of(&value) {
            Some(constant) => Sum { constant, ..Sum::default() },
            None => Sum { terms: BTreeMap::from([(value.value, 1)]), constant: 0 },
        })
    }
}
