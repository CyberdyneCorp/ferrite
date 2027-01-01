//! Statements, run one after the other.

use ferrite_base::Span;
use ferrite_ir::Bits;

use super::branch::Hits;
use super::{Elaborator, Result, ScopeId, error};
use crate::syntax::tree::{Expr, Item, ItemKind, Stmt, StmtKind};

/// Iterations of all loops that one procedure or assignment runs.
const MAX_ITERATIONS: u32 = 1 << 20;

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
                body.iter().try_for_each(|stmt| self.execute(stmt, scope))
            }
            StmtKind::Assign { target, value, blocking } => {
                let width = self.target_width(target, scope)?;
                let value = self.sized(value, scope, width)?;
                self.assign(target, value, *blocking, scope)
            }
            StmtKind::If { condition, then, otherwise } => {
                let condition = self.condition(condition, scope)?;
                let hits = Hits { conditions: vec![condition], parallel: false, complete: false };
                self.branch(&hits, &[&**then], otherwise.as_deref(), scope)
            }
            StmtKind::Case(case) => self.case(case, scope),
            StmtKind::For { init, condition, step, body } => {
                self.execute(init, scope)?;
                while self.loop_goes_on(condition, scope)? {
                    self.execute(body, scope)?;
                    self.execute(step, scope)?;
                }
                Ok(())
            }
            StmtKind::While { condition, body } => {
                while self.loop_goes_on(condition, scope)? {
                    self.execute(body, scope)?;
                }
                Ok(())
            }
            StmtKind::Repeat { count, body } => {
                for _ in 0..self.integer(count, scope)? {
                    self.count_iteration(count.span)?;
                    self.execute(body, scope)?;
                }
                Ok(())
            }
            StmtKind::Call { task, arguments } => {
                self.call_task(*task, arguments, scope, stmt.span)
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

    fn count_iteration(&mut self, span: Span) -> Result<()> {
        self.iterations += 1;
        if self.iterations > MAX_ITERATIONS {
            return error(span, "this loop does not end, or has too many steps");
        }
        Ok(())
    }

    fn loop_goes_on(&mut self, condition: &Expr, scope: ScopeId) -> Result<bool> {
        self.count_iteration(condition.span)?;
        let value = self.condition(condition, scope)?;
        match self.out.graph.constant_of(value).map(Bits::to_u64) {
            Some(value) => Ok(value == Some(1)),
            None => error(condition.span, "the number of steps of a loop must be constant"),
        }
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
                    if let Some(name) = declaration.names.iter().find(|name| name.value.is_some()) {
                        return error(name.span, "a variable here cannot have an initial value");
                    }
                    self.declare_variables(declaration, scope)?;
                }
                _ => return error(item.span, "this cannot be declared here"),
            }
        }
        Ok(())
    }
}
