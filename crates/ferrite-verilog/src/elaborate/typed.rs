//! Values whose meaning depends on the type that they are assigned to, and casts.

use std::rc::Rc;

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};

use super::types::{Shape, Type};
use super::{Elaborator, Result, ScopeId, error};
use crate::syntax::tree::{Expr, ExprKind, PatternKey, TypeKind};

/// What a cast converts to.
enum CastTo {
    Type(Rc<Type>),
    Sign(bool),
    Width(u32),
}

fn is_pattern(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Pattern(None, _) | ExprKind::RepeatPattern(..) => true,
        ExprKind::Conditional(parts) => is_pattern(&parts[1]) || is_pattern(&parts[2]),
        _ => false,
    }
}

impl Elaborator<'_> {
    /// Evaluates the right side of an assignment to something with a type.
    pub(super) fn typed(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        data_type: &Rc<Type>,
    ) -> Result<Value> {
        let array = data_type.unpacked().is_some();
        match &expr.kind {
            ExprKind::Pattern(None, parts) => self.pattern(parts, scope, data_type, expr.span),
            ExprKind::RepeatPattern(count, list) => {
                let count = self.repeat_count(count, scope)?;
                let list: Vec<_> = (0..count).flat_map(|_| list).collect();
                self.in_order(&list, scope, data_type, expr.span)
            }
            ExprKind::Conditional(parts) if array || is_pattern(expr) => {
                let condition = self.condition(&parts[0], scope)?;
                let when_true = self.typed(&parts[1], scope, data_type)?;
                let when_false = self.typed(&parts[2], scope, data_type)?;
                Ok(self.out.graph.mux(condition, when_true, when_false))
            }
            _ if array => {
                let (value, from) = self.array_value(expr, scope)?;
                self.convert(value, &from, data_type, expr.span)
            }
            _ => self.sized(expr, scope, data_type.width),
        }
    }

    /// Evaluates a whole array.
    fn array_value(&mut self, expr: &Expr, scope: ScopeId) -> Result<(Value, Rc<Type>)> {
        match &expr.kind {
            ExprKind::Call(name, arguments) => {
                let data_type = self.result_type(name, scope, expr.span)?;
                Ok((self.call_function(name, arguments, scope, expr.span)?, data_type))
            }
            ExprKind::Pattern(Some(name), parts) => {
                let data_type = self.pattern_type(name, scope)?;
                Ok((self.pattern(parts, scope, &data_type, expr.span)?, data_type))
            }
            ExprKind::Name(_)
            | ExprKind::Scoped(..)
            | ExprKind::Member(..)
            | ExprKind::Index(..)
            | ExprKind::Range(_)
            | ExprKind::Part { .. } => {
                let place = self.any_place(expr, scope)?;
                Ok((self.read_place(&place), place.data_type))
            }
            _ => error(expr.span, "an array can only be assigned from another one"),
        }
    }

    /// Converts a value to another type, as an assignment does.
    pub(super) fn convert(
        &mut self,
        value: Value,
        from: &Type,
        to: &Type,
        span: Span,
    ) -> Result<Value> {
        let (source, target) = match (from.unpacked(), to.unpacked()) {
            (None, None) => return Ok(self.out.graph.extend(value, to.width, from.signed)),
            (Some(source), Some(target)) => (source, target),
            _ => return error(span, "an array can only be assigned from another one"),
        };
        let count = |(left, right, _): (i64, i64, _)| left.abs_diff(right);
        if count(source) != count(target) || source.2.width != target.2.width {
            return error(span, "the arrays have different sizes");
        }
        // The first elements belong together, and the one with the lowest index has the lowest bits.
        let reverse = (source.0 > source.1) != (target.0 > target.1) && count(source) > 0;
        if !reverse && source.2.unpacked().is_none() {
            return Ok(value);
        }
        let width = source.2.width;
        let mut parts = Vec::new();
        for at in 0..=count(source) as u32 {
            let part = self.out.graph.slice(value, at * width, width);
            parts.push(self.convert(part, source.2, target.2, span)?);
        }
        if reverse {
            parts.reverse();
        }
        Ok(self.out.graph.concat(&parts))
    }

    pub(super) fn pattern_type(&mut self, name: &Expr, scope: ScopeId) -> Result<Rc<Type>> {
        match self.named_type(name, scope)? {
            Some(data_type) => Ok(data_type),
            None => error(name.span, "expected a type before the pattern"),
        }
    }

    /// The elements or members that a type has, the first one first.
    fn parts_of(data_type: &Type, span: Span) -> Result<Vec<Rc<Type>>> {
        match &data_type.shape {
            Shape::Struct { union: true, .. } => {
                error(span, "a pattern for a union is not supported")
            }
            Shape::Struct { fields, .. } => {
                Ok(fields.iter().map(|field| field.data_type.clone()).collect())
            }
            Shape::Array { left, right, element, .. } => {
                Ok(vec![element.clone(); left.abs_diff(*right) as usize + 1])
            }
            _ => Ok(std::iter::repeat_n(Rc::new(Type::bit()), data_type.width as usize).collect()),
        }
    }

    /// Joins the values of all elements or members, the first one first.
    fn join_parts(&mut self, mut values: Vec<Value>, data_type: &Type) -> Value {
        // An array has its lowest index in the lowest bits, and all others their last part.
        let ascending = data_type.unpacked().is_some_and(|(left, right, _)| left <= right);
        if !ascending {
            values.reverse();
        }
        self.out.graph.concat(&values)
    }

    fn in_order(
        &mut self,
        list: &[&Expr],
        scope: ScopeId,
        data_type: &Type,
        span: Span,
    ) -> Result<Value> {
        let types = Self::parts_of(data_type, span)?;
        if types.len() != list.len() {
            let message = format!("this needs {} values, not {}", types.len(), list.len());
            return error(span, message);
        }
        let mut values = Vec::with_capacity(list.len());
        for (expr, data_type) in list.iter().zip(&types) {
            values.push(self.typed(expr, scope, data_type)?);
        }
        Ok(self.join_parts(values, data_type))
    }

    pub(super) fn pattern(
        &mut self,
        parts: &[(PatternKey, Expr)],
        scope: ScopeId,
        data_type: &Rc<Type>,
        span: Span,
    ) -> Result<Value> {
        if parts.iter().all(|(key, _)| matches!(key, PatternKey::Position)) {
            let list: Vec<&Expr> = parts.iter().map(|(_, value)| value).collect();
            return self.in_order(&list, scope, data_type, span);
        }
        let types = Self::parts_of(data_type, span)?;
        let mut values: Vec<Option<Value>> = vec![None; types.len()];
        let mut default = None;
        for (key, value) in parts {
            let at = match key {
                PatternKey::Position => {
                    return error(value.span, "a pattern has names for all values or for none");
                }
                PatternKey::Default => {
                    default = Some(value);
                    continue;
                }
                PatternKey::Key(key) => self.key_place(key, scope, data_type)?,
            };
            if values[at].is_some() {
                return error(value.span, "this has a value already");
            }
            values[at] = Some(self.typed(value, scope, &types[at])?);
        }
        let mut all = Vec::with_capacity(types.len());
        for (value, part) in values.into_iter().zip(&types) {
            all.push(match (value, default) {
                (Some(value), _) => value,
                (None, Some(default)) => self.default_value(default, scope, part)?,
                (None, None) => return error(span, "the pattern leaves out a value"),
            });
        }
        Ok(self.join_parts(all, data_type))
    }

    /// The number of the element or member that a key names.
    fn key_place(&mut self, key: &Expr, scope: ScopeId, data_type: &Type) -> Result<usize> {
        if let Shape::Struct { fields, .. } = &data_type.shape {
            let ExprKind::Name(name) = key.kind else {
                return error(key.span, "expected the name of a member");
            };
            return match fields.iter().position(|field| field.name == name) {
                Some(at) => Ok(at),
                None => error(key.span, format!("there is no member `{}`", self.names.name(name))),
            };
        }
        let (left, right) = data_type.bounds();
        let index = self.integer(key, scope)?;
        if index < left.min(right) || index > left.max(right) {
            return error(key.span, "this index is outside of the array");
        }
        Ok(index.abs_diff(left) as usize)
    }

    /// The value after `default:`, which holds for every member inside of a member.
    fn default_value(
        &mut self,
        value: &Expr,
        scope: ScopeId,
        data_type: &Rc<Type>,
    ) -> Result<Value> {
        let inside = match &data_type.shape {
            Shape::Struct { union: false, .. } => true,
            _ => data_type.unpacked().is_some(),
        };
        if !inside || is_pattern(value) {
            return self.typed(value, scope, data_type);
        }
        let mut values = Vec::new();
        for part in Self::parts_of(data_type, value.span)? {
            values.push(self.default_value(value, scope, &part)?);
        }
        Ok(self.join_parts(values, data_type))
    }

    fn cast_to(&mut self, target: &Expr, scope: ScopeId) -> Result<CastTo> {
        if let ExprKind::Type(tree) = &target.kind
            && matches!(tree.kind, TypeKind::Implicit)
        {
            return Ok(CastTo::Sign(tree.signed.unwrap_or(false)));
        }
        if let Some(data_type) = self.named_type(target, scope)? {
            return Ok(CastTo::Type(data_type));
        }
        match self.integer(target, scope)? {
            width @ 1..=0x3ff_ffff => Ok(CastTo::Width(width as u32)),
            _ => error(target.span, "this is no width for a cast"),
        }
    }

    pub(super) fn cast_type(
        &mut self,
        [target, value]: &[Expr; 2],
        scope: ScopeId,
    ) -> Result<(u32, bool)> {
        match self.cast_to(target, scope)? {
            CastTo::Type(data_type) => Ok((data_type.width, data_type.signed)),
            CastTo::Sign(signed) => Ok((self.type_of(value, scope)?.0, signed)),
            CastTo::Width(width) => Ok((width, self.type_of(value, scope)?.1)),
        }
    }

    pub(super) fn cast(&mut self, [target, value]: &[Expr; 2], scope: ScopeId) -> Result<Value> {
        let width = match self.cast_to(target, scope)? {
            CastTo::Type(data_type) if data_type.unpacked().is_some() || is_pattern(value) => {
                return self.typed(value, scope, &data_type);
            }
            CastTo::Type(data_type) => data_type.width,
            CastTo::Sign(_) => return Ok(self.free(value, scope)?.0),
            CastTo::Width(width) => width,
        };
        if matches!(value.kind, ExprKind::Fill(_)) {
            return self.eval(value, scope, width, false);
        }
        let (value, signed) = self.free(value, scope)?;
        Ok(self.out.graph.extend(value, width, signed))
    }

    /// Whether a value is one of a list, where unknown bits of constants match anything.
    pub(super) fn is_inside(
        &mut self,
        value: &Expr,
        list: &[Expr],
        scope: ScopeId,
    ) -> Result<Value> {
        let mut any = self.out.graph.number(1, 0);
        for item in list {
            let hit = if let ExprKind::ValueRange(bounds) = &item.kind {
                self.in_range(value, bounds, scope)?
            } else if self.is_array(item, scope) {
                self.is_element(value, item, scope)?
            } else {
                self.matches(value, item, scope)?
            };
            any = self.out.graph.or(any, hit);
        }
        Ok(any)
    }

    fn in_range(&mut self, value: &Expr, bounds: &[Expr; 2], scope: ScopeId) -> Result<Value> {
        use crate::syntax::tree::Binary;
        let above = self.compare(Binary::GreaterEqual, value, &bounds[0], scope)?;
        let below = self.compare(Binary::LessEqual, value, &bounds[1], scope)?;
        Ok(self.out.graph.and(above, below))
    }

    /// Whether an expression names a whole array.
    fn is_array(&mut self, expr: &Expr, scope: ScopeId) -> bool {
        matches!(expr.kind, ExprKind::Name(_) | ExprKind::Scoped(..) | ExprKind::Member(..))
            && self.place_type(expr, scope).is_ok_and(|found| found.unpacked().is_some())
    }

    fn is_element(&mut self, value: &Expr, array: &Expr, scope: ScopeId) -> Result<Value> {
        let (all, data_type) = self.array_value(array, scope)?;
        let Some((left, right, element)) = data_type.unpacked() else {
            return error(array.span, "this is not an array");
        };
        if element.unpacked().is_some() {
            return error(array.span, "an array of arrays is not supported here");
        }
        let (width, signed) = self.type_of(value, scope)?;
        let (wide, signed) = (width.max(element.width), signed && element.signed);
        let value = self.eval(value, scope, wide, signed)?;
        let mut any = self.out.graph.number(1, 0);
        for at in 0..=left.abs_diff(right) as u32 {
            let graph = &mut self.out.graph;
            let one = graph.slice(all, at * element.width, element.width);
            let one = graph.extend(one, wide, signed);
            let hit = graph.equal(value, one);
            any = graph.or(any, hit);
        }
        Ok(any)
    }

    /// The type of the argument of `$bits` and others.
    fn argument_type(&mut self, expr: &Expr, scope: ScopeId) -> Result<Rc<Type>> {
        if let Some(data_type) = self.named_type(expr, scope)? {
            return Ok(data_type);
        }
        match &expr.kind {
            ExprKind::Name(_)
            | ExprKind::Scoped(..)
            | ExprKind::Member(..)
            | ExprKind::Index(..)
            | ExprKind::Range(_)
            | ExprKind::Part { .. } => self.place_type(expr, scope),
            _ => {
                let (width, signed) = self.type_of(expr, scope)?;
                Ok(Rc::new(Type::word(width, signed)))
            }
        }
    }

    /// The answer of a function about a type, such as `$bits`.
    pub(super) fn type_query(
        &mut self,
        function: &str,
        argument: &Expr,
        scope: ScopeId,
    ) -> Result<Value> {
        let data_type = self.argument_type(argument, scope)?;
        let (left, right) = data_type.bounds();
        let number = match function {
            "$left" => left,
            "$right" => right,
            "$low" => left.min(right),
            "$high" => left.max(right),
            "$size" => left.abs_diff(right) as i64 + 1,
            _ => i64::from(data_type.width),
        };
        Ok(self.out.graph.constant(Bits::from_i64(32, number)))
    }

    /// The number of bits that are 1.
    pub(super) fn count_ones(&mut self, value: Value) -> Value {
        let graph = &mut self.out.graph;
        let width = graph.width(value);
        let wide = 32 - width.leading_zeros();
        let mut sums: Vec<Value> = (0..width)
            .map(|at| {
                let bit = graph.slice(value, at, 1);
                graph.zero_extend(bit, wide)
            })
            .collect();
        while sums.len() > 1 {
            let pairs = sums.chunks(2);
            sums = pairs
                .map(|pair| match pair {
                    [a, b] => graph.add(*a, *b),
                    _ => pair[0],
                })
                .collect();
        }
        graph.zero_extend(sums[0], 32)
    }

    /// Whether exactly one bit is 1, or also none with `or_none`.
    pub(super) fn is_one_hot(&mut self, value: Value, or_none: bool) -> Value {
        let graph = &mut self.out.graph;
        let one = graph.number(graph.width(value), 1);
        let less = graph.sub(value, one);
        let rest = graph.and(value, less);
        let several = graph.reduce_or(rest);
        let single = graph.not(several);
        if or_none {
            return single;
        }
        let any = graph.reduce_or(value);
        graph.and(any, single)
    }

    /// Reverses the order of the slices of a word.
    pub(super) fn reverse(&mut self, value: Value, slice: u32) -> Value {
        let graph = &mut self.out.graph;
        let width = graph.width(value);
        let starts = (0..width).step_by(slice as usize);
        let mut parts: Vec<Value> =
            starts.map(|lo| graph.slice(value, lo, slice.min(width - lo))).collect();
        parts.reverse();
        graph.concat(&parts)
    }

    /// The width of the slices of a stream.
    pub(super) fn slice_width(&mut self, slice: Option<&Expr>, scope: ScopeId) -> Result<u32> {
        let Some(slice) = slice else { return Ok(1) };
        if let Some(data_type) = self.named_type(slice, scope)? {
            return Ok(data_type.width);
        }
        match self.integer(slice, scope)? {
            width @ 1..=0x3ff_ffff => Ok(width as u32),
            _ => error(slice.span, "this is no width for a slice"),
        }
    }
}
