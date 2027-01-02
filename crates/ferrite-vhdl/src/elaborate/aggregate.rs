//! Aggregates, such as `(others => '0')`.

use ferrite_base::Span;
use ferrite_ir::Value;

use super::expression::first_bounds;
use super::types::{Bounds, Type};
use super::{Elaborator, MAX_BITS, Result, ScopeId, Typed, error};
use crate::syntax::tree::{Association, Expr, ExprKind};

impl Elaborator<'_> {
    pub(super) fn aggregate(
        &mut self,
        list: &[Association],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        match expected.cloned() {
            Some(ty @ Type::Array { .. }) => self.array_aggregate(list, scope, &ty, span),
            Some(ty @ Type::Record(_)) => self.record_aggregate(list, scope, &ty, span),
            _ => error(span, "the type of this aggregate is not clear here"),
        }
    }

    fn array_aggregate(
        &mut self,
        list: &[Association],
        scope: ScopeId,
        ty: &Type,
        span: Span,
    ) -> Result<Typed> {
        let Some(element) = ty.element().cloned() else { return error(span, "expected an array") };
        let bounds = match ty.bounds() {
            Some(bounds) => bounds,
            None => self.aggregate_bounds(list, scope, ty, span)?,
        };
        let width = self.width_of(&element, span)?;
        let count = bounds.count();
        if count.saturating_mul(width.into()) > MAX_BITS {
            return error(span, "this has too many bits");
        }
        let mut slots: Vec<Option<Value>> = vec![None; count as usize];
        let mut position = 0;
        for Association { choices, value: expr } in list {
            if matches!(choices[..], [Expr { kind: ExprKind::Others, .. }]) {
                self.fill_others(&mut slots, expr, scope, &element)?;
                continue;
            }
            let value = self.eval_as(expr, scope, &element)?.value;
            if choices.is_empty() {
                let Some(slot) = slots.get_mut(position) else {
                    return error(expr.span, format!("this has more than {count} elements"));
                };
                *slot = Some(value);
                position += 1;
            }
            for choice in choices {
                for index in self.choice_bounds(choice, scope, ty)?.indices() {
                    self.place_element(&mut slots, bounds, index, value, choice.span)?;
                }
            }
        }
        let Some(mut parts) = slots.into_iter().collect::<Option<Vec<Value>>>() else {
            return error(span, format!("this does not give all of the {count} elements a value"));
        };
        // From the left element to the right one so far.
        if ty.is_vector() || bounds.descending {
            parts.reverse();
        }
        let value = self.join_bits(&parts);
        Ok(Typed { value, ty: ty.with_bounds(Some(bounds)) })
    }

    fn fill_others(
        &mut self,
        slots: &mut [Option<Value>],
        expr: &Expr,
        scope: ScopeId,
        element: &Type,
    ) -> Result<()> {
        if slots.iter().all(Option::is_some) {
            return Ok(());
        }
        let value = self.eval_as(expr, scope, element)?.value;
        slots.iter_mut().filter(|slot| slot.is_none()).for_each(|slot| *slot = Some(value));
        Ok(())
    }

    fn place_element(
        &self,
        slots: &mut [Option<Value>],
        bounds: Bounds,
        index: i64,
        value: Value,
        span: Span,
    ) -> Result<()> {
        if !bounds.contains(index) {
            return error(span, format!("the index {index} is outside of the array"));
        }
        let at = index.abs_diff(bounds.left) as usize;
        if slots[at].replace(value).is_some() {
            return error(span, format!("the element {index} has two values"));
        }
        Ok(())
    }

    /// The indices that one choice names.
    fn choice_bounds(&mut self, choice: &Expr, scope: ScopeId, ty: &Type) -> Result<Bounds> {
        if matches!(choice.kind, ExprKind::Others) {
            return error(choice.span, "`others` must stand alone");
        }
        if self.is_range(choice, scope) {
            return Ok(self.range(choice, scope)?.0);
        }
        let index = match ty {
            Type::Array { base, .. } => Some(base.index.clone()),
            _ => None,
        };
        let (number, _) = self.constant_number(choice, scope, index.as_ref())?;
        Ok(Bounds { left: number, right: number, descending: false })
    }

    /// The bounds of an aggregate where nothing around it gives them.
    fn aggregate_bounds(
        &mut self,
        list: &[Association],
        scope: ScopeId,
        ty: &Type,
        span: Span,
    ) -> Result<Bounds> {
        if list.iter().all(|one| one.choices.is_empty()) {
            return Ok(first_bounds(ty, list.len() as u32));
        }
        let mut whole: Option<Bounds> = None;
        for choice in list.iter().flat_map(|one| &one.choices) {
            if matches!(choice.kind, ExprKind::Others) {
                return error(span, "`others` needs an array with known bounds");
            }
            let found = self.choice_bounds(choice, scope, ty)?;
            let (low, high) = (found.low(), found.high());
            let descending = found.descending;
            whole = Some(match whole {
                None => found,
                Some(before) => {
                    let (low, high) = (low.min(before.low()), high.max(before.high()));
                    let descending = before.descending || descending;
                    let (left, right) = if descending { (high, low) } else { (low, high) };
                    Bounds { left, right, descending }
                }
            });
        }
        match whole {
            Some(bounds) => Ok(bounds),
            None => error(span, "the bounds of this aggregate are not clear"),
        }
    }

    fn record_aggregate(
        &mut self,
        list: &[Association],
        scope: ScopeId,
        ty: &Type,
        span: Span,
    ) -> Result<Typed> {
        let Type::Record(record) = ty else { return error(span, "expected a record") };
        let mut slots: Vec<Option<Value>> = vec![None; record.fields.len()];
        for (position, Association { choices, value: expr }) in list.iter().enumerate() {
            let places: Vec<usize> = match &choices[..] {
                [] => vec![position],
                [Expr { kind: ExprKind::Others, .. }] => {
                    (0..slots.len()).filter(|&at| slots[at].is_none()).collect()
                }
                choices => choices
                    .iter()
                    .map(|choice| {
                        let name = match choice.kind {
                            ExprKind::Name(name) => Some(name),
                            _ => None,
                        };
                        let place = record.fields.iter().position(|f| Some(f.name) == name);
                        match place {
                            Some(place) => Ok(place),
                            None => error(choice.span, "the record has no such field"),
                        }
                    })
                    .collect::<Result<_>>()?,
            };
            for place in places {
                let Some(field) = record.fields.get(place) else {
                    return error(expr.span, "the record has fewer fields");
                };
                let value = self.eval_as(expr, scope, &field.ty)?.value;
                if slots[place].replace(value).is_some() {
                    return error(expr.span, "this field has two values");
                }
            }
        }
        let Some(parts) = slots.into_iter().collect::<Option<Vec<Value>>>() else {
            return error(span, "this does not give all fields a value");
        };
        Ok(Typed { value: self.join_bits(&parts), ty: ty.clone() })
    }
}
