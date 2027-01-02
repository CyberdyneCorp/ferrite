//! Statements, run one after the other.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};

use super::branch::Hits;
use super::flow::Exit;
use super::mask::Mask;
use super::process::State;
use super::types::Type;
use super::{Elaborator, Entity, Result, ScopeId, VariableId, error};
use crate::syntax::tree::{Declaration, Expr, Item, ItemKind, Stmt, StmtKind};

/// System tasks without effect on hardware.
const IGNORED_TASKS: &[&str] = &[
    "$display",
    "$displayb",
    "$displayh",
    "$displayo",
    "$write",
    "$writeb",
    "$writeh",
    "$writeo",
    "$monitor",
    "$strobe",
    "$finish",
    "$stop",
    "$dumpfile",
    "$dumpvars",
    "$dumpon",
    "$dumpoff",
    "$timeformat",
    "$fdisplay",
    "$fwrite",
    "$fclose",
    "$fflush",
    "$info",
    "$warning",
    "$error",
    "$fatal",
];

impl<'a> Elaborator<'a> {
    pub(super) fn execute(&mut self, stmt: &'a Stmt, scope: ScopeId) -> Result<()> {
        match &stmt.kind {
            StmtKind::Empty => Ok(()),
            StmtKind::Block { name, items, body } => {
                let scope = if name.is_some() || !items.is_empty() {
                    self.block_scope(stmt, scope)?
                } else {
                    scope
                };
                self.start_locals(items, scope)?;
                self.sequence(body, scope)
            }
            StmtKind::Assign { target, value, blocking } => {
                let value = self.for_target(target, value, scope)?;
                self.assign(target, value, *blocking, scope)
            }
            StmtKind::If { condition, then, otherwise, full } => {
                let condition = self.condition(condition, scope)?;
                let hits = Hits { conditions: vec![condition], parallel: false, complete: *full };
                self.branch(&hits, &[&**then], otherwise.as_deref(), scope)
            }
            StmtKind::Case(case) => self.case(case, scope),
            StmtKind::For { init, condition, step, body } => {
                self.sequence(init, scope)?;
                self.run_loop(
                    condition.span,
                    &mut |this, first| {
                        if !first {
                            this.sequence(step, scope)?;
                        }
                        this.holds(condition, scope)
                    },
                    &mut |this| this.execute(body, scope),
                )
            }
            StmtKind::While { condition, body, last } => self.run_loop(
                condition.span,
                &mut |this, first| Ok(*last && first || this.holds(condition, scope)?),
                &mut |this| this.execute(body, scope),
            ),
            StmtKind::Repeat { count, body } => {
                let mut left = self.integer(count, scope)?;
                self.run_loop(
                    count.span,
                    &mut |_, _| {
                        left -= 1;
                        Ok(left >= 0)
                    },
                    &mut |this| this.execute(body, scope),
                )
            }
            StmtKind::Foreach { array, variables, body } => {
                self.foreach(stmt, array, variables, body, scope)
            }
            StmtKind::Return(value) => self.return_value(value.as_ref(), scope, stmt.span),
            StmtKind::Break => self.leave(Exit::Break, stmt.span),
            StmtKind::Continue => self.leave(Exit::Continue, stmt.span),
            StmtKind::Call { task, arguments, unused } => {
                self.call_task(task, arguments, *unused, scope, stmt.span)
            }
            StmtKind::SystemCall { task } => {
                let name = self.names.name(*task);
                if IGNORED_TASKS.contains(&name) {
                    return Ok(());
                }
                error(stmt.span, format!("`{name}` is not supported for synthesis"))
            }
        }
    }

    fn return_value(&mut self, value: Option<&Expr>, scope: ScopeId, span: Span) -> Result<()> {
        let Some(&result) = self.results.last() else {
            return error(span, "`return` belongs into a function or task");
        };
        match (result, value) {
            (Some(result), Some(value)) => {
                let data_type = self.variables[result].data_type.clone();
                let value = self.typed(value, scope, &data_type)?;
                self.set(result, true, State { value, may: Mask::All, must: Mask::All });
            }
            (None, None) => {}
            (Some(_), None) => return error(span, "a function must return a value"),
            (None, Some(_)) => return error(span, "this has no value to return"),
        }
        self.leave(Exit::Return, span)
    }

    fn foreach(
        &mut self,
        stmt: &'a Stmt,
        array: &Expr,
        names: &[Option<(Symbol, Span)>],
        body: &'a Stmt,
        scope: ScopeId,
    ) -> Result<()> {
        let mut data_type = self.place_type(array, scope)?;
        let key = (std::ptr::from_ref(stmt), scope);
        let inner = match self.block_scopes.get(&key) {
            Some(&inner) => inner,
            None => {
                let inner = self.add_scope(Some(scope), self.scopes[scope].path.clone());
                self.scopes[inner].temporary = true;
                self.block_scopes.insert(key, inner);
                inner
            }
        };
        let mut dimensions = Vec::new();
        for name in names {
            let (left, right) = data_type.bounds();
            let variable = match name {
                Some((name, span)) => Some(self.index_variable_of(*name, inner, *span)?),
                None => None,
            };
            dimensions.push((left, right, variable));
            data_type = Self::element_of(&data_type, array.span)?;
        }
        self.for_each_index(&dimensions, body, inner)
    }

    fn index_variable_of(
        &mut self,
        name: Symbol,
        scope: ScopeId,
        span: Span,
    ) -> Result<VariableId> {
        if let Some(Entity::Variable(id)) = self.scopes[scope].names.get(&name) {
            return Ok(*id);
        }
        let path = self.names.name(name).to_owned();
        let mut variable = super::Variable::new(path, span, Rc::new(Type::word(32, true)));
        variable.temporary = true;
        self.variables.push(variable);
        let id = self.variables.len() - 1;
        self.declare(scope, name, Entity::Variable(id), span)?;
        Ok(id)
    }

    /// Gives the variables that each run has anew their first values.
    pub(super) fn start_locals(&mut self, items: &'a [Item], scope: ScopeId) -> Result<()> {
        for item in items {
            let ItemKind::Declaration(Declaration { direction: None, names, .. }) = &item.kind
            else {
                continue;
            };
            for name in names {
                let Some(&Entity::Variable(id)) = self.scopes[scope].names.get(&name.name) else {
                    continue;
                };
                if !self.variables[id].temporary {
                    continue;
                }
                let data_type = self.variables[id].data_type.clone();
                let value = match &name.value {
                    Some(value) => self.typed(value, scope, &data_type)?,
                    None => self.out.graph.constant(data_type.initial()),
                };
                self.set(id, true, State { value, may: Mask::All, must: Mask::All });
            }
        }
        Ok(())
    }

    fn block_scope(&mut self, stmt: &'a Stmt, outer: ScopeId) -> Result<ScopeId> {
        let key = (std::ptr::from_ref(stmt), outer);
        if let Some(&scope) = self.block_scopes.get(&key) {
            return Ok(scope);
        }
        let StmtKind::Block { name, items, .. } = &stmt.kind else { return Ok(outer) };
        let scope = match name {
            Some(name) => self.add_named_scope(outer, *name, stmt.span)?,
            None => self.add_scope(Some(outer), self.scopes[outer].path.clone()),
        };
        self.declare_locals(items, scope)?;
        self.block_scopes.insert(key, scope);
        Ok(scope)
    }

    /// Declares what stands at the start of a block, function or task.
    pub(super) fn declare_locals(&mut self, items: &'a [Item], scope: ScopeId) -> Result<()> {
        for item in items {
            match &item.kind {
                ItemKind::Parameter(parameter) => {
                    self.declare_parameter(parameter, scope, &mut Vec::new())?;
                }
                ItemKind::Declaration(declaration) => {
                    let given = declaration.names.iter().find(|name| name.value.is_some());
                    if let Some(name) = given
                        && !self.scopes[scope].temporary
                        && !declaration.automatic
                    {
                        let message = "a variable here needs `automatic` to have a value";
                        return error(name.span, message);
                    }
                    self.declare_variables(declaration, scope)?;
                }
                ItemKind::Typedef(data_type, name) => self.declare_type(data_type, name, scope)?,
                ItemKind::Import(package, name) => {
                    self.import(*package, *name, scope, item.span)?;
                }
                _ => return error(item.span, "this cannot be declared here"),
            }
        }
        Ok(())
    }
}
