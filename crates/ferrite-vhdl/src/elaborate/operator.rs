//! Operators of the language, of `std_logic_1164` and of `numeric_std`.

use ferrite_base::Span;
use ferrite_ir::Value;

use super::integer::Number;
use super::types::{ArrayKind, Bounds, Type};
use super::{Elaborator, Result, ScopeId, Typed, error};
use crate::syntax::tree::{Binary, Comparison, Expr, Logic, LogicKind, Shift, Unary};

/// Which array has the sign and the length of the result of a calculation.
#[derive(Clone, Copy)]
struct Shape {
    signed: bool,
    left: Option<u32>,
    right: Option<u32>,
}

impl Elaborator<'_> {
    pub(super) fn unary(
        &mut self,
        op: Unary,
        operand: &Expr,
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let value = self.eval(operand, scope, expected)?;
        let wrong = || error(span, format!("this is not defined for `{}`", value.ty.name()));
        match op {
            Unary::Condition => {
                if !value.ty.is_bit() {
                    return wrong();
                }
                Ok(self.boolean(value.value))
            }
            Unary::Not if value.ty.is_bit() || value.ty.is_vector() => {
                let inverted = self.out.graph.not(value.value);
                Ok(Typed { value: inverted, ty: value.ty })
            }
            Unary::Reduce(logic) if value.ty.is_vector() => {
                let Some(element) = value.ty.element().cloned() else { return wrong() };
                let graph = &mut self.out.graph;
                let bit = match logic.kind {
                    LogicKind::And => graph.reduce_and(value.value),
                    LogicKind::Or => graph.reduce_or(value.value),
                    LogicKind::Xor => graph.reduce_xor(value.value),
                };
                let bit = if logic.invert { graph.not(bit) } else { bit };
                Ok(Typed { value: bit, ty: element })
            }
            Unary::Plus | Unary::Minus | Unary::Abs => self.sign(op, value, span),
            _ => wrong(),
        }
    }

    fn sign(&mut self, op: Unary, value: Typed, span: Span) -> Result<Typed> {
        let signed = value.ty.array_kind() == Some(ArrayKind::Signed);
        if !value.ty.is_integer() && !signed {
            return error(span, format!("this is not defined for `{}`", value.ty.name()));
        }
        if op == Unary::Plus || op == Unary::Abs && !signed && !value.ty.is_signed() {
            return Ok(value);
        }
        let negated = if signed {
            let graph = &mut self.out.graph;
            let zero = graph.number(graph.width(value.value), 0);
            Typed { value: graph.sub(zero, value.value), ty: value.ty.clone() }
        } else {
            let zero = self.integer(0, &value.ty);
            self.integer_binary(Binary::Sub, &zero, &value, span)?
        };
        if op == Unary::Minus {
            return Ok(negated);
        }
        let width = self.out.graph.width(negated.value);
        let graph = &mut self.out.graph;
        if width == 0 {
            return Ok(value);
        }
        let top = graph.slice(value.value, graph.width(value.value) - 1, 1);
        let same = graph.extend(value.value, width, true);
        Ok(Typed { value: graph.mux(top, negated.value, same), ty: negated.ty })
    }

    /// Evaluates both operands. One with a type of its own tells the type of the other.
    fn operands(
        &mut self,
        parts: &[Expr; 2],
        scope: ScopeId,
        expected: Option<&Type>,
    ) -> Result<(Typed, Typed)> {
        let [left, right] = parts;
        if !self.needs_type(left, scope) {
            let a = self.eval(left, scope, None)?;
            let hint = self.hint(&a.ty, right);
            let b = self.eval(right, scope, Some(&hint))?;
            return Ok((a, b));
        }
        if !self.needs_type(right, scope) {
            let b = self.eval(right, scope, None)?;
            let hint = self.hint(&b.ty, left);
            let a = self.eval(left, scope, Some(&hint))?;
            return Ok((a, b));
        }
        Ok((self.eval(left, scope, expected)?, self.eval(right, scope, expected)?))
    }

    /// The type that a literal next to a value of type `ty` probably has.
    fn hint(&self, ty: &Type, other: &Expr) -> Type {
        match ty.element() {
            Some(element) if self.is_character(other) => element.clone(),
            _ => ty.with_bounds(None),
        }
    }

    pub(super) fn binary(
        &mut self,
        op: Binary,
        parts: &[Expr; 2],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        match op {
            Binary::Logic(logic) => self.logic(logic, parts, scope, expected, span),
            Binary::Compare(comparison) => {
                let (a, b) = self.operands(parts, scope, None)?;
                let value = self.compare(comparison, a, b, span)?;
                Ok(self.boolean(value))
            }
            Binary::Match(comparison) => {
                let (a, b) = self.operands(parts, scope, None)?;
                let element = a.ty.element().unwrap_or(&a.ty);
                let ty = if element.is_logic() { &self.standard.logic } else { &self.standard.bit };
                let ty = ty.clone();
                let value = match comparison {
                    Comparison::Equal | Comparison::NotEqual => {
                        let equal = self.matches(&a, &b, span)?;
                        if comparison == Comparison::Equal {
                            equal
                        } else {
                            self.out.graph.not(equal)
                        }
                    }
                    _ => self.compare(comparison, a, b, span)?,
                };
                Ok(Typed { value, ty })
            }
            Binary::Shift(shift) => {
                let value = self.eval(&parts[0], scope, expected)?;
                let amount = self.eval(&parts[1], scope, None)?;
                self.shift(shift, value, &amount, span)
            }
            Binary::Concat => self.concat(parts, scope, expected, span),
            _ => {
                let (a, b) = self.operands(parts, scope, expected)?;
                if a.ty.is_integer() && b.ty.is_integer() {
                    if !a.ty.has_same_base(&b.ty) {
                        return error(span, "these are two different integer types");
                    }
                    return self.integer_binary(op, &a, &b, span);
                }
                self.calculate(op, &a, &b, span)
            }
        }
    }

    fn logic(
        &mut self,
        logic: Logic,
        parts: &[Expr; 2],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        // The second operand does not run if the first one decides, which protects indices.
        if !self.needs_type(&parts[0], scope) && logic.kind != LogicKind::Xor {
            let a = self.eval(&parts[0], scope, None)?;
            let decided = i64::from(logic.kind == LogicKind::Or);
            if a.ty.has_same_base(&self.standard.boolean) && self.number_of(&a) == Some(decided) {
                let result = (decided == 1) != logic.invert;
                let value = self.out.graph.number(1, u64::from(result));
                return Ok(self.boolean(value));
            }
            let hint = self.hint(&a.ty, &parts[1]);
            let b = self.eval(&parts[1], scope, Some(&hint))?;
            return self.bitwise(logic, a, b, span);
        }
        let (a, b) = self.operands(parts, scope, expected)?;
        self.bitwise(logic, a, b, span)
    }

    fn bitwise(&mut self, logic: Logic, a: Typed, b: Typed, span: Span) -> Result<Typed> {
        let plain = |ty: &Type| ty.is_bit() || ty.is_vector();
        let element = |ty: &Type| ty.element().unwrap_or(ty).clone();
        let fits = if a.ty.is_vector() == b.ty.is_vector() {
            a.ty.has_same_base(&b.ty)
        } else {
            element(&a.ty).has_same_base(&element(&b.ty))
        };
        if !plain(&a.ty) || !fits {
            let message =
                format!("this is not defined between `{}` and `{}`", a.ty.name(), b.ty.name());
            return error(span, message);
        }
        let (width_a, width_b) = (self.out.graph.width(a.value), self.out.graph.width(b.value));
        let (x, y) = match (a.ty.is_vector(), b.ty.is_vector()) {
            (true, false) => (a.value, self.repeat(b.value, width_a)),
            (false, true) => (self.repeat(a.value, width_b), b.value),
            _ if width_a != width_b => {
                return error(span, format!("the operands have {width_a} and {width_b} elements"));
            }
            _ => (a.value, b.value),
        };
        let graph = &mut self.out.graph;
        let value = match logic.kind {
            LogicKind::And => graph.and(x, y),
            LogicKind::Or => graph.or(x, y),
            LogicKind::Xor => graph.xor(x, y),
        };
        let value = if logic.invert { graph.not(value) } else { value };
        let ty = if a.ty.is_vector() { a.ty } else { b.ty };
        // The packages give results ranges of their own.
        let count = graph.width(value);
        let ty = match ty.array_kind() {
            Some(ArrayKind::Logic) => {
                let right = i64::from(count);
                ty.with_bounds(Some(Bounds { left: 1, right, descending: false }))
            }
            Some(ArrayKind::Unsigned | ArrayKind::Signed) => {
                ty.with_bounds(Some(Bounds::down_from(count)))
            }
            _ => ty,
        };
        Ok(Typed { value, ty })
    }

    fn repeat(&mut self, bit: Value, count: u32) -> Value {
        self.join_bits(&vec![bit; count as usize])
    }

    /// The number that an array or integer stands for.
    fn as_number(value: &Typed) -> Option<Number> {
        match &value.ty {
            Type::Integer { .. } => Some((value.value, value.ty.is_signed())),
            ty => match ty.array_kind() {
                Some(ArrayKind::Unsigned) => Some((value.value, false)),
                Some(ArrayKind::Signed) => Some((value.value, true)),
                _ => None,
            },
        }
    }

    pub(super) fn compare(
        &mut self,
        op: Comparison,
        a: Typed,
        b: Typed,
        span: Span,
    ) -> Result<Value> {
        let compatible = a.ty.has_same_base(&b.ty) || a.ty.is_integer() != b.ty.is_integer();
        if compatible && let (Some(x), Some(y)) = (Self::as_number(&a), Self::as_number(&b)) {
            if self.out.graph.width(x.0) == 0 || self.out.graph.width(y.0) == 0 {
                return error(span, "an array without elements is not a number");
            }
            return Ok(self.compare_numbers(op, x, y, span));
        }
        if !a.ty.has_same_base(&b.ty) {
            let (a, b) = (a.ty.name(), b.ty.name());
            return error(span, format!("`{a}` and `{b}` cannot be compared"));
        }
        let ordered = matches!(a.ty, Type::Enumeration(_)) || a.ty.is_vector();
        if !ordered && !matches!(op, Comparison::Equal | Comparison::NotEqual) {
            return error(span, format!("`{}` has no order", a.ty.name()));
        }
        let (a, b) = (self.ascending(a), self.ascending(b));
        let (width_a, width_b) = (self.out.graph.width(a.value), self.out.graph.width(b.value));
        if width_a != width_b {
            let message = format!("this compares {width_a} with {width_b} bits, so it never holds");
            return error(span, message);
        }
        Ok(self.compare_words(op, a.value, b.value, false, span))
    }

    /// Calculates with `unsigned` and `signed`, one of which may also be an integer.
    fn calculate(&mut self, op: Binary, a: &Typed, b: &Typed, span: Span) -> Result<Typed> {
        let length = |this: &Self, value: &Typed| {
            value.ty.array_kind().map(|_| this.out.graph.width(value.value))
        };
        let array = if a.ty.array_kind().is_some() { &a.ty } else { &b.ty };
        let kind = array.array_kind();
        let other = if a.ty.array_kind().is_some() { &b.ty } else { &a.ty };
        let adds = matches!(op, Binary::Add | Binary::Sub);
        let fits = other.is_integer() || other.has_same_base(array) || adds && other.is_logic();
        if !matches!(kind, Some(ArrayKind::Unsigned | ArrayKind::Signed))
            || !fits
            || op == Binary::Power
        {
            let message =
                format!("this is not defined between `{}` and `{}`", a.ty.name(), b.ty.name());
            return error(span, message);
        }
        let signed = kind == Some(ArrayKind::Signed);
        let shape = Shape { signed, left: length(self, a), right: length(self, b) };
        if shape.left == Some(0) || shape.right == Some(0) {
            return error(span, "an array without elements is not a number");
        }
        let (a, b) = (self.number(a, shape, span)?, self.number(b, shape, span)?);
        let (value, width) = match op {
            Binary::Add | Binary::Sub | Binary::Mul => self.sum_or_product(op, a, b, shape, span),
            _ => {
                if self.out.graph.constant_of(b.0).is_some_and(ferrite_ir::Bits::is_zero) {
                    return error(span, "this divides by zero");
                }
                let (left, right) = (shape.left, shape.right);
                let width = match op {
                    Binary::Div => left.or(right),
                    _ => right.or(left),
                };
                let width = width.unwrap_or(1);
                (self.divide_numbers(op, a, b, width), width)
            }
        };
        let ty = array.with_bounds(Some(Bounds::down_from(width)));
        Ok(Typed { value, ty })
    }

    fn number(&self, value: &Typed, shape: Shape, span: Span) -> Result<Number> {
        if !shape.signed
            && self.number_of(value).is_some_and(|number| number < 0)
            && value.ty.is_integer()
        {
            return error(span, "an `unsigned` has no negative values");
        }
        // A single bit is added as 0 or 1.
        Ok(Self::as_number(value).unwrap_or((value.value, false)))
    }

    fn sum_or_product(
        &mut self,
        op: Binary,
        a: Number,
        b: Number,
        shape: Shape,
        span: Span,
    ) -> (Value, u32) {
        // An integer first gets the length of the array.
        let common = shape.left.max(shape.right).unwrap_or(1);
        let (left, right) = (shape.left.unwrap_or(common), shape.right.unwrap_or(common));
        let width = if op == Binary::Mul { left + right } else { common };
        let mut word = |number: Number, length: u32| {
            self.warn_if_cut(number, length, shape.signed, span);
            let graph = &mut self.out.graph;
            let value = graph.extend(number.0, length, number.1);
            graph.extend(value, width, shape.signed)
        };
        let (x, y) = (word(a, left), word(b, right));
        let graph = &mut self.out.graph;
        let value = match op {
            Binary::Add => graph.add(x, y),
            Binary::Sub => graph.sub(x, y),
            _ => graph.mul(x, y),
        };
        (value, width)
    }

    /// `numeric_std` cuts numbers that are too large, and warns.
    pub(super) fn warn_if_cut(&mut self, number: Number, length: u32, signed: bool, span: Span) {
        let graph = &self.out.graph;
        if graph.width(number.0) <= length {
            return;
        }
        let Some(bits) = graph.constant_of(number.0) else { return };
        let kept = bits.slice(0, length).resize(bits.width(), signed);
        if kept != *bits {
            self.problems.warn(span, format!("this number does not fit in {length} bits"));
        }
    }

    pub(super) fn shift(
        &mut self,
        mut shift: Shift,
        value: Typed,
        amount: &Typed,
        span: Span,
    ) -> Result<Typed> {
        if !value.ty.is_vector() {
            return error(span, format!("`{}` cannot be shifted", value.ty.name()));
        }
        if !amount.ty.is_integer() {
            return error(span, "the distance of a shift must be an integer");
        }
        let width = self.out.graph.width(value.value);
        let signed = value.ty.array_kind() == Some(ArrayKind::Signed);
        if shift == Shift::RightSigned && !signed {
            if value.ty.array_kind() != Some(ArrayKind::Unsigned) {
                return error(span, format!("`sra` is not defined for `{}`", value.ty.name()));
            }
            shift = Shift::Right;
        }
        let distance = match self.number_of(amount) {
            Some(number) => {
                if number < 0 {
                    shift = opposite(shift);
                }
                let number = number.unsigned_abs().min(u64::from(u32::MAX));
                let rotates = matches!(shift, Shift::RotateLeft | Shift::RotateRight);
                let number = if rotates { number % u64::from(width.max(1)) } else { number };
                self.out.graph.number(32, number)
            }
            // A negative one is an error in a simulation.
            None => {
                let sign = u32::from(amount.ty.is_signed());
                let bits = self.out.graph.width(amount.value) - sign;
                self.out.graph.slice(amount.value, 0, bits.max(1))
            }
        };
        let graph = &mut self.out.graph;
        let result = match shift {
            _ if width == 0 => value.value,
            Shift::Left => graph.shift_left(value.value, distance),
            Shift::Right => graph.shift_right(value.value, distance, false),
            Shift::RightSigned => graph.shift_right(value.value, distance, true),
            Shift::RotateLeft | Shift::RotateRight => {
                self.rotate(value.value, distance, shift == Shift::RotateLeft)
            }
        };
        let numeric =
            matches!(value.ty.array_kind(), Some(ArrayKind::Unsigned | ArrayKind::Signed));
        let ty =
            if numeric { value.ty.with_bounds(Some(Bounds::down_from(width))) } else { value.ty };
        Ok(Typed { value: result, ty })
    }

    fn rotate(&mut self, value: Value, distance: Value, left: bool) -> Value {
        let graph = &mut self.out.graph;
        let width = graph.width(value);
        let inner = graph.width(distance).max(33 - width.leading_zeros());
        let distance = graph.extend(distance, inner, false);
        let count = graph.number(inner, u64::from(width));
        let mut distance = graph.remainder(distance, count);
        if left {
            distance = graph.sub(count, distance);
        }
        let twice = graph.concat(&[value, value]);
        let shifted = graph.shift_right(twice, distance, false);
        graph.slice(shifted, 0, width)
    }

    fn concat(
        &mut self,
        parts: &[Expr; 2],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let [left, right] = parts;
        let (flex_a, flex_b) = (self.needs_type(left, scope), self.needs_type(right, scope));
        let expected = expected.map(|ty| ty.with_bounds(None));
        let first = if flex_a { None } else { Some(self.eval(left, scope, None)?) };
        let second = if flex_b { None } else { Some(self.eval(right, scope, None)?) };
        let known = [&first, &second]
            .into_iter()
            .flatten()
            .find(|value| value.ty.array_kind().is_some() && !self.is_element(value, &expected))
            .map(|value| value.ty.with_bounds(None));
        let Some(ty) = known.or(expected).filter(|ty| ty.array_kind().is_some()) else {
            return error(span, "the type of this array is not clear here");
        };
        let (a, count_a) = self.joined_part(first, left, scope, &ty)?;
        let (b, count_b) = self.joined_part(second, right, scope, &ty)?;
        let list = if ty.is_vector() { [b, a] } else { [a, b] };
        let value = self.out.graph.concat(&list);
        let bounds = super::expression::first_bounds(&ty, count_a + count_b);
        Ok(Typed { value, ty: ty.with_bounds(Some(bounds)) })
    }

    /// Whether a value is one element of the array that is expected, such as a word of a memory.
    fn is_element(&self, value: &Typed, expected: &Option<Type>) -> bool {
        expected
            .as_ref()
            .and_then(Type::element)
            .is_some_and(|element| element.has_same_base(&value.ty))
    }

    /// One side of `&`, which is an array or one element. Returns its number of elements.
    fn joined_part(
        &mut self,
        value: Option<Typed>,
        expr: &Expr,
        scope: ScopeId,
        ty: &Type,
    ) -> Result<(Value, u32)> {
        let Some(element) = ty.element().cloned() else {
            return error(expr.span, "expected an array");
        };
        let value = match value {
            Some(value) => value,
            None if self.is_character(expr) => self.eval(expr, scope, Some(&element))?,
            None => self.eval(expr, scope, Some(ty))?,
        };
        if value.ty.has_same_base(&element) {
            let value = self.fit(value, &element, expr.span)?;
            return Ok((value.value, 1));
        }
        let value = self.fit(value, ty, expr.span)?;
        let value = self.ascending(value);
        let count = value.ty.bounds().map_or(0, Bounds::count) as u32;
        Ok((value.value, count))
    }
}

fn opposite(shift: Shift) -> Shift {
    match shift {
        Shift::Left => Shift::Right,
        Shift::Right | Shift::RightSigned => Shift::Left,
        Shift::RotateLeft => Shift::RotateRight,
        Shift::RotateRight => Shift::RotateLeft,
    }
}
