//! Functions of `std_logic_1164`, `numeric_std` and the language itself.

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};

use super::call::Arguments;
use super::types::{ArrayKind, Bounds, Type};
use super::{Elaborator, Result, Typed, error};
use crate::syntax::tree::{Comparison, Shift};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Builtin {
    Edge,
    ToInteger,
    ToUnsigned,
    ToSigned,
    Resize,
    ShiftLeft,
    ShiftRight,
    RotateLeft,
    RotateRight,
    StdMatch,
    /// Only matters for values that hardware does not have.
    Clean,
    IsX,
    ToBit,
    ToBitVector,
    ToLogic,
    ToLogicVector,
    Minimum,
    Maximum,
}

pub(super) const STANDARD_FUNCTIONS: &[(&str, Builtin)] =
    &[("minimum", Builtin::Minimum), ("maximum", Builtin::Maximum)];

pub(super) const LOGIC_FUNCTIONS: &[(&str, Builtin)] = &[
    ("rising_edge", Builtin::Edge),
    ("falling_edge", Builtin::Edge),
    ("is_x", Builtin::IsX),
    ("to_x01", Builtin::Clean),
    ("to_x01z", Builtin::Clean),
    ("to_ux01", Builtin::Clean),
    ("to_bit", Builtin::ToBit),
    ("to_bitvector", Builtin::ToBitVector),
    ("to_bit_vector", Builtin::ToBitVector),
    ("to_bv", Builtin::ToBitVector),
    ("to_stdulogic", Builtin::ToLogic),
    ("to_stdlogicvector", Builtin::ToLogicVector),
    ("to_std_logic_vector", Builtin::ToLogicVector),
    ("to_slv", Builtin::ToLogicVector),
    ("to_stdulogicvector", Builtin::ToLogicVector),
    ("to_std_ulogic_vector", Builtin::ToLogicVector),
    ("to_sulv", Builtin::ToLogicVector),
];

pub(super) const NUMERIC_FUNCTIONS: &[(&str, Builtin)] = &[
    ("to_integer", Builtin::ToInteger),
    ("to_unsigned", Builtin::ToUnsigned),
    ("to_signed", Builtin::ToSigned),
    ("resize", Builtin::Resize),
    ("shift_left", Builtin::ShiftLeft),
    ("shift_right", Builtin::ShiftRight),
    ("rotate_left", Builtin::RotateLeft),
    ("rotate_right", Builtin::RotateRight),
    ("std_match", Builtin::StdMatch),
    ("to_01", Builtin::Clean),
];

impl Elaborator<'_> {
    pub(super) fn call_builtin(
        &mut self,
        builtin: Builtin,
        arguments: &mut Arguments<'_>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let count = match builtin {
            Builtin::Edge
            | Builtin::ToInteger
            | Builtin::Clean
            | Builtin::IsX
            | Builtin::ToBit
            | Builtin::ToBitVector
            | Builtin::ToLogic
            | Builtin::ToLogicVector => 1,
            _ => 2,
        };
        if arguments.list.len() != count || arguments.list.iter().any(|a| !a.choices.is_empty()) {
            return error(span, format!("this function takes {count} values without names"));
        }
        match builtin {
            Builtin::Edge => error(
                span,
                "an edge may only be tested as `if` around everything that depends on the clock",
            ),
            Builtin::ToInteger => {
                let value = self.argument(arguments, 0, None)?;
                self.array_to_integer(&value, span)
            }
            Builtin::ToUnsigned | Builtin::ToSigned => {
                self.integer_to_array(arguments, builtin == Builtin::ToSigned, span)
            }
            Builtin::Resize => self.resize(arguments, expected, span),
            Builtin::ShiftLeft
            | Builtin::ShiftRight
            | Builtin::RotateLeft
            | Builtin::RotateRight => {
                let value = self.argument(arguments, 0, expected)?;
                let amount = self.argument(arguments, 1, None)?;
                let signed = value.ty.array_kind() == Some(ArrayKind::Signed);
                if !signed && value.ty.array_kind() != Some(ArrayKind::Unsigned) {
                    return error(span, format!("`{}` cannot be shifted so", value.ty.name()));
                }
                if self.number_of(&amount).is_some_and(|number| number < 0) {
                    return error(span, "the distance must not be negative");
                }
                let shift = match builtin {
                    Builtin::ShiftLeft => Shift::Left,
                    Builtin::ShiftRight if signed => Shift::RightSigned,
                    Builtin::ShiftRight => Shift::Right,
                    Builtin::RotateLeft => Shift::RotateLeft,
                    _ => Shift::RotateRight,
                };
                self.shift(shift, value, &amount, span)
            }
            Builtin::StdMatch => {
                let a = self.argument(arguments, 0, None)?;
                let hint = a.ty.with_bounds(None);
                let b = self.argument(arguments, 1, Some(&hint))?;
                let value = self.matches(&a, &b, span)?;
                Ok(self.boolean(value))
            }
            Builtin::Minimum | Builtin::Maximum => self.extreme(builtin, arguments, expected, span),
            _ => self.change_bits(builtin, arguments, expected, span),
        }
    }

    /// Conversions between `bit` and `std_ulogic`, which are the same in hardware.
    fn change_bits(
        &mut self,
        builtin: Builtin,
        arguments: &mut Arguments<'_>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let (from, to) = match builtin {
            Builtin::ToBit => (self.standard.logic.clone(), self.standard.bit.clone()),
            Builtin::ToLogic => (self.standard.bit.clone(), self.standard.logic.clone()),
            Builtin::ToBitVector => {
                (self.standard.logic_vector.clone(), self.standard.bit_vector.clone())
            }
            Builtin::ToLogicVector => {
                (self.standard.bit_vector.clone(), self.standard.logic_vector.clone())
            }
            _ => {
                let value = self.argument(arguments, 0, expected)?;
                if !value.ty.is_logic() && !value.ty.element().is_some_and(Type::is_logic) {
                    return error(span, format!("this is not defined for `{}`", value.ty.name()));
                }
                if builtin == Builtin::Clean {
                    return Ok(value);
                }
                let unknown = self.constant_of(&value).is_some_and(|bits| !bits.is_known());
                let value = self.out.graph.number(1, u64::from(unknown));
                return Ok(self.boolean(value));
            }
        };
        let value = self.argument(arguments, 0, Some(&from))?;
        let same = value.ty.has_same_base(&from);
        // The names also turn numbers into plain vectors.
        let element = |ty: &Type| ty.element().cloned();
        let close =
            builtin == Builtin::ToLogicVector && element(&value.ty).is_some_and(|ty| ty.is_logic());
        if !same && !close {
            let message = format!("expected `{}`, not `{}`", from.name(), value.ty.name());
            return error(span, message);
        }
        Ok(Typed { value: value.value, ty: to.with_bounds(value.ty.bounds()) })
    }

    fn array_to_integer(&mut self, value: &Typed, span: Span) -> Result<Typed> {
        let signed = match value.ty.array_kind() {
            Some(ArrayKind::Signed) => true,
            Some(ArrayKind::Unsigned) => false,
            _ => {
                let message = format!("expected `unsigned` or `signed`, not `{}`", value.ty.name());
                return error(span, message);
            }
        };
        let base = self.standard.integer.clone();
        let width = self.out.graph.width(value.value);
        if width == 0 {
            return Ok(self.integer(0, &base));
        }
        // Larger numbers than an integer holds are errors in a simulation.
        let width = width.min(if signed { 32 } else { 31 });
        let bits = self.out.graph.slice(value.value, 0, width);
        let (low, high) = super::types::integer_limits(width, signed);
        let Type::Integer { base, .. } = base else { return error(span, "expected an integer") };
        Ok(Typed { value: bits, ty: Type::Integer { base, low, high } })
    }

    /// A length, given as a number or as that of another array.
    fn length(&mut self, arguments: &mut Arguments<'_>, span: Span) -> Result<u32> {
        let size = self.argument(arguments, 1, None)?;
        let number = match size.ty.bounds() {
            Some(bounds) => Some(bounds.count() as i64),
            None if size.ty.is_integer() => self.number_of(&size),
            None => None,
        };
        match number.and_then(|number| u32::try_from(number).ok()) {
            Some(length) if u64::from(length) <= super::MAX_BITS => Ok(length),
            _ => error(span, "the length must be a constant number of moderate size"),
        }
    }

    fn integer_to_array(
        &mut self,
        arguments: &mut Arguments<'_>,
        signed: bool,
        span: Span,
    ) -> Result<Typed> {
        let value = self.argument(arguments, 0, None)?;
        let length = self.length(arguments, span)?;
        if !value.ty.is_integer() {
            return error(span, format!("expected an integer, not `{}`", value.ty.name()));
        }
        if !signed && self.number_of(&value).is_some_and(|number| number < 0) {
            return error(span, "an `unsigned` has no negative values");
        }
        let number = (value.value, value.ty.is_signed());
        self.warn_if_cut(number, length, signed, span);
        let value = self.out.graph.extend(number.0, length, number.1);
        let ty = if signed { &self.standard.signed } else { &self.standard.unsigned };
        Ok(Typed { value, ty: ty.with_bounds(Some(Bounds::down_from(length))) })
    }

    fn resize(
        &mut self,
        arguments: &mut Arguments<'_>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let hint = expected.map(|ty| ty.with_bounds(None));
        let value = self.argument(arguments, 0, hint.as_ref())?;
        let length = self.length(arguments, span)?;
        let signed = match value.ty.array_kind() {
            Some(ArrayKind::Signed) => true,
            Some(ArrayKind::Unsigned) => false,
            _ => return error(span, format!("`{}` has no `resize`", value.ty.name())),
        };
        let graph = &mut self.out.graph;
        let width = graph.width(value.value);
        let bits = if signed && length < width && length > 0 {
            // The sign stays.
            let low = graph.slice(value.value, 0, length - 1);
            let sign = graph.slice(value.value, width - 1, 1);
            graph.concat(&[low, sign])
        } else {
            graph.extend(value.value, length, signed)
        };
        let ty = value.ty.with_bounds(Some(Bounds::down_from(length)));
        Ok(Typed { value: bits, ty })
    }

    /// Whether two words are equal where neither has an unknown value, such as `-`.
    pub(super) fn matches(&mut self, a: &Typed, b: &Typed, span: Span) -> Result<Value> {
        let (width, other) = (self.out.graph.width(a.value), self.out.graph.width(b.value));
        let plain = a.ty.is_bit() || a.ty.is_vector();
        if !a.ty.has_same_base(&b.ty) || !plain || width != other {
            return error(span, "only words of one type and width can match");
        }
        let mut care = Bits::ones(width);
        for side in [a, b] {
            let Some(bits) = self.constant_of(side) else { continue };
            (0..width)
                .filter(|&at| bits.get(at).is_none())
                .for_each(|at| care.set(at, Some(false)));
        }
        let kept: Vec<u32> = (0..width).filter(|&at| care.get(at) == Some(true)).collect();
        let mut words = [a.value, b.value].map(|side| {
            let parts: Vec<Value> =
                kept.iter().map(|&at| self.out.graph.slice(side, at, 1)).collect();
            self.out.graph.concat(&parts)
        });
        words.sort_unstable();
        Ok(self.out.graph.equal(words[0], words[1]))
    }

    fn extreme(
        &mut self,
        builtin: Builtin,
        arguments: &mut Arguments<'_>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let a = self.argument(arguments, 0, expected)?;
        let b = self.argument(arguments, 1, Some(&a.ty))?;
        if !a.ty.is_integer() || !b.ty.is_integer() {
            return error(span, "`minimum` and `maximum` are only supported for integers");
        }
        let less = self.compare(Comparison::Less, a.clone(), b.clone(), span)?;
        let select_a = if builtin == Builtin::Minimum { less } else { self.out.graph.not(less) };
        if let Some(bits) = self.out.graph.constant_of(select_a) {
            return Ok(if bits.is_ones() { a } else { b });
        }
        let wide = self.standard.integer.clone();
        let (x, y) = (self.fit(a, &wide, span)?, self.fit(b, &wide, span)?);
        let value = self.out.graph.mux(select_a, x.value, y.value);
        Ok(Typed { value, ty: wide })
    }
}
