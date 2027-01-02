//! Declares everything in a module, and expands instances and generate blocks.

use std::rc::Rc;

use ferrite_base::{Diagnostics, Interner, Span, Symbol};
use ferrite_ir::Bits;

use super::types::Type;
use super::{Elaborator, Entity, Result, ScopeId, Variable, VariableId, Work, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{
    CaseKind, Connection, DataType, Declaration, Declarator, Expr, ExprKind, GenerateBlock,
    Instance, Item, ItemKind, ModuleTree, Parameter, PortDirection, TypeKind,
};

/// Modules inside modules.
const MAX_HIERARCHY: u32 = 100;
/// Copies that one generate loop makes.
const MAX_COPIES: u32 = 1 << 16;

/// The value of a parameter from outside, with the scope of its names and its place.
#[derive(Clone, Copy)]
pub(super) struct Override<'a> {
    pub(super) name: Option<Symbol>,
    pub(super) value: &'a Expr,
    pub(super) scope: ScopeId,
    pub(super) span: Span,
}

/// Takes what a parameter gets from outside, if it does.
fn take_override<'a>(
    overrides: &mut Vec<Override<'a>>,
    name: Symbol,
    local: bool,
) -> Option<Override<'a>> {
    let place = overrides.iter().position(|given| given.name.is_none_or(|n| n == name));
    place.filter(|_| !local).map(|place| overrides.remove(place))
}

pub(super) fn find_top<'a>(
    trees: &'a [ModuleTree],
    top: Option<&str>,
    names: &Interner,
    problems: &mut Diagnostics,
) -> Option<&'a ModuleTree> {
    if let Some(top) = top {
        let found = trees.iter().find(|tree| names.name(tree.name) == top);
        if found.is_none() {
            problems.error(Span::default(), format!("there is no module `{top}`"));
        }
        return found;
    }
    let used = used_modules(trees);
    let free: Vec<_> = trees.iter().filter(|tree| !used.contains(&tree.name)).collect();
    if let [only] = free[..] {
        return Some(only);
    }
    let list: Vec<_> = free.iter().map(|tree| format!("`{}`", names.name(tree.name))).collect();
    let message = match list.len() {
        0 => "there is no top module".to_owned(),
        _ => format!("name the top module, which could be {}", list.join(", ")),
    };
    problems.error(free.first().map_or(Span::default(), |tree| tree.span), message);
    None
}

/// The modules that instances name.
pub(super) fn used_modules(trees: &[ModuleTree]) -> Vec<Symbol> {
    let mut used = Vec::new();
    trees.iter().for_each(|tree| collect_instances(&tree.items, &mut used));
    used
}

fn collect_instances(items: &[Item], used: &mut Vec<Symbol>) {
    for item in items {
        match &item.kind {
            ItemKind::Instance(instance) => used.push(instance.module),
            ItemKind::GenerateFor { body, .. } | ItemKind::GenerateBlock(body) => {
                collect_instances(&body.items, used);
            }
            ItemKind::GenerateIf { then, otherwise, .. } => {
                collect_instances(&then.items, used);
                otherwise.iter().for_each(|block| collect_instances(&block.items, used));
            }
            ItemKind::GenerateCase { arms, .. } => {
                arms.iter().for_each(|(_, block)| collect_instances(&block.items, used));
            }
            _ => {}
        }
    }
}

impl<'a> Elaborator<'a> {
    pub(super) fn declare_module(
        &mut self,
        tree: &'a ModuleTree,
        overrides: Vec<Override<'a>>,
        path: String,
        depth: u32,
    ) -> Result<ScopeId> {
        if depth > MAX_HIERARCHY {
            return error(tree.span, "modules are nested too deeply, or contain themselves");
        }
        let scope = self.add_scope(Some(self.unit), path);
        self.scopes[scope].implicit_wires = tree.implicit_wires;
        let mut overrides = overrides;
        self.declare_items(&tree.items, scope, &mut overrides, depth);
        if let Some(Override { name, span, .. }) = overrides.first() {
            let name = name.map_or("so many".into(), |name| format!("`{}`", self.names.name(name)));
            let module = self.names.name(tree.name);
            self.problems.error(*span, format!("`{module}` does not have {name} parameters"));
        }
        for (name, span) in &tree.ports {
            let declared = matches!(
                self.scopes[scope].names.get(name),
                Some(Entity::Variable(id)) if self.variables[*id].direction.is_some()
            );
            if !declared {
                let name = self.names.name(*name);
                self.problems.error(*span, format!("the port `{name}` has no direction"));
            }
        }
        Ok(scope)
    }

    pub(super) fn declare_items(
        &mut self,
        items: &'a [Item],
        scope: ScopeId,
        overrides: &mut Vec<Override<'a>>,
        depth: u32,
    ) {
        // Constants may call functions that come later.
        for item in items {
            if let ItemKind::Routine(routine) = &item.kind {
                let result = self.declare_routine(routine, scope, item.span);
                self.report(result);
            }
        }
        let mut blocks = 0;
        for item in items {
            let result = self.declare_item(item, scope, overrides, depth, &mut blocks);
            self.report(result);
        }
    }

    fn report(&mut self, result: Result<()>) {
        if let Err(problem) = result {
            self.problems.push(problem);
        }
    }

    fn declare_item(
        &mut self,
        item: &'a Item,
        scope: ScopeId,
        overrides: &mut Vec<Override<'a>>,
        depth: u32,
        blocks: &mut u32,
    ) -> Result<()> {
        let span = item.span;
        let work = match &item.kind {
            ItemKind::Parameter(parameter) => {
                return self.declare_parameter(parameter, scope, overrides);
            }
            ItemKind::Declaration(declaration) => {
                return self.declare_variables(declaration, scope).map(|_| ());
            }
            ItemKind::TypeParameter { local, name, value } => {
                let given = take_override(overrides, *name, *local);
                return self.declare_type_parameter(*name, value, given, scope, span);
            }
            ItemKind::Typedef(data_type, name) => {
                return self.declare_type(data_type, name, scope);
            }
            ItemKind::Import(package, name) => return self.import(*package, *name, scope, span),
            ItemKind::Message(task, text) => {
                match self.names.name(*task) {
                    "$info" => {}
                    "$warning" => self.problems.warn(span, text.clone()),
                    task => self.problems.error(span, format!("{task}: {text}")),
                }
                return Ok(());
            }
            ItemKind::Genvar | ItemKind::Routine(_) => return Ok(()),
            ItemKind::Assign(target, value) => Work::Assign { scope, target, value },
            ItemKind::Always(sensitivity, body) => Work::Always { scope, sensitivity, body },
            ItemKind::Initial(body) => Work::Initial { scope, body },
            ItemKind::Gate(gate) => Work::Gate { scope, gate },
            ItemKind::Instance(instance) => {
                return self.declare_instance(instance, scope, span, depth);
            }
            _ => {
                *blocks += 1;
                return self.generate(item, scope, depth, *blocks);
            }
        };
        self.work.push((work, span));
        Ok(())
    }

    /// The type of a parameter without one of its own is that of its value.
    pub(super) fn declare_parameter(
        &mut self,
        parameter: &'a Parameter,
        scope: ScopeId,
        overrides: &mut Vec<Override<'a>>,
    ) -> Result<()> {
        let given = take_override(overrides, parameter.name, parameter.local);
        let (value, from) =
            given.map_or((&parameter.value, scope), |given| (given.value, given.scope));
        let tree = parameter.data_type.as_ref();
        let tree = tree.filter(|tree| !matches!(tree.kind, TypeKind::String));
        let alone = tree
            .is_none_or(|tree| matches!(tree.kind, TypeKind::Implicit) && tree.ranges.is_empty());
        let (bits, data_type) = if alone && parameter.dimensions.is_empty() {
            // Only a sign at most, so the width is that of the value.
            let (bits, signed) = self.constant(value, from)?;
            let signed = tree.map_or(signed, |tree| tree.signed.unwrap_or(false));
            let width = bits.width();
            (bits, Rc::new(Type::word(width, signed)))
        } else {
            let plain = DataType::default();
            let element = self.resolve(tree.unwrap_or(&plain), scope, parameter.span)?;
            let data_type = self.array(element, &parameter.dimensions, false, scope)?;
            let result = self.with_z(|this| this.typed(value, from, &data_type))?;
            let Some(bits) = self.out.graph.constant_of(result) else {
                return error(value.span, "this must be constant");
            };
            (bits.clone(), data_type)
        };
        self.declare(scope, parameter.name, Entity::Constant { bits, data_type }, parameter.span)
    }

    fn declare_type_parameter(
        &mut self,
        name: Symbol,
        value: &'a DataType,
        given: Option<Override<'a>>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let data_type = match given {
            None => self.resolve(value, scope, span)?,
            Some(given) => match self.named_type(given.value, given.scope)? {
                Some(data_type) => data_type,
                None => return error(given.span, "this parameter needs a type"),
            },
        };
        self.declare(scope, name, Entity::Type(data_type), span)
    }

    pub(super) fn declare_type(
        &mut self,
        data_type: &'a DataType,
        name: &'a Declarator,
        scope: ScopeId,
    ) -> Result<()> {
        let element = self.resolve(data_type, scope, name.span)?;
        let data_type = self.array(element, &name.dimensions, false, scope)?;
        self.declare(scope, name.name, Entity::Type(data_type), name.span)
    }

    /// Declares the names of a declaration. Returns the variables.
    pub(super) fn declare_variables(
        &mut self,
        declaration: &'a Declaration,
        scope: ScopeId,
    ) -> Result<Vec<VariableId>> {
        let span = declaration.names.first().map_or(Span::default(), |name| name.span);
        let element = self.resolve(&declaration.data_type, scope, span)?;
        let mut out = Vec::new();
        for name in &declaration.names {
            let id = self.declare_variable(declaration, name, &element, scope)?;
            out.push(id);
            if let Some(value) = declaration.supply {
                let width = self.variables[id].total;
                let bits = if value { Bits::ones(width) } else { Bits::zero(width) };
                let value = self.out.graph.constant(bits);
                self.drive_all(id, value, name.span);
            }
            if let Some(value) = &name.value {
                if declaration.direction == Some(PortDirection::Input) {
                    self.defaults.insert(id, value);
                    continue;
                }
                if self.variables[id].temporary {
                    // It gets its value each time that the block runs.
                    continue;
                }
                let work = if self.variables[id].variable {
                    Work::Initialized { scope, variable: id, value }
                } else {
                    Work::Declared { scope, variable: id, value }
                };
                self.work.push((work, name.span));
            }
        }
        Ok(out)
    }

    fn declare_variable(
        &mut self,
        declaration: &Declaration,
        name: &'a Declarator,
        element: &Rc<Type>,
        scope: ScopeId,
    ) -> Result<VariableId> {
        if declaration.direction == Some(PortDirection::Inout) {
            return error(name.span, "`inout` ports are not supported");
        }
        let data_type = self.array(element.clone(), &name.dimensions, false, scope)?;
        let path = format!("{}{}", self.scopes[scope].path, self.names.name(name.name));
        let mut variable = Variable::new(path, name.span, data_type);
        variable.variable = declaration.variable.unwrap_or(false);
        // The types of SystemVerilog leave open what assigns a variable.
        let old = matches!(
            declaration.data_type.kind,
            TypeKind::Implicit | TypeKind::Integer { two_state: false, .. }
        );
        variable.net = !variable.variable || !old;
        variable.temporary = self.scopes[scope].temporary || declaration.automatic;
        variable.direction = declaration.direction;
        variable.any_on_collision = declaration.any_on_collision;
        if let Some(&Entity::Variable(id)) = self.scopes[scope].names.get(&name.name) {
            return self.complete_port(id, variable, declaration);
        }
        self.variables.push(variable);
        let id = self.variables.len() - 1;
        self.declare(scope, name.name, Entity::Variable(id), name.span)?;
        Ok(id)
    }

    /// Joins `output [3:0] q;` with `reg [3:0] q;`.
    fn complete_port(
        &mut self,
        id: VariableId,
        second: Variable,
        declaration: &Declaration,
    ) -> Result<VariableId> {
        let first = &mut self.variables[id];
        if first.direction.is_some() == second.direction.is_some() {
            return error(second.span, format!("`{}` is declared twice", second.name));
        }
        if first.total != second.total && first.total != 1 && second.total != 1 {
            return error(second.span, format!("`{}` is declared with two widths", second.name));
        }
        let signed = first.data_type.signed || second.data_type.signed;
        if first.total < second.total {
            first.data_type = second.data_type;
            (first.width, first.total) = (second.width, second.total);
            first.dimensions = second.dimensions;
        }
        if signed != first.data_type.signed {
            first.data_type = Rc::new(Type { signed, ..(*first.data_type).clone() });
        }
        first.direction = first.direction.or(declaration.direction);
        first.variable |= second.variable;
        first.net &= second.net;
        Ok(id)
    }

    fn declare_instance(
        &mut self,
        instance: &'a Instance,
        scope: ScopeId,
        span: Span,
        depth: u32,
    ) -> Result<()> {
        let Some(&tree) = self.modules.get(&instance.module) else {
            return self.declare_other(instance, scope, span);
        };
        let mut overrides = Vec::new();
        for (name, value, span) in &instance.parameters {
            if let Some(value) = value {
                overrides.push(Override { name: *name, value, scope, span: *span });
            }
        }
        let path = format!("{}{}.", self.scopes[scope].path, self.names.name(instance.name));
        let inner = self.declare_module(tree, overrides, path, depth + 1)?;
        self.declare(scope, instance.name, Entity::Scope(inner), span)?;
        if instance.ports.len() > tree.ports.len() {
            return error(span, "the instance has more connections than the module has ports");
        }
        for (place, connection) in instance.ports.iter().enumerate() {
            let result = self.connect(tree, inner, place, connection, scope);
            self.report(result);
        }
        let given = |place: usize, name: Symbol| {
            instance.ports.get(place).is_some_and(|(name, ..)| name.is_none())
                || instance.ports.iter().any(|(other, ..)| *other == Some(name))
        };
        for (place, (name, _)) in tree.ports.iter().enumerate() {
            if !given(place, *name) {
                let result = self.connect_rest(instance, tree, place, inner, scope, span);
                self.report(result);
            }
        }
        Ok(())
    }

    /// Connects a port that an instance does not mention.
    fn connect_rest(
        &mut self,
        instance: &Instance,
        tree: &'a ModuleTree,
        place: usize,
        inner: ScopeId,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let name = tree.ports[place].0;
        let Some(&Entity::Variable(port)) = self.scopes[inner].names.get(&name) else {
            return Ok(());
        };
        let same = instance.wildcard && self.lookup(name, scope).is_some();
        let (scope, value) = match self.defaults.get(&port) {
            _ if same => (scope, &tree.port_names[place]),
            Some(&value) => (inner, value),
            None if instance.wildcard => {
                let name = self.names.name(name);
                return error(span, format!("`.*` finds no signal for the port `{name}`"));
            }
            None => return Ok(()),
        };
        let work = match self.variables[port].direction {
            Some(PortDirection::Input) => Work::Input { scope, port, value },
            _ => Work::Output { scope, port, target: value },
        };
        self.work.push((work, span));
        Ok(())
    }

    fn connect(
        &mut self,
        tree: &ModuleTree,
        inner: ScopeId,
        place: usize,
        (name, value, span): &'a Connection,
        scope: ScopeId,
    ) -> Result<()> {
        let name = name.unwrap_or(tree.ports[place].0);
        let port = match self.scopes[inner].names.get(&name) {
            Some(&Entity::Variable(id)) if self.variables[id].direction.is_some() => id,
            _ => {
                let (module, name) = (self.names.name(tree.name), self.names.name(name));
                return error(*span, format!("`{module}` has no port `{name}`"));
            }
        };
        let Some(value) = value else { return Ok(()) };
        let work = match self.variables[port].direction {
            Some(PortDirection::Input) => Work::Input { scope, port, value },
            _ => Work::Output { scope, port, target: value },
        };
        self.work.push((work, *span));
        Ok(())
    }

    fn generate(&mut self, item: &'a Item, scope: ScopeId, depth: u32, number: u32) -> Result<()> {
        match &item.kind {
            ItemKind::GenerateFor { variable, init, condition, step, body } => {
                let name = self.block_name(body, number);
                let mut value = self.constant(init, scope)?.0;
                let genvar = Rc::new(Type::word(32, true));
                for _ in 0..MAX_COPIES {
                    // The variable lives in a scope of its own, so that the condition can see it.
                    let trial = self.add_scope(Some(scope), String::new());
                    let bits = value.resize(32, true);
                    let data_type = genvar.clone();
                    let entity = Entity::Constant { bits: bits.clone(), data_type };
                    self.declare(trial, *variable, entity.clone(), item.span)?;
                    if self.constant(condition, trial)?.0.is_zero() {
                        return Ok(());
                    }
                    let index = bits.to_i64(true).unwrap_or(0);
                    let copy = self.add_loop_scope(scope, name, index, item.span)?;
                    self.declare(copy, *variable, entity, item.span)?;
                    self.declare_items(&body.items, copy, &mut Vec::new(), depth);
                    if self.problems.has_errors() {
                        return Ok(());
                    }
                    value = self.constant(step, trial)?.0;
                }
                error(item.span, "this loop does not end, or has too many steps")
            }
            ItemKind::GenerateIf { condition, then, otherwise } => {
                let holds = !self.constant(condition, scope)?.0.is_zero();
                let block = if holds { Some(then) } else { otherwise.as_ref() };
                self.generate_block(block, scope, depth, number, item.span)
            }
            ItemKind::GenerateCase { subject, arms } => {
                let block = self.choose(subject, arms, scope)?;
                self.generate_block(block, scope, depth, number, item.span)
            }
            ItemKind::GenerateBlock(block) => {
                self.generate_block(Some(block), scope, depth, number, item.span)
            }
            _ => Ok(()),
        }
    }

    fn choose(
        &mut self,
        subject: &'a Expr,
        arms: &'a [(Vec<Expr>, GenerateBlock)],
        scope: ScopeId,
    ) -> Result<Option<&'a GenerateBlock>> {
        for (patterns, block) in arms.iter().filter(|(patterns, _)| !patterns.is_empty()) {
            for pattern in patterns {
                let hits = self.match_patterns(
                    CaseKind::Plain,
                    subject,
                    &[std::slice::from_ref(pattern)],
                    scope,
                )?;
                if self.out.graph.constant_of(hits.conditions[0]).is_some_and(Bits::is_ones) {
                    return Ok(Some(block));
                }
            }
        }
        Ok(arms.iter().find(|(patterns, _)| patterns.is_empty()).map(|(_, block)| block))
    }

    fn block_name(&mut self, block: &GenerateBlock, number: u32) -> Symbol {
        block.name.unwrap_or_else(|| self.names.intern(&format!("genblk{number}")))
    }

    fn generate_block(
        &mut self,
        block: Option<&'a GenerateBlock>,
        scope: ScopeId,
        depth: u32,
        number: u32,
        span: Span,
    ) -> Result<()> {
        let Some(block) = block else { return Ok(()) };
        // `else if` does not open a scope of its own.
        if let [item] = &block.items[..]
            && block.name.is_none()
            && matches!(item.kind, ItemKind::GenerateIf { .. } | ItemKind::GenerateCase { .. })
        {
            return self.generate(item, scope, depth, number);
        }
        let name = self.block_name(block, number);
        let inner = self.add_named_scope(scope, name, span)?;
        self.declare_items(&block.items, inner, &mut Vec::new(), depth);
        Ok(())
    }

    /// Declares names that are used without declaration where that is allowed.
    pub(super) fn declare_implicit(&mut self, work: &Work<'a>) {
        match work {
            Work::Assign { scope, target: expr, .. }
            | Work::Input { scope, value: expr, .. }
            | Work::Output { scope, target: expr, .. } => self.implicit_names(expr, *scope),
            Work::Gate { scope, gate } => {
                gate.terminals.iter().for_each(|expr| self.implicit_names(expr, *scope));
            }
            _ => {}
        }
    }

    fn implicit_names(&mut self, expr: &Expr, scope: ScopeId) {
        match &expr.kind {
            ExprKind::Concat(list) => {
                list.iter().for_each(|expr| self.implicit_names(expr, scope));
            }
            ExprKind::Name(name)
                if self.scopes[scope].implicit_wires && self.lookup(*name, scope).is_none() =>
            {
                let path = format!("{}{}", self.scopes[scope].path, self.names.name(*name));
                let wire = Rc::new(Type::word(1, false));
                self.variables.push(Variable::new(path, expr.span, wire));
                let id = self.variables.len() - 1;
                self.scopes[scope].names.insert(*name, Entity::Variable(id));
            }
            _ => {}
        }
    }

    /// Whether a gate inverts its result, and its operation.
    pub(super) fn gate_kind(kind: Symbol) -> (bool, Symbol) {
        match kind {
            kw::NAND => (true, kw::AND),
            kw::NOR => (true, kw::OR),
            kw::XNOR => (true, kw::XOR),
            kw::NOT => (true, kw::BUF),
            _ => (false, kind),
        }
    }
}
