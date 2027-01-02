//! Statements in processes, functions and procedures.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{Case, Expr, LoopScheme, Stmt, StmtKind};
use super::{Parser, Result};

impl Parser<'_> {
    /// All statements up to a word that ends them.
    pub(super) fn statements(&mut self) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        while !self.is_one_of(&[kw::END, kw::ELSE, kw::ELSIF, kw::WHEN]) {
            out.push(self.nested(Self::statement)?);
        }
        Ok(out)
    }

    fn statement(&mut self) -> Result<Stmt> {
        let start = self.span();
        let label = self.label();
        let kind = match self.kind() {
            TokenKind::Keyword(kw::IF) => self.if_statement(label)?,
            TokenKind::Keyword(kw::CASE) => self.case_statement(label)?,
            TokenKind::Keyword(kw::FOR | kw::WHILE | kw::LOOP) => self.loop_statement(label)?,
            TokenKind::Keyword(kw::WITH) => return self.selected(start),
            TokenKind::Keyword(kw::NULL) => {
                self.advance();
                self.expect_punct(";")?;
                StmtKind::Null
            }
            TokenKind::Keyword(kw::ASSERT | kw::REPORT) => self.assertion()?,
            TokenKind::Keyword(kw::EXIT | kw::NEXT) => self.jump()?,
            TokenKind::Keyword(kw::RETURN) => {
                self.advance();
                let value = if self.is_punct(0, ";") { None } else { Some(self.expression()?) };
                self.expect_punct(";")?;
                StmtKind::Return(value)
            }
            TokenKind::Keyword(kw::WAIT) => {
                self.advance();
                let forever = self.is_punct(0, ";");
                let condition = if forever {
                    None
                } else {
                    self.expect_keyword(kw::UNTIL)?;
                    Some(self.expression()?)
                };
                self.expect_punct(";")?;
                StmtKind::Wait(condition)
            }
            _ => return self.assignment_or_call(start),
        };
        Ok(Stmt { kind, span: self.span_from(start) })
    }

    /// `assert` and `report` have no effect on hardware.
    pub(super) fn assertion(&mut self) -> Result<StmtKind> {
        if self.take_keyword(kw::ASSERT) {
            self.expression()?;
        }
        if self.take_keyword(kw::REPORT) {
            self.expression()?;
        }
        if self.take_keyword(kw::SEVERITY) {
            self.expression()?;
        }
        self.expect_punct(";")?;
        Ok(StmtKind::Null)
    }

    fn if_statement(&mut self, label: Option<Symbol>) -> Result<StmtKind> {
        let mut arms = Vec::new();
        self.advance();
        loop {
            let condition = self.expression()?;
            self.expect_keyword(kw::THEN)?;
            arms.push((condition, self.statements()?));
            if !self.take_keyword(kw::ELSIF) {
                break;
            }
        }
        let otherwise = if self.take_keyword(kw::ELSE) { Some(self.statements()?) } else { None };
        self.expect_keyword(kw::END)?;
        self.expect_keyword(kw::IF)?;
        self.end_of(None, label)?;
        Ok(StmtKind::If { arms, otherwise })
    }

    fn case_statement(&mut self, label: Option<Symbol>) -> Result<StmtKind> {
        self.advance();
        let matching = self.take_question();
        let subject = self.expression()?;
        self.expect_keyword(kw::IS)?;
        let mut arms = Vec::new();
        while self.take_keyword(kw::WHEN) {
            let choices = self.choices()?;
            self.expect_punct("=>")?;
            arms.push((choices, self.statements()?));
        }
        self.expect_keyword(kw::END)?;
        self.expect_keyword(kw::CASE)?;
        if matching && !self.take_question() {
            return self.unexpected("`?`");
        }
        self.end_of(None, label)?;
        Ok(StmtKind::Case(Case { subject, arms, matching }))
    }

    /// The `?` of `case?` and `select?`.
    pub(super) fn take_question(&mut self) -> bool {
        self.take_punct("?")
    }

    fn loop_statement(&mut self, label: Option<Symbol>) -> Result<StmtKind> {
        let scheme = if self.take_keyword(kw::FOR) {
            let name = self.expect_name()?;
            self.expect_keyword(kw::IN)?;
            LoopScheme::For(name, self.choice()?)
        } else if self.take_keyword(kw::WHILE) {
            LoopScheme::While(self.expression()?)
        } else {
            LoopScheme::Forever
        };
        self.expect_keyword(kw::LOOP)?;
        let body = self.statements()?;
        self.expect_keyword(kw::END)?;
        self.expect_keyword(kw::LOOP)?;
        self.end_of(None, label)?;
        Ok(StmtKind::Loop { label, scheme, body })
    }

    fn jump(&mut self) -> Result<StmtKind> {
        let exit = self.is_keyword(kw::EXIT);
        self.advance();
        let label = self.take_name();
        let condition = if self.take_keyword(kw::WHEN) { Some(self.expression()?) } else { None };
        self.expect_punct(";")?;
        Ok(StmtKind::Jump { exit, label, condition })
    }

    pub(super) fn assignment_or_call(&mut self, start: Span) -> Result<Stmt> {
        let target = self.target()?;
        if Self::is_call(&target.kind) && self.take_punct(";") {
            return Ok(Stmt { kind: StmtKind::Call(target), span: self.span_from(start) });
        }
        let signal = self.assignment_sign()?;
        self.conditional(Rc::new(target), signal, start)
    }

    fn target(&mut self) -> Result<Expr> {
        if self.is_punct(0, "(") {
            return self.fail("an aggregate cannot be assigned yet");
        }
        self.name()
    }

    /// Whether it is `<=`.
    fn assignment_sign(&mut self) -> Result<bool> {
        let signal = self.take_punct("<=");
        if !signal && !self.take_punct(":=") {
            return self.unexpected("`<=` or `:=`");
        }
        if !self.take_keyword(kw::TRANSPORT) {
            self.take_keyword(kw::INERTIAL);
        }
        if self.is_one_of(&[kw::FORCE, kw::RELEASE, kw::GUARDED, kw::REJECT]) {
            return self.unsupported();
        }
        Ok(signal)
    }

    /// The right side: values with conditions, as in `a when b else c`.
    fn conditional(&mut self, target: Rc<Expr>, signal: bool, start: Span) -> Result<Stmt> {
        let mut arms = Vec::new();
        let otherwise = loop {
            let value = self.assigned_value(&target, signal)?;
            if !self.take_keyword(kw::WHEN) {
                break Some(value);
            }
            let condition = self.expression()?;
            arms.push((condition, vec![value]));
            if !self.take_keyword(kw::ELSE) {
                break None;
            }
        };
        self.expect_punct(";")?;
        match otherwise {
            Some(only) if arms.is_empty() => Ok(only),
            otherwise => {
                let otherwise = otherwise.map(|last| vec![last]);
                Ok(Stmt { kind: StmtKind::If { arms, otherwise }, span: self.span_from(start) })
            }
        }
    }

    fn assigned_value(&mut self, target: &Rc<Expr>, signal: bool) -> Result<Stmt> {
        let start = self.span();
        if signal && self.take_keyword(kw::UNAFFECTED) {
            return Ok(Stmt { kind: StmtKind::Null, span: start });
        }
        let value = self.expression()?;
        let span = target.span.to(value.span);
        if self.take_keyword(kw::AFTER) {
            self.skip_delay();
            if self.is_punct(0, ",") {
                return self.fail("only one value can be assigned");
            }
        }
        Ok(Stmt { kind: StmtKind::Assign { target: target.clone(), value, signal }, span })
    }

    /// Delays have no effect on hardware.
    fn skip_delay(&mut self) {
        while !matches!(
            self.kind(),
            TokenKind::End | TokenKind::Punct("," | ";") | TokenKind::Keyword(kw::WHEN | kw::ELSE)
        ) {
            self.advance();
        }
    }

    /// `with subject select target <= a when x, b when others;`
    pub(super) fn selected(&mut self, start: Span) -> Result<Stmt> {
        self.expect_keyword(kw::WITH)?;
        let subject = self.expression()?;
        self.expect_keyword(kw::SELECT)?;
        let matching = self.take_question();
        let target = Rc::new(self.target()?);
        let signal = self.assignment_sign()?;
        let arms = self.list(",", |parser| {
            let value = parser.assigned_value(&target, signal)?;
            parser.expect_keyword(kw::WHEN)?;
            Ok((parser.choices()?, vec![value]))
        })?;
        self.expect_punct(";")?;
        let kind = StmtKind::Case(Case { subject, arms, matching });
        Ok(Stmt { kind, span: self.span_from(start) })
    }
}
