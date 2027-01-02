//! What names stand for, with everything that is selected from them.

use std::rc::Rc;

use ferrite_base::Span;

use super::place::Place;
use super::types::{Enumeration, LOGIC_WEAK, LOGIC_Z, Type};
use super::{Callable, Elaborator, Entity, Result, ScopeId, Typed, error};
use crate::syntax::tree::{Association, Expr, ExprKind, UnitKind};

/// What an expression that begins with a name stands for.
#[derive(Debug)]
pub(super) enum Denoted {
    Place(Place),
    Value(Typed),
    Type(Type),
    Overloads(Vec<Callable>),
    Package(ScopeId),
}

impl<'a> Elaborator<'a> {
    pub(super) fn denote(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        expected: Option<&Type>,
    ) -> Result<Denoted> {
        match &expr.kind {
            ExprKind::Name(name) => {
                let entity = self.find(*name, scope, expr.span)?;
                self.denote_entity(entity, expr.span)
            }
            ExprKind::Member(base, name) => {
                if let Some(package) = self.named_package(base, *name, scope)? {
                    return Ok(Denoted::Package(package));
                }
                let base = match self.package_alone(base, scope)? {
                    Some(package) => Denoted::Package(package),
                    None => self.denote(base, scope, None)?,
                };
                self.member(base, *name, expr.span)
            }
            ExprKind::Apply(base, arguments) => {
                if let ExprKind::Attribute(prefix, name) = &base.kind {
                    let value = self.attribute(prefix, *name, arguments, scope, expr.span)?;
                    return Ok(Denoted::Value(value));
                }
                let base = self.denote(base, scope, None)?;
                self.apply(base, arguments, scope, expected, expr.span)
            }
            ExprKind::Attribute(prefix, name) => {
                let value = self.attribute(prefix, *name, &[], scope, expr.span)?;
                Ok(Denoted::Value(value))
            }
            _ => Ok(Denoted::Value(self.eval(expr, scope, expected)?)),
        }
    }

    fn denote_entity(&self, entity: Entity<'a>, span: Span) -> Result<Denoted> {
        Ok(match entity {
            Entity::Object(id) => Denoted::Place(Place::whole(id, self.variables[id].ty.clone())),
            Entity::Value(value) => Denoted::Value(value),
            Entity::Place(place) => Denoted::Place(Place::clone(&place)),
            Entity::Type(ty) => Denoted::Type(ty),
            Entity::Overloads(list) => Denoted::Overloads(list),
            Entity::Component(_) | Entity::Label => return error(span, "this is not a value"),
        })
    }

    /// `library.package`
    fn named_package(
        &mut self,
        base: &Expr,
        name: ferrite_base::Symbol,
        scope: ScopeId,
    ) -> Result<Option<ScopeId>> {
        let ExprKind::Name(library) = base.kind else { return Ok(None) };
        let known = library == self.standard.work
            || self.standard.packages.keys().any(|(found, _)| *found == library);
        if !known || self.lookup(library, scope, base.span)?.is_some() {
            return Ok(None);
        }
        self.package(library, name, base.span).map(Some)
    }

    /// The name of a package without its library.
    fn package_alone(&mut self, base: &Expr, scope: ScopeId) -> Result<Option<ScopeId>> {
        let ExprKind::Name(name) = base.kind else { return Ok(None) };
        let known = self
            .units
            .iter()
            .any(|unit| unit.name == name && matches!(unit.kind, UnitKind::Package(_)));
        if !known || self.lookup(name, scope, base.span)?.is_some() {
            return Ok(None);
        }
        self.package(self.standard.work, name, base.span).map(Some)
    }

    fn member(&mut self, base: Denoted, name: ferrite_base::Symbol, span: Span) -> Result<Denoted> {
        match base {
            Denoted::Package(package) => match self.scopes[package].names.get(&name).cloned() {
                Some(entity) => self.denote_entity(entity, span),
                None => {
                    let name = self.names.name(name);
                    error(span, format!("the package has no `{name}`"))
                }
            },
            Denoted::Place(place) => {
                let (step, ty) = self.field(&place.ty, name, span)?;
                Ok(Denoted::Place(place.select(step, ty)))
            }
            Denoted::Value(value) => {
                let (step, ty) = self.field(&value.ty, name, span)?;
                let value = self.take(value.value, step);
                Ok(Denoted::Value(Typed { value, ty }))
            }
            _ => error(span, "this has nothing with a name inside"),
        }
    }

    fn apply(
        &mut self,
        base: Denoted,
        arguments: &[Association],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Denoted> {
        match base {
            Denoted::Place(place) => {
                let (step, ty) = self.selection(&place.ty, arguments, scope, span)?;
                Ok(Denoted::Place(place.select(step, ty)))
            }
            Denoted::Value(value) => {
                let (step, ty) = self.selection(&value.ty, arguments, scope, span)?;
                let value = self.take(value.value, step);
                Ok(Denoted::Value(Typed { value, ty }))
            }
            Denoted::Type(ty) => {
                let [Association { choices, value }] = arguments else {
                    return error(span, "a conversion takes one value");
                };
                if !choices.is_empty() {
                    return error(span, "a conversion takes one value");
                }
                let value = self.eval(value, scope, None)?;
                self.convert(value, &ty, span).map(Denoted::Value)
            }
            Denoted::Overloads(list) => {
                match self.call(&list, arguments, scope, expected, span)? {
                    Some(value) => Ok(Denoted::Value(value)),
                    None => error(span, "a procedure has no value"),
                }
            }
            Denoted::Package(_) => error(span, "a package is not a value"),
        }
    }

    /// The value of something that a name stands for.
    pub(super) fn value_of(
        &mut self,
        found: Denoted,
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        match found {
            Denoted::Place(place) => Ok(self.read_place(&place)),
            Denoted::Value(value) => Ok(value),
            Denoted::Type(_) | Denoted::Package(_) => error(span, "this is not a value"),
            Denoted::Overloads(list) => self.literal(&list, scope, expected, span),
        }
    }

    /// Chooses among literals with the same name, or calls a function without arguments.
    fn literal(
        &mut self,
        list: &[Callable],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Typed> {
        let mut found = Vec::new();
        for callable in list {
            if let Callable::Literal(info, position) = callable {
                let ty = Type::Enumeration(info.clone());
                if expected.is_none_or(|wanted| ty.has_same_base(wanted)) {
                    found.push((info, *position));
                }
            }
        }
        match found[..] {
            [(info, position)] => self.literal_value(info, position, span),
            [] if list.iter().any(|one| !matches!(one, Callable::Literal(..))) => {
                match self.call(list, &[], scope, expected, span)? {
                    Some(value) => Ok(value),
                    None => error(span, "a procedure has no value"),
                }
            }
            [] => {
                let name = expected.map_or("", Type::name);
                error(span, format!("this is not a value of type `{name}`"))
            }
            _ => error(span, "the type of this value is not clear here"),
        }
    }

    pub(super) fn literal_value(
        &mut self,
        info: &Rc<Enumeration>,
        position: usize,
        span: Span,
    ) -> Result<Typed> {
        let ty = Type::Enumeration(info.clone());
        if ty.is_logic() && (position == LOGIC_Z || LOGIC_WEAK.contains(&position)) {
            return error(span, "`Z` and weak values are not supported");
        }
        let value = self.out.graph.constant(Type::literal_bits(info, position));
        Ok(Typed { value, ty })
    }
}
