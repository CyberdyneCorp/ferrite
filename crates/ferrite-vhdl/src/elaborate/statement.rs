//! Statements, run one after the other.

use ferrite_base::Span;

use super::branch::Hits;
use super::name::Denoted;
use super::{Elaborator, ObjectClass, Result, ScopeId, error};
use crate::syntax::tree::{Expr, ExprKind, Mode, Stmt, StmtKind};

impl<'a> Elaborator<'a> {
    pub(super) fn execute(&mut self, stmt: &'a Stmt, scope: ScopeId) -> Result<()> {
        self.nested(stmt.span, |this| this.execute_kind(stmt, scope))
    }

    fn execute_kind(&mut self, stmt: &'a Stmt, scope: ScopeId) -> Result<()> {
        match &stmt.kind {
            StmtKind::Null => Ok(()),
            StmtKind::Assign { target, value, signal } => {
                self.assign(target, value, *signal, scope, stmt.span)
            }
            StmtKind::If { arms, otherwise } => {
                self.if_statement(arms, otherwise.as_deref(), scope)
            }
            StmtKind::Case(case) => self.case(case, scope, stmt.span),
            StmtKind::Loop { label, scheme, body } => {
                self.run_loop(*label, scheme, body, scope, stmt.span)
            }
            StmtKind::Jump { exit, label, condition } => {
                self.jump(*exit, *label, condition.as_ref(), scope, stmt.span)
            }
            StmtKind::Return(value) => self.return_from(value.as_ref(), scope, stmt.span),
            StmtKind::Call(call) => self.call_procedure(call, scope),
            StmtKind::Wait(_) => {
                error(stmt.span, "`wait` is only supported for a clock at the start of a process")
            }
        }
    }

    fn if_statement(
        &mut self,
        arms: &'a [(Expr, Vec<Stmt>)],
        otherwise: Option<&'a [Stmt]>,
        scope: ScopeId,
    ) -> Result<()> {
        let mut hits = Hits { conditions: Vec::new(), parallel: false, complete: false };
        let mut bodies: Vec<&'a [Stmt]> = Vec::new();
        for (condition, body) in arms {
            let value = self.condition(condition, scope)?;
            let known = self.out.graph.constant_of(value).map(|bits| bits.get(0));
            if known.is_some_and(|bit| bit != Some(true)) {
                continue;
            }
            hits.conditions.push(value);
            bodies.push(body);
            // Later conditions may have indices that do not exist.
            if known.is_some() {
                break;
            }
        }
        self.branch(&hits, &bodies, otherwise, scope)
    }

    fn assign(
        &mut self,
        target: &Expr,
        value: &Expr,
        signal: bool,
        scope: ScopeId,
        span: Span,
    ) -> Result<()> {
        let place = self.target(target, scope)?;
        let info = &self.variables[place.root];
        if signal != (info.class == ObjectClass::Signal) {
            let message = if signal {
                "this is a variable, which takes `:=`"
            } else {
                "this is a signal, which takes `<=`"
            };
            return error(target.span, message);
        }
        if info.mode == Some(Mode::In) {
            return error(target.span, format!("the input `{}` cannot be assigned", info.name));
        }
        let function = self.frames.last().is_some_and(|frame| frame.ty.is_some());
        if function && info.class != ObjectClass::Temporary {
            return error(target.span, "a function may only assign its own variables");
        }
        let value = self.eval(value, scope, Some(&place.ty))?;
        let value = self.fit(value, &place.ty, span)?;
        self.assign_place(&place, value.value);
        Ok(())
    }

    fn call_procedure(&mut self, call: &Expr, scope: ScopeId) -> Result<()> {
        let (name, arguments) = match &call.kind {
            ExprKind::Apply(name, arguments) => (&**name, &arguments[..]),
            _ => (call, &[][..]),
        };
        let Denoted::Overloads(list) = self.denote(name, scope, None)? else {
            return error(call.span, "this is not a procedure");
        };
        match self.call(&list, arguments, scope, None, call.span)? {
            None => Ok(()),
            Some(_) => error(call.span, "the value of a function must be used"),
        }
    }
}
