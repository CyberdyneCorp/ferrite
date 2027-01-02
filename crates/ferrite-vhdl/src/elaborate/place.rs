//! Reading and writing parts of signals and variables.

use ferrite_base::Span;
use ferrite_ir::Value;

use super::mask::Mask;
use super::moving::Sliced;
use super::types::{Bounds, Type};
use super::{Elaborator, Result, ScopeId, Typed, VariableId, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{Association, Binary, Expr, ExprKind};

/// One selection from a word.
#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Part {
        lo: u32,
        width: u32,
    },
    /// Bits from an element on whose number is only known when the design runs. The index is signed.
    Element {
        index: Value,
        stride: u32,
        width: u32,
    },
}

/// A part of a signal or variable.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) root: VariableId,
    steps: Vec<Step>,
    pub(super) ty: Type,
}

impl Place {
    pub(super) fn whole(root: VariableId, ty: Type) -> Self {
        Self { root, steps: Vec::new(), ty }
    }

    pub(super) fn select(mut self, step: Step, ty: Type) -> Self {
        match (self.steps.last_mut(), step) {
            (Some(Step::Part { lo, width }), Step::Part { lo: inner, width: new }) => {
                (*lo, *width) = (*lo + inner, new);
            }
            _ => self.steps.push(step),
        }
        self.ty = ty;
        self
    }

    /// The same bits seen as another type.
    pub(super) fn with_type(self, ty: Type) -> Self {
        Self { ty, ..self }
    }

    /// The bits that an assignment changes, and whether it is certain that it changes them.
    fn bits(&self, total: u32) -> (Mask, bool) {
        match self.steps[..] {
            [] => (Mask::range(0, total, total), true),
            [Step::Part { lo, width }] => (Mask::range(lo, lo + width, total), true),
            [Step::Part { lo, width }, ..] => (Mask::range(lo, lo + width, total), false),
            [Step::Element { .. }, ..] => (Mask::range(0, total, total), false),
        }
    }
}

impl Elaborator<'_> {
    /// The value of a part of a word.
    pub(super) fn take(&mut self, from: Value, step: Step) -> Value {
        match step {
            Step::Part { lo, width } => self.out.graph.slice(from, lo, width),
            Step::Element { index, stride, width } => {
                self.out.graph.select(from, index, stride, width)
            }
        }
    }

    pub(super) fn read_place(&mut self, place: &Place) -> Typed {
        let mut value = self.read_variable(place.root);
        for &step in &place.steps {
            value = self.take(value, step);
        }
        Typed { value, ty: place.ty.clone() }
    }

    /// The word after a part of it has changed, and which bits may and must have changed.
    pub(super) fn write_place(
        &mut self,
        place: &Place,
        old: Value,
        data: Value,
    ) -> (Value, Mask, Mask) {
        let total = self.out.graph.width(old);
        let (may, certain) = place.bits(total);
        let must = if certain { may.clone() } else { Mask::None };
        (self.write(old, &place.steps, data), may, must)
    }

    fn write(&mut self, old: Value, steps: &[Step], data: Value) -> Value {
        match *steps {
            [] => data,
            [Step::Part { lo, width }, ref rest @ ..] => {
                let part = self.out.graph.slice(old, lo, width);
                let part = self.write(part, rest, data);
                self.out.graph.insert_at(old, lo.into(), part)
            }
            [Step::Element { index, stride, .. }, Step::Part { lo, .. }] => {
                self.out.graph.insert(old, index, stride, lo, data)
            }
            [Step::Element { index, stride, width }, ref rest @ ..] => {
                let data = if rest.is_empty() {
                    data
                } else {
                    let element = self.out.graph.select(old, index, stride, width);
                    self.write(element, rest, data)
                };
                self.out.graph.insert(old, index, stride, 0, data)
            }
        }
    }

    /// Finds the field of a record.
    pub(super) fn field(
        &self,
        ty: &Type,
        name: ferrite_base::Symbol,
        span: Span,
    ) -> Result<(Step, Type)> {
        let Type::Record(record) = ty else {
            return error(span, format!("a value of type `{}` has no fields", ty.name()));
        };
        let Some(field) = record.fields.iter().find(|field| field.name == name) else {
            let name = self.names.name(name);
            return error(span, format!("`{}` has no field `{name}`", record.name));
        };
        let width = self.width_of(&field.ty, span)?;
        Ok((Step::Part { lo: field.lo, width }, field.ty.clone()))
    }

    /// An element or a part of an array.
    pub(super) fn selection(
        &mut self,
        ty: &Type,
        arguments: &[Association],
        scope: ScopeId,
        span: Span,
    ) -> Result<(Step, Type)> {
        let (Some(bounds), Some(element)) = (ty.bounds(), ty.element().cloned()) else {
            return error(span, format!("a value of type `{}` has no elements", ty.name()));
        };
        let [Association { choices, value: index }] = arguments else {
            return error(span, "this needs one index");
        };
        if !choices.is_empty() {
            return error(span, "an index has no name");
        }
        let stride = self.width_of(&element, span)?;
        if self.is_range(index, scope) {
            return self.slice(ty, bounds, stride, index, scope);
        }
        let step = self.element(ty, bounds, stride, index, scope)?;
        Ok((step, element))
    }

    /// Whether an expression is a range, and not one value.
    pub(super) fn is_range(&self, expr: &Expr, scope: ScopeId) -> bool {
        match &expr.kind {
            ExprKind::Range { .. } => true,
            ExprKind::Attribute(_, name) => {
                *name == kw::RANGE || self.names.name(*name) == "reverse_range"
            }
            ExprKind::Name(name) => {
                matches!(self.lookup(*name, scope, expr.span), Ok(Some(super::Entity::Type(_))))
            }
            _ => false,
        }
    }

    fn slice(
        &mut self,
        ty: &Type,
        bounds: Bounds,
        stride: u32,
        range: &Expr,
        scope: ScopeId,
    ) -> Result<(Step, Type)> {
        if let Some(moving) = self.moving_slice(Sliced { ty, bounds, stride }, range, scope)? {
            return Ok(moving);
        }
        let (part, _) = self.range(range, scope)?;
        let ty = ty.with_bounds(Some(part));
        let count = part.count();
        if count == 0 {
            return Ok((Step::Part { lo: 0, width: 0 }, ty));
        }
        if part.descending != bounds.descending && count > 1 {
            return error(range.span, "this range has the wrong direction for the array");
        }
        for index in [part.left, part.right] {
            Self::check_index(bounds, index, range.span)?;
        }
        // The same array in the other direction has its bits in the other order.
        let first = if ty.is_memory() || bounds.descending {
            part.low() - bounds.low()
        } else {
            bounds.high() - part.high()
        };
        Ok((Step::Part { lo: first as u32 * stride, width: count as u32 * stride }, ty))
    }

    fn check_index(bounds: Bounds, index: i64, span: Span) -> Result<()> {
        if bounds.contains(index) {
            return Ok(());
        }
        let (left, right) = (bounds.left, bounds.right);
        let word = if bounds.descending { "downto" } else { "to" };
        error(span, format!("the index {index} is outside of {left} {word} {right}"))
    }

    fn element(
        &mut self,
        ty: &Type,
        bounds: Bounds,
        stride: u32,
        index: &Expr,
        scope: ScopeId,
    ) -> Result<Step> {
        let Type::Array { base, .. } = ty else { return error(index.span, "this is no array") };
        let wanted = base.index.clone();
        let value = self.eval(index, scope, Some(&wanted))?;
        if !value.ty.has_same_base(&wanted) {
            let message =
                format!("the index must have type `{}`, not `{}`", wanted.name(), value.ty.name());
            return error(index.span, message);
        }
        let value = self.as_integer(value);
        let falling = !bounds.descending && ty.is_vector();
        if let Some(number) = self.number_of(&value) {
            Self::check_index(bounds, number, index.span)?;
            let at = if falling { bounds.high() - number } else { number - bounds.low() };
            return Ok(Step::Part { lo: at as u32 * stride, width: stride });
        }
        let index = self.element_number(Sliced { ty, bounds, stride }, value, index.span)?;
        Ok(Step::Element { index, stride, width: stride })
    }

    /// The number of an element, counted from that in the lowest bits. It gets a sign.
    pub(super) fn element_number(
        &mut self,
        array: Sliced<'_>,
        index: Typed,
        span: Span,
    ) -> Result<Value> {
        let index = self.as_integer(index);
        let bounds = array.bounds;
        let falling = !bounds.descending && array.ty.is_vector();
        let limit = if falling { bounds.high() } else { bounds.low() };
        let limit = self.integer(limit, &index.ty);
        let index = if falling {
            self.integer_binary(Binary::Sub, &limit, &index, span)?
        } else if bounds.low() != 0 {
            self.integer_binary(Binary::Sub, &index, &limit, span)?
        } else {
            index
        };
        let width = self.out.graph.width(index.value) + 1;
        Ok(self.out.graph.extend(index.value, width, index.ty.is_signed()))
    }

    /// The number of a value of an enumeration. Integers stay as they are.
    pub(super) fn as_integer(&self, value: Typed) -> Typed {
        let Type::Enumeration(info) = &value.ty else { return value };
        let ty = Type::universal(0, info.literals.len() as i64 - 1);
        Typed { value: value.value, ty }
    }
}
