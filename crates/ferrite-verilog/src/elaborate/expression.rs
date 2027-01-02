//! Evaluates expressions with the rules for width and sign of IEEE 1364-2005, clause 5, which IEEE
//! 1800-2017 keeps.

use ferrite_base::{Span, Symbol};
use ferrite_ir::{Bits, Value};

use super::branch::Pattern;
use super::{Elaborator, MAX_BITS, Result, ScopeId, error};
use crate::syntax::tree::{Binary, CaseKind, Expr, ExprKind, Unary};

impl Elaborator<'_> {
    /// Width and sign of an expression on its own.
    pub(super) fn type_of(&mut self, expr: &Expr, scope: ScopeId) -> Result<(u32, bool)> {
        match &expr.kind {
            ExprKind::Number { bits, signed } => Ok((bits.width(), *signed)),
            ExprKind::Text(bytes) => Ok((bytes.len().max(1) as u32 * 8, false)),
            // Its one bit fills the width of the surroundings.
            ExprKind::Fill(_) => Ok((1, false)),
            ExprKind::Name(_)
            | ExprKind::Scoped(..)
            | ExprKind::Member(..)
            | ExprKind::Index(..)
            | ExprKind::Range(_)
            | ExprKind::Part { .. } => {
                let data_type = self.place_type(expr, scope)?;
                Ok((data_type.width, data_type.signed))
            }
            ExprKind::Cast(parts) => self.cast_type(parts, scope),
            ExprKind::Pattern(Some(name), _) => {
                let data_type = self.pattern_type(name, scope)?;
                Ok((data_type.width, data_type.signed))
            }
            ExprKind::Inside(..) => Ok((1, false)),
            ExprKind::Reverse(_, list) => Ok((self.total_width(list, scope, expr.span)?, false)),
            ExprKind::Type(_) => error(expr.span, "this is a type, not a value"),
            ExprKind::Pattern(None, _) | ExprKind::RepeatPattern(..) => {
                error(expr.span, "a pattern needs a type, as in `name'{...}`")
            }
            ExprKind::ValueRange(_) => error(expr.span, "a range cannot stand here"),
            ExprKind::Unary(Unary::Plus | Unary::Minus | Unary::Not, operand) => {
                self.type_of(operand, scope)
            }
            ExprKind::Unary(..) => Ok((1, false)),
            ExprKind::Binary(op, parts) => match op {
                Binary::Power
                | Binary::ShiftLeft
                | Binary::ShiftRight
                | Binary::ShiftRightSigned => self.type_of(&parts[0], scope),
                op if is_arithmetic(*op) => self.common_type(&parts[0], &parts[1], scope),
                _ => Ok((1, false)),
            },
            ExprKind::Conditional(parts) => self.common_type(&parts[1], &parts[2], scope),
            ExprKind::Concat(list) => Ok((self.total_width(list, scope, expr.span)?, false)),
            ExprKind::Repeat(count, list) => {
                let count = self.repeat_count(count, scope)?;
                let width = u64::from(self.total_width(list, scope, expr.span)?) * count;
                Ok((self.checked_width(width, expr.span)?, false))
            }
            ExprKind::Call(name, _) => {
                let data_type = self.result_type(name, scope, expr.span)?;
                Ok((data_type.width, data_type.signed))
            }
            ExprKind::SystemCall(name, arguments) => {
                self.system_type(*name, arguments, scope, expr.span)
            }
        }
    }

    fn common_type(&mut self, a: &Expr, b: &Expr, scope: ScopeId) -> Result<(u32, bool)> {
        let (width_a, signed_a) = self.type_of(a, scope)?;
        let (width_b, signed_b) = self.type_of(b, scope)?;
        Ok((width_a.max(width_b), signed_a && signed_b))
    }

    fn checked_width(&self, width: u64, span: Span) -> Result<u32> {
        if width > MAX_BITS {
            return error(span, "this expression is too wide");
        }
        Ok(width as u32)
    }

    fn total_width(&mut self, list: &[Expr], scope: ScopeId, span: Span) -> Result<u32> {
        let mut width = 0;
        for expr in list {
            width += u64::from(self.type_of(expr, scope)?.0);
        }
        self.checked_width(width, span)
    }

    pub(super) fn repeat_count(&mut self, count: &Expr, scope: ScopeId) -> Result<u64> {
        match u64::try_from(self.integer(count, scope)?) {
            Ok(number) if number <= MAX_BITS => Ok(number),
            _ => error(count.span, "this cannot be repeated so many times"),
        }
    }

    /// Evaluates an expression on its own. Returns the value and whether it is signed.
    pub(super) fn free(&mut self, expr: &Expr, scope: ScopeId) -> Result<(Value, bool)> {
        let (width, signed) = self.type_of(expr, scope)?;
        Ok((self.eval(expr, scope, width, signed)?, signed))
    }

    /// Evaluates the right side of an assignment to `width` bits.
    pub(super) fn sized(&mut self, expr: &Expr, scope: ScopeId, width: u32) -> Result<Value> {
        let (own, signed) = self.type_of(expr, scope)?;
        let value = self.eval(expr, scope, own.max(width), signed)?;
        Ok(self.out.graph.slice(value, 0, width))
    }

    /// Evaluates a condition to one bit.
    pub(super) fn condition(&mut self, expr: &Expr, scope: ScopeId) -> Result<Value> {
        let (value, _) = self.free(expr, scope)?;
        Ok(self.out.graph.reduce_or(value))
    }

    /// Runs `f`, in which `z` may appear in numbers.
    pub(super) fn with_z<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.z_allowed, true);
        let result = f(self);
        self.z_allowed = before;
        result
    }

    /// Refuses `z`, which would need a driver that can be switched off.
    fn check_z(&self, value: Value, expr: &Expr) -> Result<()> {
        let leaf = matches!(
            expr.kind,
            ExprKind::Number { .. } | ExprKind::Fill(_) | ExprKind::Name(_) | ExprKind::Scoped(..)
        );
        let has_z = |bits: &Bits| !bits.is_known() && (0..bits.width()).any(|at| bits.is_z(at));
        if leaf && !self.z_allowed && self.out.graph.constant_of(value).is_some_and(has_z) {
            return error(expr.span, "`z` is not supported, except in patterns of case statements");
        }
        Ok(())
    }

    /// Evaluates a constant expression.
    pub(super) fn constant(&mut self, expr: &Expr, scope: ScopeId) -> Result<(Bits, bool)> {
        let (value, signed) = self.with_z(|this| this.free(expr, scope))?;
        match self.out.graph.constant_of(value) {
            Some(bits) => Ok((bits.clone(), signed)),
            None => error(expr.span, "this must be constant"),
        }
    }

    /// Evaluates a constant expression to a number.
    pub(super) fn integer(&mut self, expr: &Expr, scope: ScopeId) -> Result<i64> {
        let (bits, signed) = self.constant(expr, scope)?;
        match bits.to_i64(signed) {
            Some(number) if number.unsigned_abs() < 1 << 40 => Ok(number),
            _ => error(expr.span, "this must be a known number of moderate size"),
        }
    }

    /// Evaluates an expression with the width and sign of its surroundings.
    pub(super) fn eval(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        width: u32,
        signed: bool,
    ) -> Result<Value> {
        let value = match &expr.kind {
            ExprKind::Number { bits, .. } => self.out.graph.constant(bits.clone()),
            ExprKind::Text(bytes) => self.text(bytes),
            ExprKind::Fill(digit) => self.fill(*digit, width),
            ExprKind::Cast(parts) => self.cast(parts, scope)?,
            ExprKind::Pattern(Some(name), parts) => {
                let data_type = self.pattern_type(name, scope)?;
                self.pattern(parts, scope, &data_type, expr.span)?
            }
            ExprKind::Inside(value, list) => self.is_inside(value, list, scope)?,
            ExprKind::Reverse(slice, list) => {
                let slice = self.slice_width(slice.as_deref(), scope)?;
                let value = self.concat(list, scope)?;
                self.reverse(value, slice)
            }
            ExprKind::Type(_)
            | ExprKind::Pattern(None, _)
            | ExprKind::RepeatPattern(..)
            | ExprKind::ValueRange(_) => {
                self.type_of(expr, scope)?;
                return error(expr.span, "this is not a value");
            }
            ExprKind::Name(_)
            | ExprKind::Scoped(..)
            | ExprKind::Member(..)
            | ExprKind::Index(..)
            | ExprKind::Range(_)
            | ExprKind::Part { .. } => {
                let place = self.place(expr, scope)?;
                self.read_place(&place)
            }
            ExprKind::Unary(op, operand) => {
                return self.unary(*op, operand, scope, width, signed);
            }
            ExprKind::Binary(op, parts) => {
                return self.binary(*op, parts, scope, width, signed);
            }
            ExprKind::Conditional(parts) => {
                let condition = self.condition(&parts[0], scope)?;
                let when_true = self.eval(&parts[1], scope, width, signed)?;
                let when_false = self.eval(&parts[2], scope, width, signed)?;
                return Ok(self.out.graph.mux(condition, when_true, when_false));
            }
            ExprKind::Concat(list) => self.concat(list, scope)?,
            ExprKind::Repeat(count, list) => {
                let count = self.repeat_count(count, scope)?;
                let part = self.concat(list, scope)?;
                self.checked_width(count * u64::from(self.out.graph.width(part)), expr.span)?;
                self.out.graph.concat(&vec![part; count as usize])
            }
            ExprKind::Call(name, arguments) => {
                self.call_function(name, arguments, scope, expr.span)?
            }
            ExprKind::SystemCall(name, arguments) => {
                self.system_call(*name, arguments, scope, expr.span)?
            }
        };
        self.check_z(value, expr)?;
        Ok(self.out.graph.extend(value, width, signed))
    }

    /// A word of equal bits.
    fn fill(&mut self, digit: u8, width: u32) -> Value {
        let bits = match digit {
            b'0' => Bits::zero(width),
            b'1' => Bits::ones(width),
            _ => {
                let mut bits = Bits::unknown(width);
                if digit == b'z' {
                    (0..width).for_each(|at| bits.set_z(at));
                }
                bits
            }
        };
        self.out.graph.constant(bits)
    }

    fn text(&mut self, bytes: &[u8]) -> Value {
        let mut bits = Bits::zero(bytes.len().max(1) as u32 * 8);
        for (place, byte) in bytes.iter().rev().enumerate() {
            for bit in 0..8 {
                bits.set(place as u32 * 8 + bit, Some(byte >> bit & 1 == 1));
            }
        }
        self.out.graph.constant(bits)
    }

    fn concat(&mut self, list: &[Expr], scope: ScopeId) -> Result<Value> {
        let mut parts = Vec::with_capacity(list.len());
        for expr in list.iter().rev() {
            parts.push(self.free(expr, scope)?.0);
        }
        Ok(self.out.graph.concat(&parts))
    }

    fn unary(
        &mut self,
        op: Unary,
        operand: &Expr,
        scope: ScopeId,
        width: u32,
        signed: bool,
    ) -> Result<Value> {
        if matches!(op, Unary::Plus | Unary::Minus | Unary::Not) {
            let value = self.eval(operand, scope, width, signed)?;
            let graph = &mut self.out.graph;
            return Ok(match op {
                Unary::Minus => {
                    let zero = graph.number(width, 0);
                    graph.sub(zero, value)
                }
                Unary::Not => graph.not(value),
                _ => value,
            });
        }
        let (value, _) = self.free(operand, scope)?;
        let graph = &mut self.out.graph;
        let (bit, invert) = match op {
            Unary::And => (graph.reduce_and(value), false),
            Unary::Nand => (graph.reduce_and(value), true),
            Unary::Xor => (graph.reduce_xor(value), false),
            Unary::Xnor => (graph.reduce_xor(value), true),
            Unary::Nor | Unary::LogicalNot => (graph.reduce_or(value), true),
            _ => (graph.reduce_or(value), false),
        };
        let bit = if invert { graph.not(bit) } else { bit };
        Ok(graph.zero_extend(bit, width))
    }

    fn binary(
        &mut self,
        op: Binary,
        parts: &[Expr; 2],
        scope: ScopeId,
        width: u32,
        signed: bool,
    ) -> Result<Value> {
        let [left, right] = parts;
        if is_arithmetic(op) {
            let a = self.eval(left, scope, width, signed)?;
            let b = self.eval(right, scope, width, signed)?;
            return Ok(self.arithmetic(op, a, b, signed));
        }
        match op {
            Binary::ShiftLeft | Binary::ShiftRight | Binary::ShiftRightSigned => {
                let value = self.eval(left, scope, width, signed)?;
                let (amount, _) = self.free(right, scope)?;
                let graph = &mut self.out.graph;
                Ok(match op {
                    Binary::ShiftLeft => graph.shift_left(value, amount),
                    _ => {
                        let signed = op == Binary::ShiftRightSigned && signed;
                        graph.shift_right(value, amount, signed)
                    }
                })
            }
            Binary::Power => self.power(left, right, scope, width, signed),
            _ => {
                let bit = self.compare(op, left, right, scope)?;
                Ok(self.out.graph.zero_extend(bit, width))
            }
        }
    }

    fn arithmetic(&mut self, op: Binary, a: Value, b: Value, signed: bool) -> Value {
        let graph = &mut self.out.graph;
        match op {
            Binary::Mul => graph.mul(a, b),
            Binary::Add => graph.add(a, b),
            Binary::Sub => graph.sub(a, b),
            Binary::And => graph.and(a, b),
            Binary::Or => graph.or(a, b),
            Binary::Xor => graph.xor(a, b),
            Binary::Xnor => {
                let differ = graph.xor(a, b);
                graph.not(differ)
            }
            Binary::Div | Binary::Rem if signed => self.divide_signed(op, a, b),
            Binary::Div => graph.divide(a, b),
            _ => graph.remainder(a, b),
        }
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
        let (a, b) = (self.negate_if(sign_a, a), self.negate_if(sign_b, b));
        if op == Binary::Div {
            let quotient = self.out.graph.divide(a, b);
            let negative = self.out.graph.xor(sign_a, sign_b);
            return self.negate_if(negative, quotient);
        }
        // The remainder has the sign of the first operand.
        let rest = self.out.graph.remainder(a, b);
        self.negate_if(sign_a, rest)
    }

    fn power(
        &mut self,
        base: &Expr,
        exponent: &Expr,
        scope: ScopeId,
        width: u32,
        signed: bool,
    ) -> Result<Value> {
        let value = self.eval(base, scope, width, signed)?;
        let (exponent_value, exponent_signed) = self.free(exponent, scope)?;
        let graph = &mut self.out.graph;
        let known = graph.constant_of(value).map(|bits| bits.to_i64(signed));
        let count = graph.constant_of(exponent_value).map(|bits| bits.to_i64(exponent_signed));
        match (known, count) {
            (_, Some(Some(count))) if (0..=4096).contains(&count) => {
                let mut result = graph.number(width, 1);
                for _ in 0..count {
                    result = graph.mul(result, value);
                }
                Ok(result)
            }
            (Some(Some(2)), None) if !exponent_signed => {
                let one = graph.number(width, 1);
                Ok(graph.shift_left(one, exponent_value))
            }
            _ => error(exponent.span, "a power needs a small constant exponent, or the base 2"),
        }
    }

    /// Whether a value equals one in which unknown bits of a constant match anything.
    pub(super) fn matches(
        &mut self,
        value: &Expr,
        pattern: &Expr,
        scope: ScopeId,
    ) -> Result<Value> {
        let (width, signed) = self.common_type(value, pattern, scope)?;
        let value = self.eval(value, scope, width, signed)?;
        let pattern = self.with_z(|this| this.eval(pattern, scope, width, signed))?;
        let bits = self.out.graph.constant_of(pattern).cloned();
        Ok(match bits {
            Some(bits) => self.match_constant(value, &Pattern::new(CaseKind::X, &bits)),
            None => self.out.graph.equal(value, pattern),
        })
    }

    pub(super) fn compare(
        &mut self,
        op: Binary,
        left: &Expr,
        right: &Expr,
        scope: ScopeId,
    ) -> Result<Value> {
        if matches!(op, Binary::Matches | Binary::Differs) {
            let hit = self.matches(left, right, scope)?;
            return Ok(if op == Binary::Matches { hit } else { self.out.graph.not(hit) });
        }
        if matches!(
            op,
            Binary::LogicalAnd | Binary::LogicalOr | Binary::Implies | Binary::Equivalent
        ) {
            let (a, b) = (self.condition(left, scope)?, self.condition(right, scope)?);
            let graph = &mut self.out.graph;
            return Ok(match op {
                Binary::LogicalAnd => graph.and(a, b),
                Binary::LogicalOr => graph.or(a, b),
                Binary::Implies => {
                    let not = graph.not(a);
                    graph.or(not, b)
                }
                _ => graph.equal(a, b),
            });
        }
        let (width, signed) = self.common_type(left, right, scope)?;
        let a = self.eval(left, scope, width, signed)?;
        let b = self.eval(right, scope, width, signed)?;
        let graph = &mut self.out.graph;
        let (a, b, invert) = match op {
            Binary::Equal => return Ok(graph.equal(a, b)),
            Binary::NotEqual => {
                let equal = graph.equal(a, b);
                return Ok(graph.not(equal));
            }
            Binary::Less => (a, b, false),
            Binary::Greater => (b, a, false),
            Binary::GreaterEqual => (a, b, true),
            _ => (b, a, true),
        };
        let less = if signed { graph.less_signed(a, b) } else { graph.less(a, b) };
        Ok(if invert { graph.not(less) } else { less })
    }

    fn system_type(
        &mut self,
        name: Symbol,
        arguments: &[Expr],
        scope: ScopeId,
        span: Span,
    ) -> Result<(u32, bool)> {
        let text = self.names.name(name).to_owned();
        match (text.as_str(), arguments) {
            ("$signed", [argument]) => Ok((self.type_of(argument, scope)?.0, true)),
            ("$unsigned", [argument]) => Ok((self.type_of(argument, scope)?.0, false)),
            (
                "$clog2" | "$countones" | "$bits" | "$size" | "$left" | "$right" | "$low" | "$high",
                [_],
            ) => Ok((32, true)),
            ("$onehot" | "$onehot0", [_]) => Ok((1, false)),
            _ => error(span, format!("`{text}` is not supported here for synthesis")),
        }
    }

    fn system_call(
        &mut self,
        name: Symbol,
        arguments: &[Expr],
        scope: ScopeId,
        span: Span,
    ) -> Result<Value> {
        self.system_type(name, arguments, scope, span)?;
        let text = self.names.name(name).to_owned();
        if matches!(text.as_str(), "$bits" | "$size" | "$left" | "$right" | "$low" | "$high") {
            return self.type_query(&text, &arguments[0], scope);
        }
        if text != "$clog2" {
            let (value, _) = self.free(&arguments[0], scope)?;
            return Ok(match text.as_str() {
                "$countones" => self.count_ones(value),
                "$onehot" => self.is_one_hot(value, false),
                "$onehot0" => self.is_one_hot(value, true),
                _ => value,
            });
        }
        let (bits, _) = self.constant(&arguments[0], scope)?;
        if !bits.is_known() {
            return error(span, "this must be a known number");
        }
        let less = bits.sub(&Bits::from_u64(bits.width(), 1));
        let top = (0..less.width()).rev().find(|&bit| less.get(bit) == Some(true));
        let result = if bits.is_zero() { 0 } else { top.map_or(0, |top| top + 1) };
        Ok(self.out.graph.number(32, u64::from(result)))
    }
}

/// Whether the operands have the width of the result.
fn is_arithmetic(op: Binary) -> bool {
    matches!(
        op,
        Binary::Mul
            | Binary::Div
            | Binary::Rem
            | Binary::Add
            | Binary::Sub
            | Binary::And
            | Binary::Or
            | Binary::Xor
            | Binary::Xnor
    )
}
