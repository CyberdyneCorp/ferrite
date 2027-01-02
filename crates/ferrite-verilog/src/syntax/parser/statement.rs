//! Statements.

use ferrite_base::{Diagnostic, Span};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{Case, CaseKind, Edge, Expr, ExprKind, Item, Sensitivity, Stmt, StmtKind};
use super::{Parser, Result};

impl Parser<'_> {
    fn stmt(&self, start: Span, kind: StmtKind) -> Stmt {
        Stmt { kind, span: start.to(self.last_span()) }
    }

    pub(super) fn statement(&mut self) -> Result<Stmt> {
        self.nested(Self::statement_inner)
    }

    fn statement_inner(&mut self) -> Result<Stmt> {
        let attributes = self.attributes()?;
        let start = self.span();
        self.skip_delay()?;
        let kind = match self.kind() {
            TokenKind::Punct(_) if self.take_punct(";") => StmtKind::Empty,
            TokenKind::Keyword(kw::BEGIN) => self.block()?,
            TokenKind::Keyword(kw::IF) => self.if_statement()?,
            TokenKind::Keyword(kw::CASE | kw::CASEZ | kw::CASEX) => {
                self.case(attributes.full_case, attributes.parallel_case)?
            }
            TokenKind::Keyword(kw::FOR) => self.for_loop()?,
            TokenKind::Keyword(kw::WHILE) => {
                self.advance();
                let condition = self.parenthesized()?;
                StmtKind::While { condition, body: Box::new(self.statement()?) }
            }
            TokenKind::Keyword(kw::REPEAT) => {
                self.advance();
                let count = self.parenthesized()?;
                StmtKind::Repeat { count, body: Box::new(self.statement()?) }
            }
            TokenKind::System(task) => {
                self.advance();
                self.skip_arguments()?;
                self.expect_punct(";")?;
                StmtKind::SystemCall { task }
            }
            TokenKind::Keyword(keyword) => {
                let name = self.names.name(keyword);
                let message = format!("`{name}` is not supported here for synthesis");
                return Err(Diagnostic::error(start, message));
            }
            TokenKind::Punct(_) if self.is_punct(0, "@") || self.is_punct(0, "->") => {
                let message = "events inside a procedure are not supported for synthesis";
                return Err(Diagnostic::error(start, message));
            }
            _ => self.assignment_or_call()?,
        };
        Ok(self.stmt(start, kind))
    }

    /// Skips the arguments of a system task, which has no effect on hardware.
    fn skip_arguments(&mut self) -> Result<()> {
        if !self.take_punct("(") {
            return Ok(());
        }
        let mut depth = 1;
        while depth > 0 {
            if self.is_punct(0, "(") {
                depth += 1;
            } else if self.is_punct(0, ")") {
                depth -= 1;
            } else if matches!(self.kind(), TokenKind::End) {
                return self.unexpected("`)`");
            }
            self.advance();
        }
        Ok(())
    }

    pub(super) fn parenthesized(&mut self) -> Result<Expr> {
        self.expect_punct("(")?;
        let expr = self.expression()?;
        self.expect_punct(")")?;
        Ok(expr)
    }

    fn block(&mut self) -> Result<StmtKind> {
        self.advance();
        let name = if self.take_punct(":") { Some(self.expect_name()?) } else { None };
        let items = self.local_declarations()?;
        let mut body = Vec::new();
        while !self.take_keyword(kw::END) {
            body.push(self.statement()?);
        }
        Ok(StmtKind::Block { name, items, body })
    }

    /// Declarations at the start of a block, a function or a task.
    pub(super) fn local_declarations(&mut self) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        loop {
            match self.kind() {
                TokenKind::Keyword(
                    kw::REG
                    | kw::INTEGER
                    | kw::TIME
                    | kw::INPUT
                    | kw::OUTPUT
                    | kw::INOUT
                    | kw::REAL
                    | kw::REALTIME
                    | kw::EVENT,
                ) => items.push(self.declaration()?),
                TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM) => {
                    self.parameter_item(&mut items)?;
                }
                _ => return Ok(items),
            }
        }
    }

    fn if_statement(&mut self) -> Result<StmtKind> {
        self.advance();
        let condition = self.parenthesized()?;
        let then = Box::new(self.statement()?);
        let otherwise =
            if self.take_keyword(kw::ELSE) { Some(Box::new(self.statement()?)) } else { None };
        Ok(StmtKind::If { condition, then, otherwise })
    }

    fn case(&mut self, full: bool, parallel: bool) -> Result<StmtKind> {
        let kind = match self.kind() {
            TokenKind::Keyword(kw::CASEZ) => CaseKind::Z,
            TokenKind::Keyword(kw::CASEX) => CaseKind::X,
            _ => CaseKind::Plain,
        };
        self.advance();
        let subject = self.parenthesized()?;
        let mut arms = Vec::new();
        while !self.take_keyword(kw::ENDCASE) {
            let patterns = self.case_patterns()?;
            arms.push((patterns, self.statement()?));
        }
        Ok(StmtKind::Case(Box::new(Case { kind, subject, arms, full, parallel })))
    }

    /// The patterns before a colon, none for the default.
    pub(super) fn case_patterns(&mut self) -> Result<Vec<Expr>> {
        if self.take_keyword(kw::DEFAULT) {
            self.take_punct(":");
            return Ok(Vec::new());
        }
        let patterns = self.list(Self::expression)?;
        self.expect_punct(":")?;
        Ok(patterns)
    }

    fn for_loop(&mut self) -> Result<StmtKind> {
        self.advance();
        self.expect_punct("(")?;
        let init = Box::new(self.loop_assignment()?);
        self.expect_punct(";")?;
        let condition = self.expression()?;
        self.expect_punct(";")?;
        let step = Box::new(self.loop_assignment()?);
        self.expect_punct(")")?;
        let body = Box::new(self.statement()?);
        Ok(StmtKind::For { init, condition, step, body })
    }

    fn loop_assignment(&mut self) -> Result<Stmt> {
        let start = self.span();
        let target = self.target()?;
        self.expect_punct("=")?;
        let value = self.expression()?;
        Ok(self.stmt(start, StmtKind::Assign { target, value, blocking: true }))
    }

    fn assignment_or_call(&mut self) -> Result<StmtKind> {
        let call = self.is_punct(1, "(") || self.is_punct(1, ";");
        if let TokenKind::Name(task) = self.kind()
            && call
        {
            self.advance();
            let arguments = self.task_arguments()?;
            return Ok(StmtKind::Call { task, arguments });
        }
        let target = self.target()?;
        let blocking = self.take_punct("=");
        if !blocking {
            self.expect_punct("<=")?;
        }
        self.skip_delay()?;
        let value = self.expression()?;
        self.expect_punct(";")?;
        Ok(StmtKind::Assign { target, value, blocking })
    }

    fn task_arguments(&mut self) -> Result<Vec<Expr>> {
        let mut arguments = Vec::new();
        if self.take_punct("(") && !self.take_punct(")") {
            arguments = self.list(Self::expression)?;
            self.expect_punct(")")?;
        }
        self.expect_punct(";")?;
        Ok(arguments)
    }

    /// What follows `always`.
    pub(super) fn sensitivity(&mut self) -> Result<Sensitivity> {
        if !self.take_punct("@") {
            let message = "`always` needs a list of signals to be synthesized";
            return Err(Diagnostic::error(self.span(), message));
        }
        if self.take_punct("*") {
            return Ok(Sensitivity::Any);
        }
        self.expect_punct("(")?;
        if self.take_punct("*") {
            self.expect_punct(")")?;
            return Ok(Sensitivity::Any);
        }
        let start = self.span();
        let (mut edges, mut levels) = (Vec::new(), false);
        loop {
            let edge = match self.kind() {
                TokenKind::Keyword(kw::POSEDGE) => Some(Edge::Rising),
                TokenKind::Keyword(kw::NEGEDGE) => Some(Edge::Falling),
                _ => None,
            };
            if edge.is_some() {
                self.advance();
            }
            let signal = self.expression()?;
            match edge {
                Some(edge) => edges.push((edge, signal)),
                None => levels = true,
            }
            if !self.take_punct(",") && !self.take_keyword(kw::OR) {
                break;
            }
        }
        self.expect_punct(")")?;
        if levels && !edges.is_empty() {
            let message = "a list with and without edges cannot be synthesized";
            return Err(Diagnostic::error(start, message));
        }
        Ok(if levels { Sensitivity::Any } else { Sensitivity::Edges(edges) })
    }
}

/// Whether an expression may stand on the left side.
pub(super) fn is_target(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Name(_) | ExprKind::Member(..) => true,
        ExprKind::Index(base, _) => is_target(base),
        ExprKind::Range(parts) | ExprKind::Part { parts, .. } => is_target(&parts[0]),
        ExprKind::Concat(list) => list.iter().all(is_target),
        _ => false,
    }
}
