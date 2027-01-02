//! Instances of modules in another language, and being one.

use std::rc::Rc;

use ferrite_base::Span;
use ferrite_ir::{Argument, Direction, Module, Part};

use super::types::{ArrayKind, Bounds, Type};
use super::{Drive, Elaborator, Entity, Result, ScopeId, Typed, VariableId, error};
use crate::syntax::tree::{Component, Instance, Interface, Mode};

/// Width of integers in other languages.
const INTEGER_WIDTH: u32 = 32;

impl<'a> Elaborator<'a> {
    /// What an instance in another language gives to a generic.
    pub(super) fn given_argument<'b>(
        &self,
        arguments: &'b [Argument],
        at: usize,
        generic: &Interface,
    ) -> Option<&'b Argument> {
        let wanted = self.plain_name(generic.name);
        arguments.iter().enumerate().find_map(|(place, argument)| {
            let fits = match &argument.name {
                Some(name) => name.eq_ignore_ascii_case(wanted),
                None => place == at,
            };
            fits.then_some(argument)
        })
    }

    /// Reports arguments for generics that the entity does not have.
    pub(super) fn check_arguments(
        &self,
        arguments: &[Argument],
        generics: &[Interface],
        span: Span,
    ) -> Result<()> {
        for (at, argument) in arguments.iter().enumerate() {
            let known = match &argument.name {
                Some(name) => generics
                    .iter()
                    .any(|generic| self.plain_name(generic.name).eq_ignore_ascii_case(name)),
                None => at < generics.len(),
            };
            if !known {
                let name = argument.name.as_deref().unwrap_or("so many");
                return error(
                    span,
                    format!("an instance in Verilog gives `{name}`, which is no generic here"),
                );
            }
        }
        Ok(())
    }

    /// The value of a generic from a number in Verilog.
    pub(super) fn argument_value(
        &mut self,
        argument: &Argument,
        ty: &Type,
        span: Span,
    ) -> Result<Typed> {
        let Argument { value, signed, .. } = argument;
        let number = value.to_i64(*signed);
        let (ty, fits) = match ty {
            Type::Integer { low, high, .. } => {
                (ty.clone(), number.is_some_and(|number| (*low..=*high).contains(&number)))
            }
            Type::Enumeration(info) => {
                let count = if info.width() == 1 { 2 } else { info.literals.len() as i64 };
                (ty.clone(), number.is_some_and(|number| (0..count).contains(&number)))
            }
            _ if is_vector(ty) => {
                let bounds = ty.bounds().unwrap_or_else(|| Bounds::down_from(value.width()));
                let width = bounds.count() as u32;
                // Only copies of the sign or zeros may be lost.
                let fits = value.resize(width, *signed).resize(value.width(), *signed) == *value
                    || value.resize(width, false).resize(value.width(), false) == *value;
                (ty.with_bounds(Some(bounds)), fits)
            }
            _ => return error(span, "a module in Verilog cannot give a value of this type"),
        };
        if !fits {
            let wanted = match &ty {
                Type::Integer { low, high, .. } => format!("is not from {low} to {high}"),
                _ => format!("does not fit `{}`", ty.name()),
            };
            return error(span, format!("the value that a module in Verilog gives {wanted}"));
        }
        let width = self.width_of(&ty, span)?;
        let value = self.out.graph.constant(value.resize(width, *signed));
        Ok(Typed { value, ty })
    }

    /// The value of a generic for a parameter in Verilog.
    fn to_argument(&self, generic: &Interface, value: &Typed) -> Result<Argument> {
        let Some(bits) = self.constant_of(value) else {
            return error(generic.span, "the value of a generic must be constant");
        };
        let (value, signed) = match &value.ty {
            Type::Integer { .. } => (bits.resize(INTEGER_WIDTH, value.ty.is_signed()), true),
            Type::Enumeration(info) if info.width() == 1 => (bits.clone(), false),
            ty if is_vector(ty) => (bits.clone(), ty.array_kind() == Some(ArrayKind::Signed)),
            _ => {
                return error(generic.span, "a module in Verilog cannot take a value of this type");
            }
        };
        Ok(Argument { name: Some(self.plain_name(generic.name).to_owned()), value, signed })
    }

    /// Adds an instance of a component whose module is not in VHDL.
    pub(super) fn other_instance(
        &mut self,
        instance: &'a Instance,
        component: &'a Component,
        label: &str,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let name = self.plain_name(component.name).to_owned();
        if !self.others.has(&name) {
            return error(instance.unit.span, format!("the entity `{name}` is not defined"));
        }
        let path = format!("{}{label}.", self.scopes[scope].path);
        // The types of a component are those of its surroundings.
        let inner = self.add_scope(Some(scope), path.clone());
        let given = self.connections(&instance.generics, &component.generics)?;
        self.generics(&component.generics, &given, scope, inner, span)?;
        let mut arguments = Vec::new();
        for generic in &component.generics {
            if let Some(Entity::Value(value)) = self.scopes[inner].names.get(&generic.name) {
                arguments.push(self.to_argument(generic, value)?);
            }
        }
        let connections = self.connections(&instance.ports, &component.ports)?;
        self.ports(&component.ports, &connections, scope, inner, span)?;
        let Some(module) = self.others.elaborate(&name, &arguments, self.problems) else {
            return Ok(());
        };
        let inputs = self.join_ports(component, &module, inner, span)?;
        self.parts.push(Part { module: Rc::clone(&module), path, inputs });
        Ok(())
    }

    /// Connects the ports of a component to those of its module, and returns the inputs.
    fn join_ports(
        &mut self,
        component: &Component,
        module: &Module,
        inner: ScopeId,
        span: Span,
    ) -> Result<Vec<(u32, ferrite_ir::Value)>> {
        let number = self.parts.len() as u32;
        let (mut inputs, mut taken) = (Vec::new(), vec![false; module.ports.len()]);
        for port in &component.ports {
            let name = self.plain_name(port.name);
            let names = module.ports.iter().map(|port| &port.name[..]);
            let found = ferrite_ir::same_name(names.clone(), name);
            let Some(at) = names.clone().position(|name| Some(name) == found) else {
                return error(port.span, format!("`{}` has no port `{name}`", module.name));
            };
            let Some(&Entity::Object(id)) = self.scopes[inner].names.get(&port.name) else {
                continue;
            };
            taken[at] = true;
            self.check_port(port, id, &module.ports[at])?;
            let (at, width) = (at as u32, self.variables[id].total);
            if self.variables[id].mode == Some(Mode::In) {
                let value = self.read_variable(id);
                inputs.push((at, value));
            } else {
                let value = self.out.graph.output(number, at, width);
                self.variables[id].drives.push(Drive { lo: 0, width, value, span });
            }
        }
        let missing = module
            .ports
            .iter()
            .zip(taken)
            .find(|(port, taken)| !taken && port.direction == Direction::Input);
        if let Some((port, _)) = missing {
            return error(span, format!("the component lacks the input `{}`", port.name));
        }
        Ok(inputs)
    }

    fn check_port(&self, port: &Interface, id: VariableId, other: &ferrite_ir::Port) -> Result<()> {
        let info = &self.variables[id];
        if matches!(info.ty, Type::Record(_)) || info.ty.is_memory() {
            return error(
                port.span,
                "a port of a module in Verilog cannot be a record or an array of words",
            );
        }
        if (info.mode == Some(Mode::In)) != (other.direction == Direction::Input) {
            return error(
                port.span,
                format!("the port `{}` has another direction in Verilog", other.name),
            );
        }
        if info.total != other.width {
            let message = format!(
                "the port `{}` has {} bits here, but {} in Verilog",
                other.name, info.total, other.width
            );
            return error(port.span, message);
        }
        Ok(())
    }
}

/// Whether a type is a vector of bits.
fn is_vector(ty: &Type) -> bool {
    matches!(ty.array_kind(), Some(ArrayKind::Logic | ArrayKind::Unsigned | ArrayKind::Signed))
}
