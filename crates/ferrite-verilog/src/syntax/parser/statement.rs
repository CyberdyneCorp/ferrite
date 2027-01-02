//! Statements.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Binary, Case, CaseKind, Connection, Declaration, Edge, Expr, ExprKind, Item, ItemKind,
    Sensitivity, Stmt, StmtKind,
};
use super::{Parser, Result};

/// Assignments with an operator.
const ASSIGNMENTS: &[(&str, Binary)] = &[
    ("+=", Binary::Add),
    ("-=", Binary::Sub),
    ("*=", Binary::Mul),
    ("/=", Binary::Div),
    ("%=", Binary::Rem),
    ("&=", Binary::And),
    ("|=", Binary::Or),
    ("^=", Binary::Xor),
    ("<<=", Binary::ShiftLeft),
    (">>=", Binary::ShiftRight),
    ("<<<=", Binary::ShiftLeft),
    (">>>=", Binary::ShiftRightSigned),
];

/// What `unique` and `priority` promise.
#[derive(Clone, Copy, Default)]
struct Promise {
    /// One branch is always taken.
    full: bool,
    /// At most one condition holds.
    parallel: bool,
}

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
        let label = if self.is_punct(1, ":") { self.take_name() } else { None };
        if label.is_some() {
            self.advance();
        }
        let promise = self.promise();
        let kind = match self.kind() {
            TokenKind::Punct(_) if self.take_punct(";") => StmtKind::Empty,
            TokenKind::Keyword(kw::BEGIN) => self.block(label)?,
            TokenKind::Keyword(kw::IF) => self.if_statement(promise.full)?,
            TokenKind::Keyword(kw::CASE | kw::CASEZ | kw::CASEX) => self.case(
                attributes.full_case || promise.full,
                attributes.parallel_case || promise.parallel,
            )?,
            TokenKind::Keyword(kw::ASSERT | kw::ASSUME | kw::COVER | kw::RESTRICT) => {
                self.skip_assertion()?;
                StmtKind::Empty
            }
            TokenKind::Keyword(
                kw::RETURN | kw::BREAK | kw::CONTINUE | kw::DO | kw::FOREACH | kw::VOID,
            ) => self.system_statement()?,
            TokenKind::Keyword(kw::FOR) => self.for_loop()?,
            TokenKind::Keyword(kw::WHILE) => {
                self.advance();
                let condition = self.parenthesized()?;
                StmtKind::While { condition, body: Box::new(self.statement()?), last: false }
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

    fn promise(&mut self) -> Promise {
        let promise = match self.kind() {
            TokenKind::Keyword(kw::UNIQUE) => Promise { full: true, parallel: true },
            TokenKind::Keyword(kw::UNIQUE0) => Promise { full: false, parallel: true },
            TokenKind::Keyword(kw::PRIORITY) => Promise { full: true, parallel: false },
            _ => return Promise::default(),
        };
        self.advance();
        promise
    }

    /// Statements that only SystemVerilog has.
    fn system_statement(&mut self) -> Result<StmtKind> {
        let TokenKind::Keyword(keyword) = self.kind() else {
            return self.unexpected("a statement");
        };
        self.advance();
        match keyword {
            kw::RETURN => {
                let value = if self.is_punct(0, ";") { None } else { Some(self.expression()?) };
                self.expect_punct(";")?;
                Ok(StmtKind::Return(value))
            }
            kw::BREAK | kw::CONTINUE => {
                self.expect_punct(";")?;
                Ok(if keyword == kw::BREAK { StmtKind::Break } else { StmtKind::Continue })
            }
            kw::DO => {
                let body = Box::new(self.statement()?);
                self.expect_keyword(kw::WHILE)?;
                let condition = self.parenthesized()?;
                self.expect_punct(";")?;
                Ok(StmtKind::While { condition, body, last: true })
            }
            kw::FOREACH => self.foreach(),
            _ => {
                self.expect_punct("'")?;
                let call = self.parenthesized()?;
                self.expect_punct(";")?;
                let ExprKind::Call(task, arguments) = call.kind else {
                    return Err(Diagnostic::error(call.span, "expected the call of a function"));
                };
                Ok(StmtKind::Call { task: *task, arguments, unused: true })
            }
        }
    }

    fn foreach(&mut self) -> Result<StmtKind> {
        self.expect_punct("(")?;
        let mut array = self.plain_name()?;
        while self.take_punct(".") {
            let (name, start) = (self.expect_name()?, array.span);
            array = self.expr(start, ExprKind::Member(Box::new(array), name))?;
        }
        self.expect_punct("[")?;
        let variables = self.list(|parser| {
            let span = parser.span();
            Ok(parser.take_name().map(|name| (name, span)))
        })?;
        self.expect_punct("]")?;
        self.expect_punct(")")?;
        Ok(StmtKind::Foreach { array, variables, body: Box::new(self.statement()?) })
    }

    /// Skips an assertion, which has no effect on hardware.
    pub(super) fn skip_assertion(&mut self) -> Result<()> {
        self.advance();
        self.skip_delay()?;
        for keyword in [kw::PROPERTY, kw::SEQUENCE, kw::FINAL] {
            self.take_keyword(keyword);
        }
        if !self.is_punct(0, "(") {
            return self.unexpected("`(`");
        }
        self.skip_arguments()?;
        if self.take_punct(";") {
            return Ok(());
        }
        if !self.is_keyword(kw::ELSE) {
            self.statement()?;
        }
        if self.take_keyword(kw::ELSE) {
            self.statement()?;
        }
        Ok(())
    }

    /// Skips the arguments of a system task, which has no effect on hardware.
    pub(super) fn skip_arguments(&mut self) -> Result<()> {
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

    /// The name after `:` that may follow the end of a block.
    pub(super) fn end_label(&mut self) -> Result<Option<Symbol>> {
        if self.take_punct(":") { self.expect_name().map(Some) } else { Ok(None) }
    }

    fn block(&mut self, label: Option<Symbol>) -> Result<StmtKind> {
        self.advance();
        let name = self.end_label()?.or(label);
        let items = self.local_declarations()?;
        let mut body = Vec::new();
        while !self.take_keyword(kw::END) {
            body.push(self.statement()?);
        }
        self.end_label()?;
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
                    | kw::EVENT
                    | kw::AUTOMATIC
                    | kw::STATIC
                    | kw::CONST
                    | kw::VAR,
                ) => items.push(self.declaration()?),
                _ if self.is_type() => items.push(self.declaration()?),
                TokenKind::Keyword(kw::TYPEDEF) => {
                    let start = self.span();
                    let kind = self.type_definition()?;
                    items.push(Item { kind, span: start.to(self.last_span()) });
                }
                TokenKind::Keyword(kw::IMPORT) => self.import(&mut items)?,
                TokenKind::Keyword(kw::PARAMETER | kw::LOCALPARAM) => {
                    self.parameter_item(&mut items)?;
                }
                _ => return Ok(items),
            }
        }
    }

    /// `full` promises that one of the conditions in the chain holds.
    fn if_statement(&mut self, full: bool) -> Result<StmtKind> {
        self.advance();
        let condition = self.parenthesized()?;
        let then = Box::new(self.statement()?);
        if !self.take_keyword(kw::ELSE) {
            return Ok(StmtKind::If { condition, then, otherwise: None, full });
        }
        let otherwise = if full && self.is_keyword(kw::IF) {
            let start = self.span();
            let kind = self.nested(|parser| parser.if_statement(true))?;
            self.stmt(start, kind)
        } else {
            self.statement()?
        };
        Ok(StmtKind::If { condition, then, otherwise: Some(Box::new(otherwise)), full: false })
    }

    fn case(&mut self, full: bool, parallel: bool) -> Result<StmtKind> {
        let mut kind = match self.kind() {
            TokenKind::Keyword(kw::CASEZ) => CaseKind::Z,
            TokenKind::Keyword(kw::CASEX) => CaseKind::X,
            _ => CaseKind::Plain,
        };
        self.advance();
        let subject = self.parenthesized()?;
        if kind == CaseKind::Plain && self.take_keyword(kw::INSIDE) {
            kind = CaseKind::Inside;
        }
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
        let patterns = self.list(Self::value_or_range)?;
        self.expect_punct(":")?;
        Ok(patterns)
    }

    fn for_loop(&mut self) -> Result<StmtKind> {
        self.advance();
        let start = self.span();
        self.expect_punct("(")?;
        self.take_keyword(kw::VAR);
        let (mut variables, mut init) = (None, Vec::new());
        if self.is_type() {
            let data_type = self.data_type()?;
            let names = self.list(Self::declarator)?;
            variables = Some(Declaration::variables(data_type, names));
        } else {
            init = self.list(Self::loop_assignment)?;
        }
        self.expect_punct(";")?;
        let condition = self.expression()?;
        self.expect_punct(";")?;
        let step = self.list(Self::loop_assignment)?;
        self.expect_punct(")")?;
        let body = Box::new(self.statement()?);
        let inner = StmtKind::For { init, condition, step, body };
        let Some(variables) = variables else { return Ok(inner) };
        // The loop has its own variables, as if it stood in a block that declares them.
        let inner = self.stmt(start, inner);
        let item = Item { kind: ItemKind::Declaration(variables), span: start };
        Ok(StmtKind::Block { name: None, items: vec![item], body: vec![inner] })
    }

    fn loop_assignment(&mut self) -> Result<Stmt> {
        let start = self.span();
        let kind = self.assignment()?;
        if matches!(kind, StmtKind::Assign { blocking: false, .. }) {
            return Err(Diagnostic::error(start, "a loop needs an assignment with `=`"));
        }
        Ok(self.stmt(start, kind))
    }

    /// An assignment without the semicolon.
    fn assignment(&mut self) -> Result<StmtKind> {
        let before = self.count_operator();
        let target = self.target()?;
        if let Some(op) = before {
            let value = self.counted(target.clone(), op)?;
            return Ok(StmtKind::Assign { target, value, blocking: true });
        }
        let blocking = !self.take_punct("<=");
        if blocking {
            let value = self.step_value(target.clone())?;
            return Ok(StmtKind::Assign { target, value, blocking });
        }
        self.skip_delay()?;
        let value = self.expression()?;
        Ok(StmtKind::Assign { target, value, blocking })
    }

    pub(super) fn count_operator(&mut self) -> Option<Binary> {
        if self.take_punct("++") {
            return Some(Binary::Add);
        }
        self.take_punct("--").then_some(Binary::Sub)
    }

    /// The value one higher or lower.
    pub(super) fn counted(&mut self, value: Expr, op: Binary) -> Result<Expr> {
        let bits = ferrite_ir::Bits::from_u64(32, 1);
        let span = value.span;
        let one = self.expr(span, ExprKind::Number { bits, signed: true })?;
        self.expr(span, ExprKind::Binary(op, Box::new([value, one])))
    }

    /// The new value of `old` from `= value`, `+= value`, `++` and the like.
    pub(super) fn step_value(&mut self, old: Expr) -> Result<Expr> {
        if let Some(op) = self.count_operator() {
            return self.counted(old, op);
        }
        let found = ASSIGNMENTS.iter().find(|(text, _)| self.is_punct(0, text));
        let Some((_, op)) = found else {
            self.expect_punct("=")?;
            self.skip_delay()?;
            return self.expression();
        };
        self.advance();
        let parts = Box::new([old, self.expression()?]);
        self.expr(parts[0].span, ExprKind::Binary(*op, parts))
    }

    fn assignment_or_call(&mut self) -> Result<StmtKind> {
        let name_end = if self.is_punct(1, "::") { 3 } else { 1 };
        if matches!(self.kind(), TokenKind::Name(_))
            && (self.is_punct(name_end, "(") || self.is_punct(name_end, ";"))
        {
            let task = self.plain_name()?;
            let arguments: Vec<Connection> =
                if self.is_punct(0, "(") { self.connections()? } else { Vec::new() };
            self.expect_punct(";")?;
            return Ok(StmtKind::Call { task, arguments, unused: false });
        }
        let kind = self.assignment()?;
        self.expect_punct(";")?;
        Ok(kind)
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
