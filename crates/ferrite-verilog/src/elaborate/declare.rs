//! Declares everything in a module, and expands instances and generate blocks.

use ferrite_base::{Diagnostics, Interner, Span, Symbol};
use ferrite_ir::Bits;

use super::{Elaborator, Entity, MAX_BITS, Result, ScopeId, Variable, VariableId, Work, error};
use crate::syntax::keyword as kw;
use crate::syntax::tree::{
    CaseKind, Connection, DataType, Declaration, Declarator, Expr, ExprKind, GenerateBlock,
    Instance, Item, ItemKind, ModuleTree, Parameter, PortDirection, Range,
};

/// Modules inside modules.
const MAX_HIERARCHY: u32 = 100;
/// Copies that one generate loop makes.
const MAX_COPIES: u32 = 1 << 16;

/// The value of a parameter from outside, with its place.
pub(super) type Override = (Option<Symbol>, Bits, bool, Span);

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
    let mut used = Vec::new();
    trees.iter().for_each(|tree| collect_instances(&tree.items, &mut used));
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
        overrides: Vec<Override>,
        path: String,
        depth: u32,
    ) -> Result<ScopeId> {
        if depth > MAX_HIERARCHY {
            return error(tree.span, "modules are nested too deeply, or contain themselves");
        }
        let scope = self.add_scope(None, path);
        self.scopes[scope].implicit_wires = tree.implicit_wires;
        let mut overrides = overrides;
        self.declare_items(&tree.items, scope, &mut overrides, depth);
        if let Some((name, _, _, span)) = overrides.first() {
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

    fn declare_items(
        &mut self,
        items: &'a [Item],
        scope: ScopeId,
        overrides: &mut Vec<Override>,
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
        overrides: &mut Vec<Override>,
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

    pub(super) fn declare_parameter(
        &mut self,
        parameter: &'a Parameter,
        scope: ScopeId,
        overrides: &mut Vec<Override>,
    ) -> Result<()> {
        let place =
            overrides.iter().position(|(name, ..)| name.is_none_or(|n| n == parameter.name));
        let given = place.filter(|_| !parameter.local).map(|place| overrides.remove(place));
        let (bits, signed) = match given {
            Some((_, bits, signed, _)) => (bits, signed),
            None => self.constant(&parameter.value, scope)?,
        };
        let (bits, signed) = match &parameter.data_type {
            None => (bits, signed),
            Some(data_type) => {
                let width = match (data_type.integer, &data_type.range) {
                    (Some(width), _) => width,
                    (None, Some(range)) => {
                        let bounds = self.range(range, scope)?;
                        self.width_of(bounds, range.0.span)?
                    }
                    (None, None) => bits.width(),
                };
                (bits.resize(width, signed), data_type.signed)
            }
        };
        self.declare(scope, parameter.name, Entity::Constant { bits, signed }, parameter.span)
    }

    fn range(&mut self, range: &Range, scope: ScopeId) -> Result<(i64, i64)> {
        Ok((self.integer(&range.0, scope)?, self.integer(&range.1, scope)?))
    }

    pub(super) fn width_of(&self, (left, right): (i64, i64), span: Span) -> Result<u32> {
        let width = left.abs_diff(right).saturating_add(1);
        if width > MAX_BITS {
            return error(span, "this range is too large");
        }
        Ok(width as u32)
    }

    /// Declares the names of a declaration. Returns the variables.
    pub(super) fn declare_variables(
        &mut self,
        declaration: &'a Declaration,
        scope: ScopeId,
    ) -> Result<Vec<VariableId>> {
        let bounds = self.bounds(&declaration.data_type, scope)?;
        let mut out = Vec::new();
        for name in &declaration.names {
            let id = self.declare_variable(declaration, name, bounds, scope)?;
            out.push(id);
            if let Some(value) = declaration.supply {
                let width = self.variables[id].total;
                let bits = if value { Bits::ones(width) } else { Bits::zero(width) };
                let value = self.out.graph.constant(bits);
                self.drive_all(id, value, name.span);
            }
            if let Some(value) = &name.value {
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

    pub(super) fn bounds(&mut self, data_type: &DataType, scope: ScopeId) -> Result<(i64, i64)> {
        match (data_type.integer, &data_type.range) {
            (Some(width), _) => Ok((i64::from(width) - 1, 0)),
            (None, Some(range)) => self.range(range, scope),
            (None, None) => Ok((0, 0)),
        }
    }

    fn declare_variable(
        &mut self,
        declaration: &Declaration,
        name: &'a Declarator,
        (left, right): (i64, i64),
        scope: ScopeId,
    ) -> Result<VariableId> {
        if declaration.direction == Some(PortDirection::Inout) {
            return error(name.span, "`inout` ports are not supported");
        }
        let width = self.width_of((left, right), name.span)?;
        let mut dimensions = Vec::new();
        let mut total = u64::from(width);
        for range in &name.dimensions {
            let bounds = self.range(range, scope)?;
            total = total.saturating_mul(u64::from(self.width_of(bounds, range.0.span)?));
            dimensions.push(bounds);
        }
        if total > MAX_BITS {
            return error(name.span, "this array is too large to become registers");
        }
        let variable = Variable {
            name: format!("{}{}", self.scopes[scope].path, self.names.name(name.name)),
            span: name.span,
            width,
            signed: declaration.data_type.signed,
            left,
            right,
            dimensions,
            total: total as u32,
            variable: declaration.variable.unwrap_or(false),
            temporary: self.scopes[scope].temporary,
            direction: declaration.direction,
            drives: Vec::new(),
            initial: None,
            any_on_collision: declaration.any_on_collision,
            read: false,
            latches: Vec::new(),
        };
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
        if first.total < second.total {
            (first.left, first.right) = (second.left, second.right);
            (first.width, first.total) = (second.width, second.total);
            first.dimensions = second.dimensions;
        }
        first.direction = first.direction.or(declaration.direction);
        first.signed |= second.signed;
        first.variable |= second.variable;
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
            let name = self.names.name(instance.module);
            return error(span, format!("the module `{name}` is not defined"));
        };
        let mut overrides = Vec::new();
        for (name, value, span) in &instance.parameters {
            if let Some(value) = value {
                let (bits, signed) = self.constant(value, scope)?;
                overrides.push((*name, bits, signed, *span));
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
                for _ in 0..MAX_COPIES {
                    // The variable lives in a scope of its own, so that the condition can see it.
                    let trial = self.add_scope(Some(scope), String::new());
                    let bits = value.resize(32, true);
                    let entity = Entity::Constant { bits: bits.clone(), signed: true };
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
                self.variables.push(Variable {
                    name: format!("{}{}", self.scopes[scope].path, self.names.name(*name)),
                    span: expr.span,
                    width: 1,
                    signed: false,
                    left: 0,
                    right: 0,
                    dimensions: Vec::new(),
                    total: 1,
                    variable: false,
                    temporary: false,
                    direction: None,
                    drives: Vec::new(),
                    initial: None,
                    any_on_collision: false,
                    read: false,
                    latches: Vec::new(),
                });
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
