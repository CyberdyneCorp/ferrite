//! Arithmetic with integers, in as few bits as the values need.
//!
//! The range of a result follows from what the operands can hold, so no result is ever cut, up to
//! the 32 bits of `integer`.

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};

use super::types::{Type, integer_limits, integer_shape};
use super::{Elaborator, Result, Typed, error};
use crate::syntax::tree::{Binary, Comparison};

/// Largest magnitude of constants, which may exceed `integer` on the way to a result.
const MAX_CONSTANT: i128 = 1 << 53;
const WIDEST: (i128, i128) = (i32::MIN as i128, i32::MAX as i128);

/// A word and whether it is signed.
pub(super) type Number = (Value, bool);

impl Elaborator<'_> {
    pub(super) fn integer(&mut self, number: i64, like: &Type) -> Typed {
        let (width, _) = integer_shape(number, number);
        let value = self.out.graph.constant(Bits::from_i64(width, number));
        let ty = match like {
            Type::Integer { base, .. } => {
                Type::Integer { base: base.clone(), low: number, high: number }
            }
            _ => Type::universal(number, number),
        };
        Typed { value, ty }
    }

    /// The smallest and the largest number that a value may be.
    fn limits(&self, value: &Typed) -> (i128, i128) {
        if let Some(number) = self.number_of(value) {
            return (number.into(), number.into());
        }
        let Type::Integer { low, high, .. } = value.ty else { return WIDEST };
        let (width, signed) = integer_shape(low, high);
        let (low, high) = integer_limits(width, signed);
        (low.into(), high.into())
    }

    /// An operation on two integers of one type.
    pub(super) fn integer_binary(
        &mut self,
        op: Binary,
        a: &Typed,
        b: &Typed,
        span: Span,
    ) -> Result<Typed> {
        let like = match &a.ty {
            Type::Integer { base: Some(_), .. } => a.ty.clone(),
            _ => b.ty.clone(),
        };
        if let (Some(a), Some(b)) = (self.number_of(a), self.number_of(b)) {
            let Some(result) = fold(op, a.into(), b.into()) else {
                let divides = matches!(op, Binary::Div | Binary::Mod | Binary::Rem) && b == 0;
                let message = if divides { "this divides by zero" } else { "this is too large" };
                return error(span, message);
            };
            return Ok(self.integer(result, &like));
        }
        let (x, y) = (self.limits(a), self.limits(b));
        if matches!(op, Binary::Div | Binary::Mod | Binary::Rem) && y == (0, 0) {
            return error(span, "this divides by zero");
        }
        let Some((low, high)) = range_of(op, x, y) else {
            return error(span, "a power needs constants, or the base 2");
        };
        let inside = low >= WIDEST.0 && high <= WIDEST.1;
        let (low, high) = if inside { (low, high) } else { WIDEST };
        let (low, high) = (low as i64, high as i64);
        let (width, _) = integer_shape(low, high);
        let (a, b) = ((a.value, a.ty.is_signed()), (b.value, b.ty.is_signed()));
        let value = match op {
            Binary::Add | Binary::Sub | Binary::Mul => {
                let graph = &mut self.out.graph;
                let (a, b) = (graph.extend(a.0, width, a.1), graph.extend(b.0, width, b.1));
                match op {
                    Binary::Add => graph.add(a, b),
                    Binary::Sub => graph.sub(a, b),
                    _ => graph.mul(a, b),
                }
            }
            Binary::Power => {
                let one = self.out.graph.number(width, 1);
                self.out.graph.shift_left(one, b.0)
            }
            _ => self.divide_numbers(op, a, b, width),
        };
        let base = match like {
            Type::Integer { base, .. } => base,
            _ => None,
        };
        Ok(Typed { value, ty: Type::Integer { base, low, high } })
    }

    /// Divides numbers of any widths, and gives the result `width` bits.
    pub(super) fn divide_numbers(&mut self, op: Binary, a: Number, b: Number, width: u32) -> Value {
        let graph = &mut self.out.graph;
        let signed = a.1 || b.1;
        // One more bit for the sign of an unsigned number next to a signed one.
        let inner = graph.width(a.0).max(graph.width(b.0)) + u32::from(signed);
        let (x, y) = (graph.extend(a.0, inner, a.1), graph.extend(b.0, inner, b.1));
        if !signed {
            let result = if op == Binary::Div { graph.divide(x, y) } else { graph.remainder(x, y) };
            return graph.extend(result, width, false);
        }
        let result = self.divide_signed(op, x, y);
        self.out.graph.extend(result, width, true)
    }

    /// The value, or its negation if the bit is 1.
    fn negate_if(&mut self, bit: Value, value: Value) -> Value {
        let graph = &mut self.out.graph;
        let zero = graph.number(graph.width(value), 0);
        let negated = graph.sub(zero, value);
        graph.mux(bit, negated, value)
    }

    fn divide_signed(&mut self, op: Binary, a: Value, b: Value) -> Value {
        let top = self.out.graph.width(a) - 1;
        let (sign_a, sign_b) = (self.out.graph.slice(a, top, 1), self.out.graph.slice(b, top, 1));
        let (x, y) = (self.negate_if(sign_a, a), self.negate_if(sign_b, b));
        if op == Binary::Div {
            let quotient = self.out.graph.divide(x, y);
            let negative = self.out.graph.xor(sign_a, sign_b);
            return self.negate_if(negative, quotient);
        }
        // `rem` has the sign of the first operand, and `mod` that of the second.
        let rest = self.out.graph.remainder(x, y);
        let rest = self.negate_if(sign_a, rest);
        if op == Binary::Rem {
            return rest;
        }
        let graph = &mut self.out.graph;
        let (some, differ) = (graph.reduce_or(rest), graph.xor(sign_a, sign_b));
        let adjust = graph.and(some, differ);
        let moved = graph.add(rest, b);
        graph.mux(adjust, moved, rest)
    }

    /// Compares two numbers of any widths.
    pub(super) fn compare_numbers(
        &mut self,
        op: Comparison,
        a: Number,
        b: Number,
        span: Span,
    ) -> Value {
        let graph = &mut self.out.graph;
        let signed = a.1 || b.1;
        let extra = u32::from(a.1 != b.1);
        let width = graph.width(a.0).max(graph.width(b.0)) + extra;
        let (a, b) = (graph.extend(a.0, width, a.1), graph.extend(b.0, width, b.1));
        self.compare_words(op, a, b, signed, span)
    }

    /// Compares two words of one width.
    pub(super) fn compare_words(
        &mut self,
        op: Comparison,
        a: Value,
        b: Value,
        signed: bool,
        span: Span,
    ) -> Value {
        let unknown = [a, b]
            .iter()
            .any(|&side| self.out.graph.constant_of(side).is_some_and(|bits| !bits.is_known()));
        if unknown {
            self.problems.warn(span, "no signal ever equals a value other than '0' and '1'");
            return self.out.graph.number(1, u64::from(op == Comparison::NotEqual));
        }
        let graph = &mut self.out.graph;
        let less = |graph: &mut ferrite_ir::Graph, a, b| {
            if signed { graph.less_signed(a, b) } else { graph.less(a, b) }
        };
        let (value, invert) = match op {
            Comparison::Equal => (graph.equal(a, b), false),
            Comparison::NotEqual => (graph.equal(a, b), true),
            Comparison::Less => (less(graph, a, b), false),
            Comparison::GreaterEqual => (less(graph, a, b), true),
            Comparison::Greater => (less(graph, b, a), false),
            Comparison::LessEqual => (less(graph, b, a), true),
        };
        if invert { graph.not(value) } else { value }
    }
}

fn fold(op: Binary, a: i128, b: i128) -> Option<i64> {
    let result = match op {
        Binary::Add => a + b,
        Binary::Sub => a - b,
        Binary::Mul => a * b,
        Binary::Div => a.checked_div(b)?,
        Binary::Rem => a.checked_rem(b)?,
        Binary::Mod => {
            let rest = a.checked_rem(b)?;
            if rest != 0 && (rest < 0) != (b < 0) { rest + b } else { rest }
        }
        Binary::Power => a.checked_pow(u32::try_from(b).ok()?)?,
        _ => return None,
    };
    (result.abs() <= MAX_CONSTANT).then_some(result as i64)
}

/// The smallest and the largest result of an operation on numbers from two ranges.
fn range_of(op: Binary, a: (i128, i128), b: (i128, i128)) -> Option<(i128, i128)> {
    let size = |range: (i128, i128)| range.0.abs().max(range.1.abs());
    Some(match op {
        Binary::Add => (a.0 + b.0, a.1 + b.1),
        Binary::Sub => (a.0 - b.1, a.1 - b.0),
        Binary::Mul => {
            let all = [a.0 * b.0, a.0 * b.1, a.1 * b.0, a.1 * b.1];
            (all.iter().copied().min()?, all.iter().copied().max()?)
        }
        Binary::Div if a.0 >= 0 && b.0 >= 0 => (0, a.1),
        Binary::Div => (-size(a), size(a)),
        Binary::Rem | Binary::Mod if a.0 >= 0 && b.0 >= 0 => (0, a.1.min((b.1 - 1).max(0))),
        Binary::Mod if b.0 >= 0 => (0, (b.1 - 1).max(0)),
        Binary::Rem | Binary::Mod => (1 - size(b), size(b) - 1),
        Binary::Power if a == (2, 2) && b.0 >= 0 => (0, 1 << b.1.min(62)),
        _ => return None,
    })
}
