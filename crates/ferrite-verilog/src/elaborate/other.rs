//! Instances of modules in another language, and being one.

use std::rc::Rc;

use ferrite_base::{Interner, Span, Symbol};
use ferrite_ir::{Argument, Direction, Part, Port, same_name};

use super::types::Type;
use super::{Elaborator, Entity, Result, ScopeId, Variable, VariableId, Work, error};
use crate::syntax::tree::{
    Connection, Expr, ExprKind, Instance, ItemKind, ModuleTree, PortDirection,
};

/// What an instance in another language gives to the parameters of a module.
pub(super) fn overrides(
    tree: &ModuleTree,
    arguments: &[Argument],
    names: &mut Interner,
) -> Vec<(Option<Symbol>, Expr)> {
    let parameters = tree.items.iter().filter_map(|item| match &item.kind {
        ItemKind::Parameter(parameter) if !parameter.local => Some(parameter.name),
        _ => None,
    });
    let parameters: Vec<_> = parameters.collect();
    let mut out = Vec::new();
    for Argument { name, value, signed } in arguments {
        let name = name.as_ref().map(|name| {
            let known = parameters.iter().map(|&parameter| names.name(parameter));
            let name = same_name(known, name).unwrap_or(name).to_owned();
            names.intern(&name)
        });
        let kind = ExprKind::Number { bits: value.clone(), signed: *signed };
        out.push((name, Expr { kind, span: tree.span, depth: 1 }));
    }
    out
}

impl<'a> Elaborator<'a> {
    /// Adds an instance of a module that is not in Verilog.
    pub(super) fn declare_other(
        &mut self,
        instance: &'a Instance,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let module = self.names.name(instance.module).to_owned();
        if !self.others.has(&module) {
            return error(span, format!("the module `{module}` is not defined"));
        }
        if instance.wildcard {
            return error(span, "`.*` is not supported for a module in another language");
        }
        let mut arguments = Vec::new();
        for (name, value, _) in &instance.parameters {
            if let Some(value) = value {
                let (value, signed) = self.constant(value, scope)?;
                let name = name.map(|name| self.names.name(name).to_owned());
                arguments.push(Argument { name, value, signed });
            }
        }
        let Some(part) = self.others.elaborate(&module, &arguments, self.problems) else {
            return Ok(());
        };
        let inner = self.add_named_scope(scope, instance.name, span)?;
        let number = self.parts.len() as u32;
        let mut ports = Vec::new();
        for (port, at) in part.ports.iter().zip(0..) {
            let id = self.declare_other_port(port, inner, span)?;
            if port.direction == Direction::Output {
                let value = self.out.graph.output(number, at, port.width);
                self.drive_all(id, value, span);
            }
            ports.push(id);
        }
        let path = self.scopes[inner].path.clone();
        self.parts.push(Part { module: Rc::clone(&part), path, inputs: Vec::new() });
        let mut given = vec![false; ports.len()];
        for (place, connection) in instance.ports.iter().enumerate() {
            let at = self.find_other_port(&part.ports, &module, place, connection)?;
            if std::mem::replace(&mut given[at], true) {
                return error(connection.2, "this port is connected twice");
            }
            self.connect_other(ports[at], connection, scope)?;
        }
        for (at, port) in part.ports.iter().enumerate() {
            if port.direction == Direction::Output {
                continue;
            }
            if !given[at] {
                // Its default value in VHDL is not known here.
                let message = format!("the input `{}` of `{module}` is not connected", port.name);
                return error(span, message);
            }
            self.variables[ports[at]].read = true;
            let value = self.wire(ports[at]);
            self.parts[number as usize].inputs.push((at as u32, value));
        }
        Ok(())
    }

    fn declare_other_port(
        &mut self,
        port: &Port,
        inner: ScopeId,
        span: Span,
    ) -> Result<VariableId> {
        let name = format!("{}{}", self.scopes[inner].path, port.name);
        let data_type = Rc::new(Type::word(port.width, false));
        let mut variable = Variable::new(name, span, data_type);
        variable.direction = Some(match port.direction {
            Direction::Input => PortDirection::Input,
            Direction::Output => PortDirection::Output,
        });
        self.variables.push(variable);
        let (id, name) = (self.variables.len() - 1, self.names.intern(&port.name));
        self.declare(inner, name, Entity::Variable(id), span)?;
        Ok(id)
    }

    /// The number of the port that a connection means.
    fn find_other_port(
        &self,
        ports: &[Port],
        module: &str,
        place: usize,
        (name, _, span): &Connection,
    ) -> Result<usize> {
        let Some(name) = name.map(|name| self.names.name(name)) else {
            if place < ports.len() {
                return Ok(place);
            }
            return error(*span, "the instance has more connections than the module has ports");
        };
        let found = same_name(ports.iter().map(|port| &port.name[..]), name);
        match ports.iter().position(|port| Some(&port.name[..]) == found) {
            Some(at) => Ok(at),
            None => error(*span, format!("`{module}` has no port `{name}`")),
        }
    }

    fn connect_other(
        &mut self,
        port: VariableId,
        (_, value, span): &'a Connection,
        scope: ScopeId,
    ) -> Result<()> {
        let input = self.variables[port].direction == Some(PortDirection::Input);
        let work = match value {
            Some(value) if input => Work::Input { scope, port, value },
            Some(target) => Work::Output { scope, port, target },
            None if input => return error(*span, "an input in another language needs a value"),
            None => return Ok(()),
        };
        self.work.push((work, *span));
        Ok(())
    }
}
