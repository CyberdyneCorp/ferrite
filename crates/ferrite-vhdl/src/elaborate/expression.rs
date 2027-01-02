//! Evaluates expressions.
//!
//! The type of a literal or aggregate depends on what stands around it. Everything else has a type
//! of its own, so an operator looks at such an operand first and takes its type for the other one.
//! This way, each expression is evaluated once.

use ferrite_base::{Span, Symbol};
use ferrite_ir::Value;

use super::types::{Bounds, Type};
use super::{Callable, Elaborator, Entity, Result, ScopeId, Typed, error};
use crate::syntax::tree::{Binary, Expr, ExprKind, Unary};

impl Elaborator<'_> {
    /// Evaluates an expression. `expected` helps literals, and is not checked.
    pub(super) fn eval(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        expected: Option<&Type>,
    ) -> Result<Typed> {
        self.nested(expr.span, |this| this.eval_kind(expr, scope, expected))
    }

    fn eval_kind(&mut self, expr: &Expr, scope: ScopeId, expected: Option<&Type>) -> Result<Typed> {
        match &expr.kind {
            ExprKind::Integer(number) => {
                let like = expected.filter(|ty| ty.is_integer()).cloned();
                Ok(self.integer(*number, &like.unwrap_or(Type::universal(0, 0))))
            }
            ExprKind::Real => error(expr.span, "real numbers are not supported"),
            ExprKind::Text(text) => self.text(*text, expected, expr.span),
            ExprKind::Aggregate(list) => self.aggregate(list, scope, expected, expr.span),
            ExprKind::Qualified(mark, value) => {
                let super::name::Denoted::Type(ty) = self.denote(mark, scope, None)? else {
                    return error(mark.span, "expected a type");
                };
                let value = self.eval(value, scope, Some(&ty))?;
                self.fit(value, &ty, expr.span)
            }
            ExprKind::Unary(op, operand) => self.unary(*op, operand, scope, expected, expr.span),
            ExprKind::Binary(op, parts) => self.binary(*op, parts, scope, expected, expr.span),
            ExprKind::Range { .. } => error(expr.span, "a range is not a value"),
            ExprKind::Others | ExprKind::Open => error(expr.span, "expected a value"),
            _ => {
                let found = self.denote(expr, scope, expected)?;
                self.value_of(found, scope, expected, expr.span)
            }
        }
    }

    /// Evaluates an expression to a value of exactly this type.
    pub(super) fn eval_as(&mut self, expr: &Expr, scope: ScopeId, ty: &Type) -> Result<Typed> {
        let value = self.eval(expr, scope, Some(ty))?;
        self.fit(value, ty, expr.span)
    }

    /// Evaluates a condition to one bit. VHDL-2008 takes a bit for one, too.
    pub(super) fn condition(&mut self, expr: &Expr, scope: ScopeId) -> Result<Value> {
        let value = self.eval(expr, scope, None)?;
        if value.ty.is_logic()
            || [&self.standard.boolean, &self.standard.bit]
                .iter()
                .any(|ty| ty.has_same_base(&value.ty))
        {
            return Ok(value.value);
        }
        error(expr.span, format!("a condition cannot have type `{}`", value.ty.name()))
    }

    /// Evaluates a constant integer or value of an enumeration to its number.
    pub(super) fn constant_number(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        expected: Option<&Type>,
    ) -> Result<(i64, Type)> {
        let value = self.eval(expr, scope, expected)?;
        if !matches!(value.ty, Type::Integer { .. } | Type::Enumeration(_)) {
            return error(expr.span, "expected an integer or a value of an enumeration");
        }
        match self.number_of(&value) {
            Some(number) => Ok((number, value.ty)),
            None => error(expr.span, "this must be constant"),
        }
    }

    /// Whether the type of an expression depends on its surroundings.
    pub(super) fn needs_type(&self, expr: &Expr, scope: ScopeId) -> bool {
        match &expr.kind {
            ExprKind::Text(_) | ExprKind::Aggregate(_) => true,
            ExprKind::Name(name) => {
                let Ok(Some(Entity::Overloads(list))) = self.lookup(*name, scope, expr.span) else {
                    return false;
                };
                let literals = list.iter().filter(|one| matches!(one, Callable::Literal(..)));
                literals.count() > 1
            }
            ExprKind::Unary(op, operand) => {
                !matches!(op, Unary::Condition) && self.needs_type(operand, scope)
            }
            ExprKind::Binary(Binary::Compare(_) | Binary::Match(_), _) => false,
            ExprKind::Binary(Binary::Shift(_) | Binary::Power, parts) => {
                self.needs_type(&parts[0], scope)
            }
            ExprKind::Binary(_, parts) => parts.iter().all(|part| self.needs_type(part, scope)),
            _ => false,
        }
    }

    /// Whether an expression is a single character, such as `'0'`.
    pub(super) fn is_character(&self, expr: &Expr) -> bool {
        matches!(expr.kind, ExprKind::Name(name) if self.names.name(name).starts_with('\''))
    }

    fn text(&mut self, text: Symbol, expected: Option<&Type>, span: Span) -> Result<Typed> {
        let Some((ty, Type::Enumeration(info))) =
            expected.and_then(|ty| ty.element().map(|element| (ty.clone(), element.clone())))
        else {
            return error(span, "the type of this text is not clear here");
        };
        let text = self.names.name(text).to_owned();
        let mut parts = Vec::new();
        for c in text.chars() {
            let literal = self.names.intern(&format!("'{c}'"));
            let Some(position) = info.literals.iter().position(|&found| found == literal) else {
                return error(span, format!("`{}` has no value '{c}'", info.name));
            };
            parts.push(self.literal_value(&info, position, span)?.value);
        }
        let count = parts.len() as u32;
        if ty.is_vector() {
            parts.reverse();
        }
        let value = self.join_bits(&parts);
        Ok(Typed { value, ty: ty.with_bounds(Some(first_bounds(&ty, count))) })
    }
}

/// The bounds of an array that only its number of elements gives.
pub(super) fn first_bounds(ty: &Type, count: u32) -> Bounds {
    let first = match ty {
        Type::Array { base, .. } => match base.index {
            Type::Integer { low, .. } => low,
            _ => 0,
        },
        _ => 0,
    };
    let right = first.saturating_add(i64::from(count) - 1);
    Bounds { left: first, right, descending: false }
}
