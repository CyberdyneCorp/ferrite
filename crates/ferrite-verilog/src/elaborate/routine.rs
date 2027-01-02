//! Functions and tasks, which are expanded where they are called.

use std::rc::Rc;

use ferrite_base::Span;
use ferrite_ir::Value;

use super::flow::Exit;
use super::mask::Mask;
use super::process::{Layer, State};
use super::types::Type;
use super::{
    Elaborator, Entity, Result, RoutineId, RoutineInfo, RoutinePort, ScopeId, Variable, VariableId,
    error,
};
use crate::syntax::tree::{Connection, Expr, ExprKind, ItemKind, PortDirection, Routine};

/// Calls of a routine inside itself.
const MAX_CALLS: u32 = 100;

/// An argument with the scope of its names, or none for an output that is not used.
type Argument<'e> = Option<(&'e Expr, ScopeId)>;

impl<'a> Elaborator<'a> {
    pub(super) fn declare_routine(
        &mut self,
        tree: &'a Routine,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let path = format!("{}{}.", self.scopes[scope].path, self.names.name(tree.name));
        let inner = self.add_scope(Some(scope), path);
        self.scopes[inner].temporary = true;
        self.routines.push(RoutineInfo {
            tree,
            scope: inner,
            ports: Vec::new(),
            locals: Vec::new(),
            result: None,
            ready: false,
            active: 0,
        });
        self.declare(scope, tree.name, Entity::Routine(self.routines.len() - 1), span)
    }

    fn find_routine(&mut self, name: &Expr, scope: ScopeId) -> Result<RoutineId> {
        let routine = |entity: &Entity| match entity {
            Entity::Routine(id) => Some(*id),
            _ => None,
        };
        let (found, symbol) = match name.kind {
            ExprKind::Scoped(package, inner) => {
                (routine(&self.find_scoped(package, inner, name.span)?), inner)
            }
            ExprKind::Name(symbol) => {
                // Inside a function its name means the result, so variables do not count here.
                let (mut at, mut found) = (Some(scope), None);
                while let (Some(scope), None) = (at, found) {
                    let here = &self.scopes[scope];
                    let places = std::iter::once(&scope).chain(&here.imports);
                    found = places
                        .filter_map(|&place| self.scopes[place].names.get(&symbol))
                        .find_map(routine);
                    at = here.parent;
                }
                (found, symbol)
            }
            _ => return error(name.span, "expected the name of a function or task"),
        };
        let Some(id) = found else {
            let symbol = self.names.name(symbol);
            return error(name.span, format!("there is no function or task `{symbol}`"));
        };
        self.prepare(id, name.span)?;
        Ok(id)
    }

    /// Declares the variables of a routine before its first call.
    fn prepare(&mut self, id: RoutineId, span: Span) -> Result<()> {
        if self.routines[id].ready {
            return Ok(());
        }
        let (tree, scope) = (self.routines[id].tree, self.routines[id].scope);
        self.routines[id].ready = true;
        let first = self.variables.len();
        if let Some(data_type) = &tree.result {
            let data_type = self.resolve(data_type, scope, span)?;
            let name = format!("{}result", self.scopes[scope].path);
            let mut variable = Variable::new(name, span, data_type);
            (variable.variable, variable.temporary) = (true, true);
            self.variables.push(variable);
            let result = self.variables.len() - 1;
            self.declare(scope, tree.name, Entity::Variable(result), span)?;
            self.routines[id].result = Some(result);
        }
        self.declare_locals(&tree.items, scope)?;
        for item in &tree.items {
            let ItemKind::Declaration(declaration) = &item.kind else { continue };
            let Some(direction) = declaration.direction else { continue };
            for declared in &declaration.names {
                let name = declared.name;
                if let Some(&Entity::Variable(variable)) = self.scopes[scope].names.get(&name) {
                    let default = declared.value.as_ref();
                    let port = RoutinePort { direction, name, variable, default };
                    self.routines[id].ports.push(port);
                }
            }
        }
        self.routines[id].locals = (first..self.variables.len()).collect();
        Ok(())
    }

    pub(super) fn result_type(
        &mut self,
        name: &Expr,
        scope: ScopeId,
        span: Span,
    ) -> Result<Rc<Type>> {
        let id = self.find_routine(name, scope)?;
        match self.routines[id].result {
            Some(result) => Ok(self.variables[result].data_type.clone()),
            None => error(span, "a task has no value"),
        }
    }

    pub(super) fn call_function(
        &mut self,
        name: &Expr,
        arguments: &[Connection],
        scope: ScopeId,
        span: Span,
    ) -> Result<Value> {
        let id = self.find_routine(name, scope)?;
        let Some(result) = self.routines[id].result else {
            return error(span, "a task has no value");
        };
        let arguments = self.bind(id, arguments, scope, span)?;
        // Outside of procedures there is no place yet for the variables of the function.
        let outside = self.layers.is_empty();
        if outside {
            self.layers.push(Layer::default());
        }
        self.functions += 1;
        let value = self.call(id, &arguments, span, |this| Ok(this.read(result)));
        self.functions -= 1;
        if outside {
            self.layers.clear();
        }
        value
    }

    pub(super) fn call_task(
        &mut self,
        name: &Expr,
        arguments: &[Connection],
        unused: bool,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let id = self.find_routine(name, scope)?;
        if self.routines[id].result.is_some() && !unused {
            return error(span, "the value of a function must be used");
        }
        let arguments = self.bind(id, arguments, scope, span)?;
        let outputs: Vec<(VariableId, Value, &Expr)> = self.call(id, &arguments, span, |this| {
            let ports = this.routines[id].ports.clone();
            let outputs = ports.iter().zip(&arguments);
            let outputs = outputs.filter(|(port, _)| port.direction != PortDirection::Input);
            Ok(outputs
                .filter_map(|(port, argument)| {
                    argument.map(|(target, _)| (port.variable, this.read(port.variable), target))
                })
                .collect())
        })?;
        for (port, value, target) in outputs {
            let data_type = self.variables[port].data_type.clone();
            let value = self.convert_for(target, value, &data_type, scope)?;
            self.assign(target, value, true, scope)?;
        }
        Ok(())
    }

    /// Finds the argument for each port, by its place or its name.
    fn bind<'e>(
        &self,
        id: RoutineId,
        arguments: &'e [Connection],
        scope: ScopeId,
        span: Span,
    ) -> Result<Vec<Argument<'e>>>
    where
        'a: 'e,
    {
        let info = &self.routines[id];
        let ports = &info.ports;
        let mut bound: Vec<Argument<'e>> = vec![None; ports.len()];
        for (place, (name, value, span)) in arguments.iter().enumerate() {
            let at = match name {
                None => Some(place).filter(|&place| place < ports.len()),
                Some(name) => ports.iter().position(|port| port.name == *name),
            };
            let Some(at) = at else {
                return match name {
                    None => error(*span, format!("this needs {} arguments", ports.len())),
                    Some(name) => {
                        let name = self.names.name(*name);
                        error(*span, format!("there is no argument `{name}`"))
                    }
                };
            };
            if bound[at].is_some() {
                return error(*span, "this argument is given twice");
            }
            bound[at] = value.as_ref().map(|value| (value, scope));
        }
        for (port, bound) in ports.iter().zip(&mut bound) {
            if bound.is_none() {
                *bound = port.default.map(|value| (value, info.scope));
            }
            if bound.is_none() {
                return error(span, format!("this needs {} arguments", ports.len()));
            }
        }
        Ok(bound)
    }

    fn call<T>(
        &mut self,
        id: RoutineId,
        arguments: &[Argument<'_>],
        span: Span,
        finish: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let ports = self.routines[id].ports.clone();
        if self.routines[id].active >= MAX_CALLS {
            return error(span, "calls are nested too deeply");
        }
        let mut inputs = Vec::new();
        for (port, argument) in ports.iter().zip(arguments) {
            if let (true, Some((value, scope))) =
                (port.direction != PortDirection::Output, argument)
            {
                let data_type = self.variables[port.variable].data_type.clone();
                inputs.push((port.variable, self.typed(value, *scope, &data_type)?));
            }
        }
        // A call inside of another one must not change its variables.
        let locals = self.routines[id].locals.clone();
        let outer = self.routines[id].active > 0;
        let saved: Vec<State> = if outer {
            locals.iter().map(|&local| self.current(local, true)).collect()
        } else {
            Vec::new()
        };
        for &local in &locals {
            let value = self.out.graph.constant(self.variables[local].data_type.initial());
            self.set(local, true, State { value, may: Mask::All, must: Mask::All });
        }
        for (port, value) in inputs {
            self.set(port, true, State { value, may: Mask::All, must: Mask::All });
        }
        let (tree, inner) = (self.routines[id].tree, self.routines[id].scope);
        self.routines[id].active += 1;
        self.results.push(self.routines[id].result);
        let loops = std::mem::take(&mut self.loops);
        let result =
            self.start_locals(&tree.items, inner).and_then(|()| self.sequence(&tree.body, inner));
        self.loops = loops;
        self.results.pop();
        self.routines[id].active -= 1;
        self.clear_exit(Exit::Return);
        result?;
        let result = finish(self)?;
        for (&local, state) in locals.iter().zip(saved) {
            self.set(local, true, state);
        }
        Ok(result)
    }
}
