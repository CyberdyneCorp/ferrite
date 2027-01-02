//! Ranges, and attributes such as `'length`.

use ferrite_base::{Span, Symbol};

use super::name::Denoted;
use super::types::{Bounds, Type};
use super::{Elaborator, Result, ScopeId, Typed, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{Association, Expr, ExprKind};

/// What an attribute looks at.
enum Prefix {
    /// The range of an array, or that of a type.
    Range(Bounds, Type),
    /// A type with values in an order.
    Type(Type),
}

impl Elaborator<'_> {
    /// The range that an expression gives, and the type of its values.
    pub(super) fn range(&mut self, expr: &Expr, scope: ScopeId) -> Result<(Bounds, Type)> {
        match &expr.kind {
            ExprKind::Range { bounds, descending } => {
                let (left, right) = (&bounds[0], &bounds[1]);
                let flexible = self.needs_type(left, scope);
                let (left, right, ty) = if flexible {
                    let (right, ty) = self.constant_number(right, scope, None)?;
                    (self.constant_number(left, scope, Some(&ty))?.0, right, ty)
                } else {
                    let (left, ty) = self.constant_number(left, scope, None)?;
                    (left, self.constant_number(right, scope, Some(&ty))?.0, ty)
                };
                Ok((Bounds { left, right, descending: *descending }, ty))
            }
            ExprKind::Apply(base, arguments) => match &base.kind {
                ExprKind::Attribute(prefix, name) => {
                    self.range_attribute(prefix, *name, arguments, scope, expr.span)
                }
                _ => error(expr.span, "expected a range"),
            },
            ExprKind::Attribute(prefix, name) => {
                self.range_attribute(prefix, *name, &[], scope, expr.span)
            }
            _ => match self.denote(expr, scope, None)? {
                Denoted::Type(ty) => match Self::type_bounds(&ty) {
                    Some(bounds) => Ok((bounds, ty)),
                    None => error(expr.span, format!("`{}` is not a range", ty.name())),
                },
                _ => error(expr.span, "expected a range"),
            },
        }
    }

    fn type_bounds(ty: &Type) -> Option<Bounds> {
        let (left, right) = match ty {
            Type::Integer { low, high, .. } => (*low, *high),
            Type::Enumeration(info) if !ty.is_logic() => (0, info.literals.len() as i64 - 1),
            _ => return None,
        };
        Some(Bounds { left, right, descending: false })
    }

    fn range_attribute(
        &mut self,
        prefix: &Expr,
        name: Symbol,
        arguments: &[Association],
        scope: ScopeId,
        span: Span,
    ) -> Result<(Bounds, Type)> {
        let reversed = self.names.name(name) == "reverse_range";
        if name != kw::RANGE && !reversed {
            return error(span, "expected a range");
        }
        self.check_dimension(arguments, span)?;
        match self.prefix(prefix, scope)? {
            Prefix::Range(bounds, index) => {
                Ok((if reversed { bounds.reversed() } else { bounds }, index))
            }
            Prefix::Type(_) => error(span, "only arrays have this attribute"),
        }
    }

    /// Attributes of arrays may have the number of a dimension, of which there is one.
    fn check_dimension(&self, arguments: &[Association], span: Span) -> Result<()> {
        let first = |one: &Association| matches!(one.value.kind, ExprKind::Integer(1));
        match arguments {
            [] => Ok(()),
            [one] if first(one) => Ok(()),
            _ => error(span, "the array has only one dimension"),
        }
    }

    fn prefix(&mut self, prefix: &Expr, scope: ScopeId) -> Result<Prefix> {
        let ty = match self.denote(prefix, scope, None)? {
            Denoted::Place(place) => place.ty,
            Denoted::Value(value) => value.ty,
            Denoted::Type(ty) if ty.array_kind().is_none() => return Ok(Prefix::Type(ty)),
            Denoted::Type(ty) => ty,
            _ => return error(prefix.span, "this has no attributes"),
        };
        match (&ty, ty.bounds()) {
            (Type::Array { base, .. }, Some(bounds)) => {
                Ok(Prefix::Range(bounds, base.index.clone()))
            }
            (Type::Array { .. }, None) => error(prefix.span, "this array has no bounds yet"),
            _ => error(prefix.span, "only arrays and types have such attributes"),
        }
    }

    pub(super) fn attribute(
        &mut self,
        prefix: &Expr,
        name: Symbol,
        arguments: &[Association],
        scope: ScopeId,
        span: Span,
    ) -> Result<Typed> {
        let text = self.names.name(name).to_owned();
        match text.as_str() {
            "left" | "right" | "high" | "low" | "length" | "ascending" => {
                self.check_dimension(arguments, span)?;
                let (bounds, ty) = match self.prefix(prefix, scope)? {
                    Prefix::Range(bounds, ty) => (bounds, ty),
                    Prefix::Type(ty) => match Self::type_bounds(&ty) {
                        Some(bounds) if text != "length" => (bounds, ty),
                        _ => return error(span, "this type does not have this attribute"),
                    },
                };
                self.bound(&text, bounds, &ty, span)
            }
            "pos" | "val" | "succ" | "pred" | "leftof" | "rightof" => {
                let Prefix::Type(ty) = self.prefix(prefix, scope)? else {
                    return error(span, "only types have this attribute");
                };
                let [argument] = arguments else {
                    return error(span, "this attribute takes one value");
                };
                self.value_attribute(&text, &ty, &argument.value, scope, span)
            }
            "event" | "stable" | "last_value" | "active" => error(
                span,
                "an edge may only be tested as `if` around everything that depends on the clock",
            ),
            _ => error(span, format!("the attribute `{text}` is not supported")),
        }
    }

    fn bound(&mut self, name: &str, bounds: Bounds, ty: &Type, span: Span) -> Result<Typed> {
        let number = match name {
            "left" => bounds.left,
            "right" => bounds.right,
            "high" => bounds.high(),
            "low" => bounds.low(),
            "ascending" => {
                let value = self.out.graph.number(1, u64::from(!bounds.descending));
                return Ok(self.boolean(value));
            }
            _ => {
                let integer = self.standard.integer.clone();
                return Ok(self.integer(bounds.count() as i64, &integer));
            }
        };
        self.nth_value(ty, number, span)
    }

    /// The value with a number in the order of a type.
    pub(super) fn nth_value(&mut self, ty: &Type, number: i64, span: Span) -> Result<Typed> {
        match ty {
            Type::Enumeration(info) => match usize::try_from(number) {
                Ok(position) if position < info.literals.len() => {
                    self.literal_value(&info.clone(), position, span)
                }
                _ => error(span, format!("`{}` has no value with number {number}", info.name)),
            },
            _ => Ok(self.integer(number, ty)),
        }
    }

    fn value_attribute(
        &mut self,
        name: &str,
        ty: &Type,
        argument: &Expr,
        scope: ScopeId,
        span: Span,
    ) -> Result<Typed> {
        if ty.is_logic() || !matches!(ty, Type::Enumeration(_) | Type::Integer { .. }) {
            return error(span, format!("`{}` does not have this attribute", ty.name()));
        }
        if name == "val" {
            let value = self.eval(argument, scope, None)?;
            if !value.ty.is_integer() {
                return error(argument.span, "expected an integer");
            }
            if let Some(number) = self.number_of(&value) {
                return self.nth_value(ty, number, span);
            }
            let width = self.width_of(ty, span)?;
            let value = self.out.graph.extend(value.value, width, value.ty.is_signed());
            return Ok(Typed { value, ty: ty.clone() });
        }
        let value = self.eval_as(argument, scope, ty)?;
        if name == "pos" {
            return Ok(self.as_integer(value));
        }
        let Some(number) = self.number_of(&value) else {
            return error(argument.span, "this must be constant");
        };
        let next = matches!(name, "succ" | "rightof");
        self.nth_value(ty, if next { number + 1 } else { number - 1 }, span)
    }
}
