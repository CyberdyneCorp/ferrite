//! Gives values the type that their surroundings need.

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};

use super::types::{Bounds, Type};
use super::{Elaborator, MAX_BITS, Result, Typed, error};

impl Elaborator<'_> {
    /// Checks that a value fits a type, and gives it the width and order of that type.
    pub(super) fn fit(&mut self, value: Typed, target: &Type, span: Span) -> Result<Typed> {
        if !value.ty.has_same_base(target) {
            let message =
                format!("expected a value of type `{}`, not `{}`", target.name(), value.ty.name());
            return error(span, message);
        }
        match target {
            Type::Integer { low, high, .. } => {
                if let Some(number) = self.number_of(&value)
                    && !(*low..=*high).contains(&number)
                {
                    return error(span, format!("{number} is not in the range {low} to {high}"));
                }
                let width = self.width_of(target, span)?;
                let signed = value.ty.is_signed();
                let value = self.out.graph.extend(value.value, width, signed);
                Ok(Typed { value, ty: target.clone() })
            }
            Type::Array { bounds: Some(bounds), .. } => {
                let found = value.ty.bounds().unwrap_or(*bounds);
                if found.count() != bounds.count() {
                    let (wanted, found) = (bounds.count(), found.count());
                    let message = format!("expected {wanted} elements, but this has {found}");
                    return error(span, message);
                }
                let (wanted, width) = (target.width(), value.ty.width());
                if wanted != width {
                    return error(span, "the elements have another width");
                }
                let same = !target.is_memory() || found.descending == bounds.descending;
                let bits = if same { value.value } else { self.reverse(&value) };
                Ok(Typed { value: bits, ty: target.clone() })
            }
            Type::Array { bounds: None, .. } => Ok(value),
            _ => Ok(Typed { value: value.value, ty: target.clone() }),
        }
    }

    /// The elements of an array of words in the other order.
    fn reverse(&mut self, value: &Typed) -> Value {
        let count = value.ty.bounds().map_or(0, Bounds::count) as u32;
        let width = self.out.graph.width(value.value) / count.max(1);
        let parts: Vec<Value> = (0..count)
            .rev()
            .map(|at| self.out.graph.slice(value.value, at * width, width))
            .collect();
        self.join_bits(&parts)
    }

    /// An array of words with rising indices.
    pub(super) fn ascending(&mut self, value: Typed) -> Typed {
        let Some(bounds) = value.ty.bounds() else { return value };
        let descending = bounds.descending && value.ty.is_memory();
        let bits = if descending { self.reverse(&value) } else { value.value };
        let ty = value.ty.with_bounds(Some(Bounds::up_to(bounds.count() as u32)));
        Typed { value: bits, ty }
    }

    /// `mark(value)`, which changes between integers and between arrays with the same elements.
    pub(super) fn convert(&mut self, value: Typed, target: &Type, span: Span) -> Result<Typed> {
        let Typed { value: bits, ty } = value;
        let ty = match (&ty, target) {
            (Type::Integer { low, high, .. }, Type::Integer { base, .. }) => {
                Type::Integer { base: base.clone(), low: *low, high: *high }
            }
            (
                Type::Array { bounds, element: found, .. },
                Type::Array { base, element: wanted, .. },
            ) if found.has_same_base(wanted) => {
                Type::Array { base: base.clone(), bounds: *bounds, element: found.clone() }
            }
            _ => ty,
        };
        self.fit(Typed { value: bits, ty }, target, span)
    }

    /// Number of bits of a type, which must have bounds and a moderate size.
    pub(super) fn width_of(&self, ty: &Type, span: Span) -> Result<u32> {
        match ty.width() {
            None => error(span, format!("`{}` needs bounds here", ty.name())),
            Some(width) if width > MAX_BITS => error(span, "this has too many bits"),
            Some(width) => Ok(width as u32),
        }
    }

    /// Joins words, the least significant first. Fast for many constants.
    pub(super) fn join_bits(&mut self, parts: &[Value]) -> Value {
        let mut joined = Vec::new();
        let mut at = 0;
        while at < parts.len() {
            let constants: Vec<&Bits> =
                parts[at..].iter().map_while(|&part| self.out.graph.constant_of(part)).collect();
            if constants.len() < 2 {
                joined.push(parts[at]);
                at += 1;
                continue;
            }
            at += constants.len();
            let bits = Bits::concat(constants.iter().copied());
            joined.push(self.out.graph.constant(bits));
        }
        self.out.graph.concat(&joined)
    }
}
