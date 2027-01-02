//! Functions and procedures, which are expanded where they are called.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};

use super::declare::Region;
use super::flow::Frame;
use super::name::Denoted;
use super::place::Place;
use super::process::Layer;
use super::types::Type;
use super::{Callable, Elaborator, Entity, Result, RoutineId, ScopeId, Typed, error};
use crate::syntax::tree::{Association, Class, Expr, ExprKind, Mode, Routine, RoutineBody};

/// Calls inside each other.
const MAX_CALLS: usize = 100;

pub(super) struct RoutineInfo<'a> {
    pub(super) name: Symbol,
    pub(super) parameters: Vec<Parameter<'a>>,
    pub(super) result: Option<Type>,
    /// The body and the scope around it.
    pub(super) body: Option<(&'a RoutineBody, ScopeId)>,
    /// Where the routine was declared, for default values.
    scope: ScopeId,
}

pub(super) struct Parameter<'a> {
    name: Symbol,
    ty: Type,
    /// Whether the routine assigns what the caller gives.
    assigned: bool,
    default: Option<&'a Expr>,
}

/// What a call gives, some of it evaluated already.
pub(super) struct Arguments<'e> {
    pub(super) list: &'e [Association],
    known: Vec<Option<Typed>>,
    scope: ScopeId,
}

/// The number of the argument for each parameter.
type Order = Vec<Option<usize>>;

impl<'a> Elaborator<'a> {
    pub(super) fn declare_routine(
        &mut self,
        tree: &'a Routine,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let mut parameters = Vec::new();
        for one in &tree.parameters {
            let ty = self.subtype(&one.subtype, scope)?;
            let assigned = !matches!(one.mode, None | Some(Mode::In));
            if assigned && (tree.result.is_some() || one.class == Some(Class::Constant)) {
                return error(one.span, "this parameter cannot be assigned");
            }
            let default = one.default.as_deref();
            parameters.push(Parameter { name: one.name, ty, assigned, default });
        }
        let result = match &tree.result {
            Some(subtype) => Some(self.subtype(subtype, scope)?),
            None => None,
        };
        let body = tree.body.as_ref().map(|body| (body, scope));
        if let Some(id) = self.declared_before(tree.name, &parameters, result.as_ref(), scope) {
            if body.is_none() || self.routines[id].body.is_some() {
                let name = self.names.name(tree.name);
                return error(span, format!("`{name}` is declared twice with these parameters"));
            }
            self.routines[id].body = body;
            return Ok(());
        }
        let info = RoutineInfo { name: tree.name, parameters, result, body, scope };
        self.routines.push(info);
        let callable = Callable::Routine(self.routines.len() - 1);
        self.declare(scope, tree.name, Entity::Overloads(vec![callable]), span)
    }

    /// The declaration that a body belongs to. That of a package body is in the package around it.
    fn declared_before(
        &self,
        name: Symbol,
        parameters: &[Parameter<'_>],
        result: Option<&Type>,
        scope: ScopeId,
    ) -> Option<RoutineId> {
        let mut scopes = vec![scope];
        let parent = self.scopes[scope].parent;
        scopes.extend(parent.filter(|parent| self.packages.values().any(|p| *p == Some(*parent))));
        let named = scopes.iter().filter_map(|&at| self.scopes[at].names.get(&name));
        let ids = named.flat_map(|entity| match entity {
            Entity::Overloads(list) => &list[..],
            _ => &[],
        });
        ids.filter_map(|one| match one {
            Callable::Routine(id) => Some(*id),
            _ => None,
        })
        .find(|&id| {
            let info = &self.routines[id];
            let results = match (&info.result, result) {
                (Some(a), Some(b)) => a.has_same_base(b),
                (None, None) => true,
                _ => false,
            };
            results
                && info.parameters.len() == parameters.len()
                && info.parameters.iter().zip(parameters).all(|(a, b)| a.ty.has_same_base(&b.ty))
        })
    }

    /// Evaluates an argument, once for all uses.
    pub(super) fn argument(
        &mut self,
        arguments: &mut Arguments<'_>,
        at: usize,
        expected: Option<&Type>,
    ) -> Result<Typed> {
        if let Some(value) = &arguments.known[at] {
            return Ok(value.clone());
        }
        let value = self.eval(&arguments.list[at].value, arguments.scope, expected)?;
        arguments.known[at] = Some(value.clone());
        Ok(value)
    }

    /// Calls the function or procedure that fits the arguments. Returns what a function gives.
    pub(super) fn call(
        &mut self,
        list: &[Callable],
        arguments: &[Association],
        scope: ScopeId,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Option<Typed>> {
        let known = vec![None; arguments.len()];
        let mut arguments = Arguments { list: arguments, known, scope };
        let routine = self.choose(list, &mut arguments, expected, span)?;
        if let Some((id, order)) = routine {
            return self.run_routine(id, &order, &mut arguments, span);
        }
        let builtin = list.iter().find_map(|one| match one {
            Callable::Builtin(builtin) => Some(*builtin),
            _ => None,
        });
        match builtin {
            Some(builtin) => self.call_builtin(builtin, &mut arguments, expected, span).map(Some),
            None => error(span, "no function or procedure with this name takes these arguments"),
        }
    }

    /// Resolves overloading by the number, names and types of arguments, and then by the result.
    fn choose(
        &mut self,
        list: &[Callable],
        arguments: &mut Arguments<'_>,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<Option<(RoutineId, Order)>> {
        let mut found: Vec<(RoutineId, Order)> = list
            .iter()
            .filter_map(|one| match one {
                Callable::Routine(id) => Some((*id, self.order(*id, arguments.list)?)),
                _ => None,
            })
            .collect();
        let builtin = list.iter().any(|one| matches!(one, Callable::Builtin(_)));
        if found.len() + usize::from(builtin) <= 1 {
            return Ok(found.pop());
        }
        for at in 0..arguments.list.len() {
            let expr = &arguments.list[at].value;
            if matches!(expr.kind, ExprKind::Open) || self.needs_type(expr, arguments.scope) {
                continue;
            }
            let ty = self.argument(arguments, at, None)?.ty;
            found.retain(|(id, order)| {
                let parameters = self.routines[*id].parameters.iter().zip(order);
                parameters
                    .filter(|(_, given)| **given == Some(at))
                    .all(|(parameter, _)| parameter.ty.has_same_base(&ty))
            });
        }
        if let (Some(expected), true) = (expected, found.len() > 1) {
            found.retain(|(id, _)| {
                self.routines[*id].result.as_ref().is_some_and(|ty| ty.has_same_base(expected))
            });
        }
        if found.len() > 1 {
            return error(span, "several functions or procedures fit this call");
        }
        Ok(found.pop())
    }

    /// Which argument belongs to which parameter. `None` if they do not fit.
    fn order(&self, id: RoutineId, arguments: &[Association]) -> Option<Order> {
        let parameters = &self.routines[id].parameters;
        let mut order: Order = vec![None; parameters.len()];
        for (at, one) in arguments.iter().enumerate() {
            let place = match &one.choices[..] {
                [] => at,
                [Expr { kind: ExprKind::Name(name), .. }] => {
                    parameters.iter().position(|parameter| parameter.name == *name)?
                }
                _ => return None,
            };
            if order.get_mut(place)?.replace(at).is_some() {
                return None;
            }
        }
        let complete =
            order.iter().zip(parameters).all(|(at, p)| at.is_some() || p.default.is_some());
        complete.then_some(order)
    }

    fn run_routine(
        &mut self,
        id: RoutineId,
        order: &[Option<usize>],
        arguments: &mut Arguments<'_>,
        span: Span,
    ) -> Result<Option<Typed>> {
        let Some((body, outer)) = self.routines[id].body else {
            let name = self.names.name(self.routines[id].name);
            return error(span, format!("`{name}` has no body here"));
        };
        if self.frames.len() >= MAX_CALLS {
            return error(span, "calls are nested too deeply");
        }
        self.count_step(span)?;
        // Outside of processes there is no place yet for variables.
        let outside = self.layers.is_empty();
        if outside {
            self.layers.push(Layer::default());
        }
        let sizes = (self.scopes.len(), self.routines.len(), self.packages.len());
        let first = self.variables.len();
        let scope = self.add_scope(Some(outer), String::new());
        self.bind(id, order, arguments, scope)?;
        let done = self.flag(span);
        let ty = self.routines[id].result.clone();
        let function = ty.is_some();
        self.frames.push(Frame { done, ty, result: None, jumps: self.jumps.len() });
        let result = self
            .declarations(&body.declarations, scope, Region::Routine)
            .and_then(|()| self.statements(&body.statements, scope));
        let frame = self.frames.pop();
        result?;
        let value = match frame.and_then(|frame| frame.result) {
            Some((variable, ty)) => Some(Typed { value: self.read_variable(variable), ty }),
            None if function => return error(span, "the function does not return a value"),
            None => None,
        };
        // Nothing may find the values of the variables inside any more.
        if let Some(layer) = self.layers.last_mut() {
            (first..self.variables.len()).for_each(|id| layer.forget(id));
        }
        if sizes.2 == self.packages.len() {
            self.scopes.truncate(sizes.0);
            self.routines.truncate(sizes.1);
        }
        if outside {
            self.layers.clear();
        }
        Ok(value)
    }

    /// Gives the parameters their values.
    fn bind(
        &mut self,
        id: RoutineId,
        order: &[Option<usize>],
        arguments: &mut Arguments<'_>,
        scope: ScopeId,
    ) -> Result<()> {
        for (at, &given) in order.iter().enumerate() {
            let parameter = &self.routines[id].parameters[at];
            let (name, ty, assigned) = (parameter.name, parameter.ty.clone(), parameter.assigned);
            let default = parameter.default;
            let declared = self.routines[id].scope;
            let given =
                given.filter(|&at| !matches!(arguments.list[at].value.kind, ExprKind::Open));
            let (entity, span) = match (given, default) {
                (Some(at), _) if assigned => {
                    let expr = &arguments.list[at].value;
                    let place = self.target(expr, arguments.scope)?;
                    let place = self.fit_place(place, &ty, expr.span)?;
                    (Entity::Place(Rc::new(place)), expr.span)
                }
                (Some(at), _) => {
                    let value = self.argument(arguments, at, Some(&ty))?;
                    let span = arguments.list[at].value.span;
                    (Entity::Value(self.fit(value, &ty, span)?), span)
                }
                (None, Some(default)) => {
                    (Entity::Value(self.eval_as(default, declared, &ty)?), default.span)
                }
                (None, None) => return error(Span::default(), "a parameter has no value"),
            };
            self.declare(scope, name, entity, span)?;
        }
        Ok(())
    }

    /// The signal or variable that an assignment changes.
    pub(super) fn target(&mut self, expr: &Expr, scope: ScopeId) -> Result<Place> {
        match self.denote(expr, scope, None)? {
            Denoted::Place(place) => Ok(place),
            _ => error(expr.span, "this cannot be assigned"),
        }
    }

    /// Looks at a part of a signal or variable with the bounds of another subtype.
    pub(super) fn fit_place(&self, place: Place, ty: &Type, span: Span) -> Result<Place> {
        if !place.ty.has_same_base(ty) {
            let message = format!("expected type `{}`, not `{}`", ty.name(), place.ty.name());
            return error(span, message);
        }
        let Some(bounds) = ty.bounds() else { return Ok(place) };
        let turned = place.ty.is_memory()
            && place.ty.bounds().is_some_and(|found| found.descending != bounds.descending);
        if place.ty.width() != ty.width() || turned {
            return error(span, "this has other bounds than are needed here");
        }
        Ok(place.with_type(ty.clone()))
    }
}
