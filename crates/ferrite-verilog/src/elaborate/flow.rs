//! Statements that leave a loop or a routine early, and loops.
//!
//! Each kind has a variable of one bit that says whether such a statement ran. What follows runs as
//! the branch of a condition on it. So a loop whose end depends on signals still has a known number
//! of steps, and the values of its variables stay known inside.

use ferrite_base::Span;
use ferrite_ir::{Bits, Value};

use super::mask::Mask;
use super::process::{Layer, State};
use super::types::Type;
use super::{Elaborator, Result, ScopeId, Variable, VariableId, error};
use crate::syntax::tree::{Expr, Stmt};

/// Iterations of all loops that one procedure or assignment runs.
const MAX_ITERATIONS: u32 = 1 << 20;
/// Conditions inside each other that come from leaving early.
const MAX_EXITS: u32 = 1000;

/// A way to leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exit {
    Continue,
    Break,
    Return,
}

/// What is known about whether the statements that follow run.
enum Running {
    Yes,
    No,
    /// If this bit is 1.
    If(Value),
}

impl<'a> Elaborator<'a> {
    fn exit_variable(&mut self, exit: Exit) -> VariableId {
        if let Some(variable) = self.exits[exit as usize] {
            return variable;
        }
        let name = ["$continue", "$break", "$return"][exit as usize].to_owned();
        let mut variable = Variable::new(name, Span::default(), Type::word(1, false).into());
        variable.temporary = true;
        self.variables.push(variable);
        let id = self.variables.len() - 1;
        self.exits[exit as usize] = Some(id);
        id
    }

    fn set_exit(&mut self, exit: Exit, left: bool) {
        let variable = self.exit_variable(exit);
        let value = self.out.graph.number(1, left.into());
        self.set(variable, true, State { value, may: Mask::All, must: Mask::All });
    }

    /// Whether a statement of this kind ran, if there was one.
    fn exit_value(&self, exit: Exit) -> Option<Value> {
        let variable = self.exits[exit as usize]?;
        self.layers.iter().rev().find_map(|layer| layer.blocking.get(&variable)).map(|s| s.value)
    }

    pub(super) fn clear_exit(&mut self, exit: Exit) {
        if self.exit_value(exit).is_some() {
            self.set_exit(exit, false);
        }
    }

    pub(super) fn leave(&mut self, exit: Exit, span: Span) -> Result<()> {
        if exit != Exit::Return && self.loops == 0 {
            return error(span, "this belongs into a loop");
        }
        self.set_exit(exit, true);
        Ok(())
    }

    fn running(&mut self, exits: &[Exit]) -> Running {
        let mut left = None;
        for &exit in exits {
            if let Some(value) = self.exit_value(exit) {
                left = Some(left.map_or(value, |before| self.out.graph.or(before, value)));
            }
        }
        let Some(left) = left else { return Running::Yes };
        match self.out.graph.constant_of(left).map(Bits::is_zero) {
            Some(true) => Running::Yes,
            Some(false) => Running::No,
            None => Running::If(self.out.graph.not(left)),
        }
    }

    /// Runs `f` as the branch of a condition under which nothing left yet.
    fn guarded(
        &mut self,
        condition: Value,
        span: Span,
        f: &mut dyn FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        if self.guards >= MAX_EXITS {
            return error(span, "too many statements that leave early follow each other");
        }
        self.guards += 1;
        self.layers.push(Layer::default());
        for exit in [Exit::Continue, Exit::Break, Exit::Return] {
            self.clear_exit(exit);
        }
        let result = f(self);
        self.guards -= 1;
        let arms = [(condition, self.layers.pop().unwrap_or_default())];
        result?;
        for blocking in [true, false] {
            self.join(&arms, Some(&Layer::default()), false, blocking);
        }
        Ok(())
    }

    /// Runs statements one after the other, as long as none of them leaves.
    pub(super) fn sequence(&mut self, body: &'a [Stmt], scope: ScopeId) -> Result<()> {
        for (at, stmt) in body.iter().enumerate() {
            self.execute(stmt, scope)?;
            let rest = &body[at + 1..];
            if rest.is_empty() {
                break;
            }
            match self.running(&[Exit::Continue, Exit::Break, Exit::Return]) {
                Running::Yes => {}
                Running::No => break,
                Running::If(condition) => {
                    return self
                        .guarded(condition, stmt.span, &mut |this| this.sequence(rest, scope));
                }
            }
        }
        Ok(())
    }

    /// Repeats `body` while `next` says so. That gets whether it is the first time.
    pub(super) fn run_loop(
        &mut self,
        span: Span,
        next: &mut dyn FnMut(&mut Self, bool) -> Result<bool>,
        body: &mut dyn FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        self.loops += 1;
        let result = self.iterate(span, true, next, body);
        self.loops -= 1;
        self.clear_exit(Exit::Break);
        result
    }

    fn iterate(
        &mut self,
        span: Span,
        mut first: bool,
        next: &mut dyn FnMut(&mut Self, bool) -> Result<bool>,
        body: &mut dyn FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        while next(self, first)? {
            self.iterations += 1;
            if self.iterations > MAX_ITERATIONS {
                return error(span, "this loop does not end, or has too many steps");
            }
            first = false;
            body(self)?;
            self.clear_exit(Exit::Continue);
            match self.running(&[Exit::Break, Exit::Return]) {
                Running::Yes => {}
                Running::No => break,
                Running::If(condition) => {
                    return self.guarded(condition, span, &mut |this| {
                        this.iterate(span, false, &mut *next, &mut *body)
                    });
                }
            }
        }
        Ok(())
    }

    /// Whether the condition of a loop holds.
    pub(super) fn holds(&mut self, condition: &Expr, scope: ScopeId) -> Result<bool> {
        let value = self.condition(condition, scope)?;
        match self.out.graph.constant_of(value).map(Bits::to_u64) {
            Some(value) => Ok(value == Some(1)),
            None => error(condition.span, "the number of steps of a loop must be constant"),
        }
    }

    /// Runs a body for every index in the dimensions that are left.
    pub(super) fn for_each_index(
        &mut self,
        dimensions: &[(i64, i64, Option<VariableId>)],
        body: &'a Stmt,
        scope: ScopeId,
    ) -> Result<()> {
        let Some((&(left, right, variable), rest)) = dimensions.split_first() else {
            return self.execute(body, scope);
        };
        let Some(variable) = variable else { return self.for_each_index(rest, body, scope) };
        let step = if left <= right { 1 } else { -1 };
        let mut index = left;
        self.run_loop(
            body.span,
            &mut |this, first| {
                index += if first { 0 } else { step };
                let value = this.out.graph.constant(Bits::from_i64(32, index));
                this.set(variable, true, State { value, may: Mask::All, must: Mask::All });
                Ok((index - right) * step <= 0)
            },
            &mut |this| this.for_each_index(rest, body, scope),
        )
    }
}
