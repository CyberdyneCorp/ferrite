//! Entities and packages, and the instances of entities.

use ferrite_base::{Diagnostics, Interner, Span, Symbol};
use ferrite_ir::Argument;

use super::declare::Region;
use super::name::Denoted;
use super::place::Place;
use super::types::Type;
use super::{Elaborator, Entity, ObjectClass, Result, ScopeId, Typed, VariableId, error};
use crate::syntax::tree::{
    Association, Body, Expr, ExprKind, Instance, Interface, Item, ItemKind, Mode, Unit, UnitKind,
};

/// Entities inside entities.
const MAX_HIERARCHY: usize = 100;

/// Reports units that are there twice or belong to nothing.
pub(super) fn check_units(units: &[Unit], names: &Interner, problems: &mut Diagnostics) {
    let key = |unit: &Unit| match &unit.kind {
        UnitKind::Entity { .. } | UnitKind::Package(_) => (0, None, unit.name),
        UnitKind::Architecture { entity, .. } => (1, Some(*entity), unit.name),
        UnitKind::PackageBody(_) => (2, None, unit.name),
    };
    for (at, unit) in units.iter().enumerate() {
        let name = names.name(unit.name);
        if units[..at].iter().any(|before| key(before) == key(unit)) {
            problems.error(unit.span, format!("`{name}` is defined twice"));
        }
        let owned = match &unit.kind {
            UnitKind::Architecture { entity, .. } => find_entity(units, *entity).is_some(),
            UnitKind::PackageBody(_) => units
                .iter()
                .any(|one| one.name == unit.name && matches!(one.kind, UnitKind::Package(_))),
            _ => true,
        };
        if !owned {
            problems.error(unit.span, format!("nothing is declared that `{name}` belongs to"));
        }
    }
}

fn find_entity(units: &[Unit], name: Symbol) -> Option<&Unit> {
    units.iter().find(|unit| unit.name == name && matches!(unit.kind, UnitKind::Entity { .. }))
}

/// All entities.
pub(super) fn entities(units: &[Unit]) -> impl Iterator<Item = &Unit> + Clone {
    units.iter().filter(|unit| matches!(unit.kind, UnitKind::Entity { .. }))
}

/// The units that instances name.
pub(super) fn used_units(units: &[Unit]) -> Vec<Symbol> {
    let mut used = Vec::new();
    for unit in units {
        if let UnitKind::Architecture { body, .. } = &unit.kind {
            collect_instances(&body.items, &mut used);
        }
    }
    used
}

pub(super) fn find_top<'a>(
    units: &'a [Unit],
    top: Option<&str>,
    names: &Interner,
    problems: &mut Diagnostics,
) -> Option<&'a Unit> {
    let mut entities = entities(units);
    if let Some(top) = top {
        let found = entities.find(|unit| names.name(unit.name).eq_ignore_ascii_case(top));
        if found.is_none() {
            problems.error(Span::default(), format!("there is no entity `{top}`"));
        }
        return found;
    }
    let used = used_units(units);
    let free: Vec<_> = entities.filter(|unit| !used.contains(&unit.name)).collect();
    if let [only] = free[..] {
        return Some(only);
    }
    let list: Vec<_> = free.iter().map(|unit| format!("`{}`", names.name(unit.name))).collect();
    let message = match list.len() {
        0 => "there is no top entity".to_owned(),
        _ => format!("name the top entity, which could be {}", list.join(", ")),
    };
    problems.error(free.first().map_or(Span::default(), |unit| unit.span), message);
    None
}

fn collect_instances(items: &[Item], used: &mut Vec<Symbol>) {
    let mut inside = |body: &Body| collect_instances(&body.items, used);
    for item in items {
        match &item.kind {
            ItemKind::GenerateFor { body, .. } | ItemKind::Block(body) => inside(body),
            ItemKind::GenerateIf(arms) => arms.iter().for_each(|(_, arm)| inside(arm)),
            ItemKind::GenerateCase { arms, .. } => {
                arms.iter().for_each(|(_, arm)| inside(arm));
            }
            ItemKind::Instance(_) | ItemKind::Process { .. } => {}
        }
    }
    used.extend(items.iter().filter_map(|item| match &item.kind {
        ItemKind::Instance(instance) => last_name(&instance.unit),
        _ => None,
    }));
}

fn last_name(expr: &Expr) -> Option<Symbol> {
    match expr.kind {
        ExprKind::Name(name) | ExprKind::Member(_, name) => Some(name),
        _ => None,
    }
}

/// A generic or port and what an instance gives it.
pub(super) struct Connection<'a> {
    name: Symbol,
    /// The port, or the part of it that is meant.
    formal: Option<&'a Expr>,
    actual: &'a Expr,
}

impl<'a> Elaborator<'a> {
    /// Expands the whole design.
    pub(super) fn run(&mut self, top: &'a Unit, arguments: &[Argument]) {
        self.out.name = self.spelled(top.name, top.span);
        let scope = self.add_scope(None, String::new());
        if let Err(problem) = self.top(top, arguments, scope) {
            return self.problems.push(problem);
        }
        if !self.problems.has_errors() {
            self.finish(top, scope);
        }
    }

    fn top(&mut self, unit: &'a Unit, arguments: &[Argument], scope: ScopeId) -> Result<()> {
        let UnitKind::Entity { generics, ports, .. } = &unit.kind else { return Ok(()) };
        self.use_names(scope, &unit.uses)?;
        self.check_arguments(arguments, generics, unit.span)?;
        for (at, generic) in generics.iter().enumerate() {
            let ty = self.subtype(&generic.subtype, scope)?;
            if let Some(argument) = self.given_argument(arguments, at, generic) {
                let value = self.argument_value(argument, &ty, generic.span)?;
                self.declare_generic(generic, value, scope)?;
                continue;
            }
            let Some(default) = &generic.default else {
                let message = "a generic of the top entity needs a default value";
                return error(generic.span, message);
            };
            let value = self.eval_as(default, scope, &ty)?;
            self.declare_generic(generic, value, scope)?;
        }
        for port in ports {
            let ty = self.subtype(&port.subtype, scope)?;
            if matches!(ty, Type::Record(_)) || ty.is_memory() {
                let message = "the ports of the top entity cannot be records or arrays of words";
                return error(port.span, message);
            }
            if self.width_of(&ty, port.span)? == 0 {
                return error(port.span, "this port has no bits");
            }
            let name = self.spelled(port.name, port.span);
            self.declare_port(port, &name, ty, scope)?;
        }
        self.architecture(unit, None, scope, unit.span)
    }

    fn declare_generic(&mut self, generic: &Interface, value: Typed, scope: ScopeId) -> Result<()> {
        if self.constant_of(&value).is_none() {
            return error(generic.span, "the value of a generic must be constant");
        }
        self.declare(scope, generic.name, Entity::Value(value), generic.span)
    }

    fn declare_port(
        &mut self,
        port: &Interface,
        name: &str,
        ty: Type,
        scope: ScopeId,
    ) -> Result<VariableId> {
        let mode = port.mode.unwrap_or(Mode::In);
        if mode == Mode::Inout {
            return error(port.span, "`inout` ports are not supported");
        }
        let class = ObjectClass::Signal;
        let id = self.object(name, ty, class, Some(mode), scope, port.span)?;
        self.declare(scope, port.name, Entity::Object(id), port.span)?;
        if let (Mode::Out, Some(default)) = (mode, &port.default) {
            let ty = self.variables[id].ty.clone();
            let value = self.eval_as(default, scope, &ty)?;
            self.variables[id].initial = Some(self.initial_bits(value.value, default.span)?);
        }
        Ok(id)
    }

    /// Expands the architecture of an entity, whose generics and ports are declared.
    fn architecture(
        &mut self,
        unit: &'a Unit,
        wanted: Option<Symbol>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let fitting = self.units.iter().filter_map(|one| match &one.kind {
            UnitKind::Architecture { entity, body }
                if *entity == unit.name && wanted.is_none_or(|name| name == one.name) =>
            {
                Some((&one.uses, body))
            }
            _ => None,
        });
        let fitting: Vec<_> = fitting.collect();
        let name = self.names.name(unit.name);
        let Some(&(uses, body)) = fitting.last() else {
            return error(span, format!("the entity `{name}` has no such architecture"));
        };
        if fitting.len() > 1 {
            // Other tools may take another one.
            let message = format!("`{name}` has several architectures, and the last one is used");
            self.problems.warn(span, message);
        }
        if let UnitKind::Entity { declarations, .. } = &unit.kind {
            self.declarations(declarations, scope, Region::Concurrent)?;
        }
        self.use_names(scope, uses)?;
        self.body(body, scope);
        Ok(())
    }

    /// Reads a package with its body.
    pub(super) fn read_package(&mut self, name: Symbol, span: Span) -> Result<ScopeId> {
        let find = |body: bool| {
            self.units.iter().find(|unit| {
                unit.name == name
                    && match unit.kind {
                        UnitKind::Package(_) => !body,
                        UnitKind::PackageBody(_) => body,
                        _ => false,
                    }
            })
        };
        let (Some(unit), body) = (find(false), find(true)) else {
            let name = self.names.name(name);
            return error(span, format!("there is no package `{name}`"));
        };
        self.packages.insert(name, None);
        let scope = self.add_scope(None, format!("{}.", self.plain_name(name)));
        self.use_names(scope, &unit.uses)?;
        if let UnitKind::Package(declarations) = &unit.kind {
            self.declarations(declarations, scope, Region::Package)?;
        }
        self.packages.insert(name, Some(scope));
        if let Some(Unit { kind: UnitKind::PackageBody(declarations), uses, .. }) = body {
            let inner = self.add_scope(Some(scope), self.scopes[scope].path.clone());
            self.use_names(inner, uses)?;
            self.declarations(declarations, inner, Region::Package)?;
        }
        Ok(scope)
    }

    pub(super) fn instance(
        &mut self,
        instance: &'a Instance,
        label: &str,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        if self.hierarchy.len() >= MAX_HIERARCHY {
            return error(span, "entities are nested too deeply, or contain themselves");
        }
        if self.problems.has_errors() {
            return Ok(());
        }
        self.count_copy(span)?;
        let component = if instance.direct { None } else { self.component(instance, scope)? };
        let name = last_name(&instance.unit).filter(|_| self.is_in_work(&instance.unit));
        let Some(unit) = name.and_then(|name| find_entity(self.units, name)) else {
            if let Some(component) = component {
                return self.other_instance(instance, component, label, scope, span);
            }
            let name = name.map_or("", |name| self.names.name(name));
            return error(instance.unit.span, format!("the entity `{name}` is not defined"));
        };
        let UnitKind::Entity { generics, ports, .. } = &unit.kind else { return Ok(()) };
        // The order of a component counts, if there is one.
        let (shown_generics, shown_ports) =
            component.map_or((&generics[..], &ports[..]), |c| (&c.generics[..], &c.ports[..]));
        let mut given = self.connections(&instance.generics, shown_generics)?;
        for generic in component.iter().flat_map(|component| &component.generics) {
            let missing = !given.iter().any(|one| one.name == generic.name);
            if let (true, Some(actual)) = (missing, generic.default.as_deref()) {
                given.push(Connection { name: generic.name, formal: None, actual });
            }
        }
        let path = format!("{}{label}.", self.scopes[scope].path);
        let inner = self.add_scope(None, path);
        self.use_names(inner, &unit.uses)?;
        self.generics(generics, &given, scope, inner, span)?;
        let connections = self.connections(&instance.ports, shown_ports)?;
        self.ports(ports, &connections, scope, inner, span)?;
        self.hierarchy.push(unit.name);
        let result = self.architecture(unit, instance.architecture, inner, span);
        self.hierarchy.pop();
        result
    }

    /// Whether a unit is given alone or as `work.unit`.
    fn is_in_work(&self, expr: &Expr) -> bool {
        match Self::path_of(expr).as_deref() {
            Some([_]) => true,
            Some([library, _]) => *library == self.standard.work,
            _ => false,
        }
    }

    fn component(
        &mut self,
        instance: &'a Instance,
        scope: ScopeId,
    ) -> Result<Option<&'a crate::syntax::tree::Component>> {
        let span = instance.unit.span;
        let entity = match Self::path_of(&instance.unit).as_deref() {
            Some([name]) => self.find(*name, scope, span)?,
            Some([package @ .., name]) => {
                let (library, package) = match package {
                    [library, package] => (*library, *package),
                    _ => (self.standard.work, package[0]),
                };
                let package = self.package(library, package, span)?;
                match self.scopes[package].names.get(name) {
                    Some(entity) => entity.clone(),
                    None => return error(span, "the package has no such component"),
                }
            }
            _ => return error(span, "expected a component"),
        };
        match entity {
            Entity::Component(component) => Ok(Some(component)),
            _ => error(span, "this is not a component"),
        }
    }

    /// Finds out which generic or port each entry of a map means.
    pub(super) fn connections(
        &self,
        list: &'a [Association],
        interfaces: &[Interface],
    ) -> Result<Vec<Connection<'a>>> {
        let mut out: Vec<Connection<'a>> = Vec::new();
        for (at, Association { choices, value: actual }) in list.iter().enumerate() {
            let formal = match &choices[..] {
                [] => None,
                [only] => Some(only),
                _ => return error(actual.span, "expected one name"),
            };
            let name = match formal.map(|formal| &formal.kind) {
                None => interfaces.get(at).map(|one| one.name),
                Some(ExprKind::Name(name)) => Some(*name),
                Some(ExprKind::Apply(base, _) | ExprKind::Member(base, _)) => match base.kind {
                    ExprKind::Name(name) => Some(name),
                    _ => None,
                },
                _ => None,
            };
            let Some(name) = name.filter(|name| interfaces.iter().any(|one| one.name == *name))
            else {
                let span = formal.map_or(actual.span, |formal| formal.span);
                return error(span, "there is no such generic or port");
            };
            let whole = |one: &Connection<'_>| {
                one.formal.is_none_or(|formal| matches!(formal.kind, ExprKind::Name(_)))
            };
            let connection = Connection { name, formal, actual };
            if out.iter().any(|one| one.name == name && (whole(one) || whole(&connection))) {
                return error(actual.span, "this generic or port is connected twice");
            }
            out.push(connection);
        }
        Ok(out)
    }

    pub(super) fn generics(
        &mut self,
        generics: &[Interface],
        given: &[Connection<'a>],
        outer: ScopeId,
        inner: ScopeId,
        span: Span,
    ) -> Result<()> {
        self.check_names(given, generics)?;
        for generic in generics {
            let ty = self.subtype(&generic.subtype, inner)?;
            let given = given.iter().find(|one| one.name == generic.name);
            let value = match (given, &generic.default) {
                (Some(one), _) if !matches!(one.actual.kind, ExprKind::Open) => {
                    self.eval_as(one.actual, outer, &ty)?
                }
                (_, Some(default)) => self.eval_as(default, inner, &ty)?,
                _ => {
                    let name = self.names.name(generic.name);
                    return error(span, format!("the generic `{name}` needs a value"));
                }
            };
            self.declare_generic(generic, value, inner)?;
        }
        Ok(())
    }

    /// A component may not have more than the entity.
    fn check_names(&self, given: &[Connection<'a>], interfaces: &[Interface]) -> Result<()> {
        for one in given {
            if !interfaces.iter().any(|interface| interface.name == one.name) {
                let name = self.names.name(one.name);
                return error(one.actual.span, format!("the entity has no `{name}`"));
            }
        }
        Ok(())
    }

    pub(super) fn ports(
        &mut self,
        ports: &'a [Interface],
        given: &[Connection<'a>],
        outer: ScopeId,
        inner: ScopeId,
        span: Span,
    ) -> Result<()> {
        self.check_names(given, ports)?;
        for port in ports {
            let mut given = given
                .iter()
                .filter(|one| one.name == port.name && !matches!(one.actual.kind, ExprKind::Open))
                .peekable();
            let mut ty = self.subtype(&port.subtype, inner)?;
            if ty.width().is_none()
                && let Some(one) = given.peek()
            {
                // The port takes the bounds of what it is connected to.
                let found = match self.denote(one.actual, outer, Some(&ty))? {
                    Denoted::Place(place) => place.ty,
                    Denoted::Value(value) => value.ty,
                    _ => return error(one.actual.span, "expected a signal"),
                };
                ty = ty.with_bounds(found.bounds());
            }
            let name = self.plain_name(port.name).to_owned();
            let id = self.declare_port(port, &name, ty, inner)?;
            let input = self.variables[id].mode == Some(Mode::In);
            if input && given.peek().is_none() {
                let Some(default) = &port.default else {
                    let name = self.names.name(port.name);
                    return error(span, format!("the input `{name}` is not connected"));
                };
                let ty = self.variables[id].ty.clone();
                let value = self.eval_as(default, inner, &ty)?;
                let place = Place::whole(id, ty);
                self.drive_place(&place, value.value, default.span)?;
            }
            for one in given {
                self.connect(id, one, outer, inner)?;
            }
        }
        Ok(())
    }

    fn connect(
        &mut self,
        port: VariableId,
        connection: &Connection<'a>,
        outer: ScopeId,
        inner: ScopeId,
    ) -> Result<()> {
        let span = connection.actual.span;
        let formal = match connection.formal {
            Some(formal) => self.target(formal, inner)?,
            None => Place::whole(port, self.variables[port].ty.clone()),
        };
        if self.variables[port].mode == Some(Mode::In) {
            let value = self.eval_as(connection.actual, outer, &formal.ty)?;
            return self.drive_place(&formal, value.value, span);
        }
        let actual = self.target(connection.actual, outer)?;
        let info = &self.variables[actual.root];
        if info.class != ObjectClass::Signal || info.mode == Some(Mode::In) {
            return error(span, "an output must be connected to a signal that can be driven");
        }
        let value = self.read_place(&formal);
        let value = self.fit(value, &actual.ty, span)?;
        self.drive_place(&actual, value.value, span)
    }

    /// Drives a part of a signal from outside of processes.
    fn drive_place(&mut self, place: &Place, value: ferrite_ir::Value, span: Span) -> Result<()> {
        let unknown = self.out.graph.unknown(self.variables[place.root].total);
        let (value, may, must) = self.write_place(place, unknown, value);
        if may != must {
            return error(span, "the index must be constant here");
        }
        self.drive(place.root, value, &may, span);
        Ok(())
    }
}
