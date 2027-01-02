//! Statements that leave a loop or a function early.
//!
//! Whether that happened is kept in flags. What follows such a statement runs as if it stood in a
//! branch for when no flag is set.

use ferrite_base::{Span, Symbol};
use ferrite_ir::Value;

use super::mask::Mask;
use super::process::{Layer, State};
use super::types::{Bounds, Type};
use super::{Elaborator, ObjectClass, Result, ScopeId, Variable, VariableId, error};
use crate::syntax::tree::{Expr, LoopScheme, Stmt};

/// Iterations of all loops and calls that one process or constant takes.
const MAX_STEPS: u32 = 1 << 20;

/// A function or procedure that runs.
pub(super) struct Frame {
    /// The flag that tells whether it has returned.
    pub(super) done: VariableId,
    /// What it returns.
    pub(super) ty: Option<Type>,
    pub(super) result: Option<(VariableId, Type)>,
    /// Number of loops that ran before.
    pub(super) jumps: usize,
}

/// The flags of a loop that runs.
pub(super) struct Jump {
    label: Option<Symbol>,
    exit: VariableId,
    next: VariableId,
}

impl<'a> Elaborator<'a> {
    /// A variable that lives until the end of a call or loop.
    pub(super) fn temporary(&mut self, ty: Type, total: u32, span: Span) -> VariableId {
        self.variables.push(Variable {
            name: String::new(),
            span,
            ty,
            total,
            class: ObjectClass::Temporary,
            mode: None,
            wire: None,
            drives: Vec::new(),
            initial: None,
            read: false,
        });
        self.variables.len() - 1
    }

    /// A flag that is not set.
    pub(super) fn flag(&mut self, span: Span) -> VariableId {
        let flag = self.temporary(self.standard.boolean.clone(), 1, span);
        self.set_flag(flag, false);
        flag
    }

    fn set_flag(&mut self, flag: VariableId, value: bool) {
        let value = self.out.graph.number(1, u64::from(value));
        self.start(flag, value);
    }

    /// Gives all bits of a temporary variable a value.
    pub(super) fn start(&mut self, id: VariableId, value: Value) {
        self.set(id, State { value, may: Mask::All, must: Mask::All });
    }

    pub(super) fn count_step(&mut self, span: Span) -> Result<()> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return error(span, "this does not end, or takes too many steps");
        }
        Ok(())
    }

    /// Whether the running function or a loop in it has been left.
    fn left(&mut self) -> Value {
        let (mut flags, first) = match self.frames.last() {
            Some(frame) => (vec![frame.done], frame.jumps),
            None => (Vec::new(), 0),
        };
        flags.extend(self.jumps[first..].iter().flat_map(|jump| [jump.exit, jump.next]));
        let mut left = self.out.graph.number(1, 0);
        for flag in flags {
            let value = self.read_variable(flag);
            left = self.out.graph.or(left, value);
        }
        left
    }

    pub(super) fn statements(&mut self, list: &'a [Stmt], scope: ScopeId) -> Result<()> {
        for (at, stmt) in list.iter().enumerate() {
            self.execute(stmt, scope)?;
            let left = self.left();
            if self.out.graph.constant_of(left).is_some_and(ferrite_ir::Bits::is_zero) {
                continue;
            }
            let goes_on = self.out.graph.not(left);
            return self.when(goes_on, |this| this.statements(&list[at + 1..], scope));
        }
        Ok(())
    }

    /// Runs `f` in a branch for when a bit is 1.
    pub(super) fn when(
        &mut self,
        condition: Value,
        f: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        match self.out.graph.constant_of(condition).map(|bits| bits.get(0)) {
            Some(Some(true)) => f(self),
            Some(_) => Ok(()),
            None => {
                let layer = self.run_branch(f)?;
                self.join(&[(condition, layer)], Some(&Layer::default()), false);
                Ok(())
            }
        }
    }

    pub(super) fn run_loop(
        &mut self,
        label: Option<Symbol>,
        scheme: &'a LoopScheme,
        body: &'a [Stmt],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let (exit, next) = (self.flag(span), self.flag(span));
        self.jumps.push(Jump { label, exit, next });
        let result = match scheme {
            LoopScheme::For(name, range) => {
                let (bounds, ty) = self.range(range, scope)?;
                self.count_up(*name, bounds, &ty, body, scope, span)
            }
            LoopScheme::While(condition) => self.repeat_while(Some(condition), body, scope, span),
            LoopScheme::Forever => self.repeat_while(None, body, scope, span),
        };
        self.jumps.pop();
        result
    }

    fn count_up(
        &mut self,
        name: Symbol,
        bounds: Bounds,
        ty: &Type,
        body: &'a [Stmt],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let inner = self.add_scope(Some(scope), String::new());
        for number in bounds.indices() {
            let value = self.nth_value(ty, number, span)?;
            self.scopes[inner].names.insert(name, super::Entity::Value(value));
            if !self.iterate(body, inner, span)? {
                break;
            }
        }
        Ok(())
    }

    fn repeat_while(
        &mut self,
        condition: Option<&'a Expr>,
        body: &'a [Stmt],
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        loop {
            if let Some(condition) = condition {
                let value = self.condition(condition, scope)?;
                match self.out.graph.constant_of(value).map(|bits| bits.get(0)) {
                    Some(Some(true)) => {}
                    Some(_) => return Ok(()),
                    None => {
                        let message = "the number of steps of a loop must be constant";
                        return error(condition.span, message);
                    }
                }
            }
            if !self.iterate(body, scope, span)? {
                return Ok(());
            }
        }
    }

    /// Runs the body once. Returns whether the loop may go on.
    fn iterate(&mut self, body: &'a [Stmt], scope: ScopeId, span: Span) -> Result<bool> {
        self.count_step(span)?;
        if let Some(next) = self.jumps.last().map(|jump| jump.next) {
            self.set_flag(next, false);
        }
        let left = self.left();
        if self.out.graph.constant_of(left).is_some_and(ferrite_ir::Bits::is_ones) {
            return Ok(false);
        }
        let goes_on = self.out.graph.not(left);
        self.when(goes_on, |this| this.statements(body, scope))?;
        Ok(true)
    }

    /// `exit` and `next`.
    pub(super) fn jump(
        &mut self,
        exit: bool,
        label: Option<Symbol>,
        condition: Option<&Expr>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let first = self.frames.last().map_or(0, |frame| frame.jumps);
        let running = self.jumps[first..].iter().rev();
        let found = running.into_iter().find(|jump| label.is_none() || jump.label == label);
        let Some(flag) = found.map(|jump| if exit { jump.exit } else { jump.next }) else {
            return error(span, "there is no such loop around this");
        };
        let condition = match condition {
            Some(condition) => self.condition(condition, scope)?,
            None => self.out.graph.number(1, 1),
        };
        self.when(condition, |this| {
            this.set_flag(flag, true);
            Ok(())
        })
    }

    pub(super) fn return_from(
        &mut self,
        value: Option<&Expr>,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let Some(frame) = self.frames.last() else {
            return error(span, "only functions and procedures can return");
        };
        let (done, ty, result) = (frame.done, frame.ty.clone(), frame.result.clone());
        match (value, ty) {
            (None, None) => {}
            (Some(expr), Some(ty)) => {
                // All values of an array without bounds must have the same length.
                let wanted = result.as_ref().map_or(&ty, |(_, ty)| ty);
                let value = self.eval_as(expr, scope, wanted)?;
                let variable = if let Some((variable, _)) = result {
                    variable
                } else {
                    let total = self.width_of(&value.ty, span)?;
                    let variable = self.temporary(value.ty.clone(), total, span);
                    if let Some(frame) = self.frames.last_mut() {
                        frame.result = Some((variable, value.ty));
                    }
                    variable
                };
                self.start(variable, value.value);
            }
            (None, Some(_)) => return error(span, "a function must return a value"),
            (Some(_), None) => return error(span, "a procedure has no value"),
        }
        self.set_flag(done, true);
        Ok(())
    }
}
