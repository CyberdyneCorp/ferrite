//! Functions and tasks, which are expanded where they are called.

use ferrite_base::{Span, Symbol};
use ferrite_ir::Value;

use super::mask::Mask;
use super::process::{Layer, State};
use super::{
    Elaborator, Entity, Result, RoutineId, RoutineInfo, ScopeId, Variable, VariableId, error,
};
use crate::syntax::tree::{Expr, ItemKind, PortDirection, Routine};

/// Calls of a routine inside itself.
const MAX_CALLS: u32 = 100;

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

    fn find_routine(&mut self, name: Symbol, scope: ScopeId, span: Span) -> Result<RoutineId> {
        // Inside a function its name means the result, so variables do not count here.
        let mut at = Some(scope);
        while let Some(scope) = at {
            if let Some(&Entity::Routine(id)) = self.scopes[scope].names.get(&name) {
                self.prepare(id, span)?;
                return Ok(id);
            }
            at = self.scopes[scope].parent;
        }
        error(span, format!("there is no function or task `{}`", self.names.name(name)))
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
            let (left, right) = self.bounds(data_type, scope)?;
            let width = self.width_of((left, right), span)?;
            self.variables.push(Variable {
                name: format!("{}result", self.scopes[scope].path),
                span,
                width,
                signed: data_type.signed,
                left,
                right,
                dimensions: Vec::new(),
                total: width,
                variable: true,
                temporary: true,
                direction: None,
                drives: Vec::new(),
                initial: None,
                any_on_collision: false,
                read: false,
                latches: Vec::new(),
            });
            self.declare(scope, tree.name, Entity::Variable(first), span)?;
            self.routines[id].result = Some(first);
        }
        self.declare_locals(&tree.items, scope)?;
        for item in &tree.items {
            let ItemKind::Declaration(declaration) = &item.kind else { continue };
            let Some(direction) = declaration.direction else { continue };
            for name in &declaration.names {
                if let Some(&Entity::Variable(port)) = self.scopes[scope].names.get(&name.name) {
                    self.routines[id].ports.push((direction, port));
                }
            }
        }
        self.routines[id].locals = (first..self.variables.len()).collect();
        Ok(())
    }

    pub(super) fn result_type(
        &mut self,
        name: Symbol,
        scope: ScopeId,
        span: Span,
    ) -> Result<(u32, bool)> {
        let id = self.find_routine(name, scope, span)?;
        match self.routines[id].result {
            Some(result) => Ok((self.variables[result].width, self.variables[result].signed)),
            None => error(span, "a task has no value"),
        }
    }

    pub(super) fn call_function(
        &mut self,
        name: Symbol,
        arguments: &[Expr],
        scope: ScopeId,
        span: Span,
    ) -> Result<Value> {
        let id = self.find_routine(name, scope, span)?;
        let Some(result) = self.routines[id].result else {
            return error(span, "a task has no value");
        };
        // Outside of procedures there is no place yet for the variables of the function.
        let outside = self.layers.is_empty();
        if outside {
            self.layers.push(Layer::default());
        }
        self.functions += 1;
        let value = self.call(id, arguments, scope, span, |this| Ok(this.read(result)));
        self.functions -= 1;
        if outside {
            self.layers.clear();
        }
        value
    }

    pub(super) fn call_task(
        &mut self,
        name: Symbol,
        arguments: &[Expr],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let id = self.find_routine(name, scope, span)?;
        if self.routines[id].result.is_some() {
            return error(span, "the value of a function must be used");
        }
        let outputs = self.call(id, arguments, scope, span, |this| {
            let ports = this.routines[id].ports.clone();
            let outputs = ports.iter().zip(arguments);
            let outputs = outputs.filter(|((direction, _), _)| *direction != PortDirection::Input);
            Ok(outputs.map(|(&(_, port), target)| (port, this.read(port), target)).collect())
        })?;
        let outputs: Vec<(VariableId, Value, &Expr)> = outputs;
        for (port, value, target) in outputs {
            let width = self.target_width(target, scope)?;
            let value = self.out.graph.extend(value, width, self.variables[port].signed);
            self.assign(target, value, true, scope)?;
        }
        Ok(())
    }

    fn call<T>(
        &mut self,
        id: RoutineId,
        arguments: &[Expr],
        scope: ScopeId,
        span: Span,
        finish: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let ports = self.routines[id].ports.clone();
        if ports.len() != arguments.len() {
            return error(span, format!("this needs {} arguments", ports.len()));
        }
        if self.routines[id].active >= MAX_CALLS {
            return error(span, "calls are nested too deeply");
        }
        let mut inputs = Vec::new();
        for (&(direction, port), argument) in ports.iter().zip(arguments) {
            if direction != PortDirection::Output {
                let value = self.sized(argument, scope, self.variables[port].total)?;
                inputs.push((port, value));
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
            let value = self.out.graph.unknown(self.variables[local].total);
            self.set(local, true, State { value, may: Mask::All, must: Mask::All });
        }
        for (port, value) in inputs {
            self.set(port, true, State { value, may: Mask::All, must: Mask::All });
        }
        let (tree, inner) = (self.routines[id].tree, self.routines[id].scope);
        self.routines[id].active += 1;
        let result = tree.body.iter().try_for_each(|stmt| self.execute(stmt, inner));
        self.routines[id].active -= 1;
        result?;
        let result = finish(self)?;
        for (&local, state) in locals.iter().zip(saved) {
            self.set(local, true, state);
        }
        Ok(result)
    }
}
