//! Expressions.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::number;
use super::super::token::{TokenKind, p};
use super::super::tree::{Binary, Expr, ExprKind, Range, Unary};
use super::{MAX_DEPTH, Parser, Result};

/// Binary operators with how tightly they bind.
const BINARY: &[(&str, u8, Binary)] = &[
    ("**", 12, Binary::Power),
    ("*", 11, Binary::Mul),
    ("/", 11, Binary::Div),
    ("%", 11, Binary::Rem),
    ("+", 10, Binary::Add),
    ("-", 10, Binary::Sub),
    ("<<", 9, Binary::ShiftLeft),
    ("<<<", 9, Binary::ShiftLeft),
    (">>", 9, Binary::ShiftRight),
    (">>>", 9, Binary::ShiftRightSigned),
    ("<", 8, Binary::Less),
    ("<=", 8, Binary::LessEqual),
    (">", 8, Binary::Greater),
    (">=", 8, Binary::GreaterEqual),
    ("==", 7, Binary::Equal),
    ("===", 7, Binary::Equal),
    ("!=", 7, Binary::NotEqual),
    ("!==", 7, Binary::NotEqual),
    ("&", 6, Binary::And),
    ("^", 5, Binary::Xor),
    ("~^", 5, Binary::Xnor),
    ("^~", 5, Binary::Xnor),
    ("|", 4, Binary::Or),
    ("&&", 3, Binary::LogicalAnd),
    ("||", 2, Binary::LogicalOr),
];

const UNARY: &[(&str, Unary)] = &[
    ("+", Unary::Plus),
    ("-", Unary::Minus),
    ("~", Unary::Not),
    ("!", Unary::LogicalNot),
    ("&", Unary::And),
    ("~&", Unary::Nand),
    ("|", Unary::Or),
    ("~|", Unary::Nor),
    ("^", Unary::Xor),
    ("~^", Unary::Xnor),
    ("^~", Unary::Xnor),
];

/// Number of levels of an expression.
fn depth_of(kind: &ExprKind) -> u32 {
    let deepest = |list: &[Expr]| list.iter().map(|expr| expr.depth).max().unwrap_or(0);
    1 + match kind {
        ExprKind::Number { .. } | ExprKind::Text(_) | ExprKind::Name(_) => 0,
        ExprKind::Member(a, _) | ExprKind::Unary(_, a) => a.depth,
        ExprKind::Index(a, b) => a.depth.max(b.depth),
        ExprKind::Binary(_, parts) => deepest(&parts[..]),
        ExprKind::Range(parts) | ExprKind::Part { parts, .. } | ExprKind::Conditional(parts) => {
            deepest(&parts[..])
        }
        ExprKind::Concat(list) | ExprKind::Call(_, list) | ExprKind::SystemCall(_, list) => {
            deepest(list)
        }
        ExprKind::Repeat(count, list) => count.depth.max(deepest(list)),
    }
}

impl Parser<'_> {
    fn expr(&self, start: Span, kind: ExprKind) -> Result<Expr> {
        let depth = depth_of(&kind);
        let span = start.to(self.last_span());
        // A long chain such as `a + b + c` is as deep as it is long.
        if depth > MAX_DEPTH * 4 {
            return Err(Diagnostic::error(span, "the expression is nested too deeply"));
        }
        Ok(Expr { kind, span, depth })
    }

    pub(super) fn expression(&mut self) -> Result<Expr> {
        self.nested(|parser| {
            let start = parser.span();
            let condition = parser.binary(0)?;
            if !parser.take_punct("?") {
                return Ok(condition);
            }
            parser.attributes()?;
            let when_true = parser.expression()?;
            parser.expect_punct(":")?;
            let when_false = parser.expression()?;
            let parts = Box::new([condition, when_true, when_false]);
            parser.expr(start, ExprKind::Conditional(parts))
        })
    }

    fn binary(&mut self, min: u8) -> Result<Expr> {
        let start = self.span();
        let mut left = self.unary()?;
        loop {
            let TokenKind::Punct(punct) = self.kind() else { return Ok(left) };
            let found = BINARY.iter().find(|(text, binds, _)| *binds > min && p(text) == punct);
            let Some(&(_, binds, op)) = found else { return Ok(left) };
            self.advance();
            self.attributes()?;
            let right = self.nested(|parser| parser.binary(binds))?;
            left = self.expr(start, ExprKind::Binary(op, Box::new([left, right])))?;
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        let start = self.span();
        let TokenKind::Punct(punct) = self.kind() else { return self.primary() };
        let Some(&(_, op)) = UNARY.iter().find(|(text, _)| p(text) == punct) else {
            return self.primary();
        };
        self.advance();
        let operand = self.nested(Self::unary)?;
        self.expr(start, ExprKind::Unary(op, Box::new(operand)))
    }

    fn primary(&mut self) -> Result<Expr> {
        let start = self.span();
        match self.kind() {
            TokenKind::Decimal(digits) => {
                self.advance();
                self.number(start, digits)
            }
            TokenKind::Based { base, signed, digits } => {
                self.advance();
                self.based(start, None, base, signed, digits)
            }
            TokenKind::Real => Err(Diagnostic::error(start, "real numbers cannot be synthesized")),
            TokenKind::Text(text) => {
                self.advance();
                let bytes = self.names.name(text).chars().flat_map(|c| {
                    let mut buffer = [0; 4];
                    match u8::try_from(c) {
                        Ok(byte) => vec![byte],
                        Err(_) => c.encode_utf8(&mut buffer).as_bytes().to_vec(),
                    }
                });
                let bytes = bytes.collect();
                self.expr(start, ExprKind::Text(bytes))
            }
            TokenKind::System(name) => {
                self.advance();
                let arguments = if self.is_punct(0, "(") { self.arguments()? } else { Vec::new() };
                self.expr(start, ExprKind::SystemCall(name, arguments))
            }
            TokenKind::Name(_) => self.named(),
            TokenKind::Punct(punct) if punct == p("(") => {
                self.advance();
                let inner = self.expression()?;
                if self.take_punct(":") {
                    return Err(Diagnostic::error(start, "min:typ:max values are not supported"));
                }
                self.expect_punct(")")?;
                Ok(inner)
            }
            TokenKind::Punct(punct) if punct == p("{") => self.concat(),
            _ => self.unexpected("an expression"),
        }
    }

    fn number(&mut self, start: Span, digits: Symbol) -> Result<Expr> {
        let Some(bits) = number::decimal(self.names.name(digits)) else {
            return Err(Diagnostic::error(start, "the number is too large"));
        };
        if let TokenKind::Based { base, signed, digits } = self.kind() {
            self.advance();
            let size = bits.to_u64().and_then(|size| u32::try_from(size).ok()).unwrap_or(u32::MAX);
            return self.based(start, Some(size), base, signed, digits);
        }
        self.expr(start, ExprKind::Number { bits, signed: true })
    }

    fn based(
        &mut self,
        start: Span,
        size: Option<u32>,
        base: u8,
        signed: bool,
        digits: Symbol,
    ) -> Result<Expr> {
        let mut digits = self.names.name(digits).to_owned();
        if digits.is_empty() {
            digits = self.separate_digits();
        }
        if digits.is_empty() {
            return Err(Diagnostic::error(start, "number without digits"));
        }
        match number::based(size, base, &digits) {
            Some(bits) => self.expr(start, ExprKind::Number { bits, signed }),
            None => Err(Diagnostic::error(start, "the number has a bad size or digit")),
        }
    }

    /// Takes the digits of a based number from the tokens that follow, as in ``8'h`VALUE``. Digits like
    /// `0ff` are a number and a name there.
    fn separate_digits(&mut self) -> String {
        let mut digits = String::new();
        if let TokenKind::Decimal(number) = self.kind() {
            self.advance();
            digits += self.names.name(number);
        }
        if let TokenKind::Name(name) = self.kind() {
            self.advance();
            digits += self.names.name(name);
        }
        digits.replace('_', "").to_ascii_lowercase()
    }

    fn arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect_punct("(")?;
        if self.take_punct(")") {
            return Ok(Vec::new());
        }
        let list = self.list(Self::expression)?;
        self.expect_punct(")")?;
        Ok(list)
    }

    /// A name with its selections, or the call of a function.
    fn named(&mut self) -> Result<Expr> {
        let start = self.span();
        let name = self.expect_name()?;
        if self.is_punct(0, "(") {
            let arguments = self.arguments()?;
            return self.expr(start, ExprKind::Call(name, arguments));
        }
        let name = self.expr(start, ExprKind::Name(name))?;
        self.selections(start, name)
    }

    /// The left side of an assignment.
    pub(super) fn target(&mut self) -> Result<Expr> {
        if self.is_punct(0, "{") {
            return self.nested(Self::concat);
        }
        let start = self.span();
        let name = self.expect_name()?;
        let name = self.expr(start, ExprKind::Name(name))?;
        self.selections(start, name)
    }

    fn selections(&mut self, start: Span, mut expr: Expr) -> Result<Expr> {
        loop {
            if self.take_punct(".") {
                let name = self.expect_name()?;
                expr = self.expr(start, ExprKind::Member(Box::new(expr), name))?;
                continue;
            }
            if !self.take_punct("[") {
                return Ok(expr);
            }
            let first = self.expression()?;
            let kind = if self.take_punct(":") {
                let second = self.expression()?;
                ExprKind::Range(Box::new([expr, first, second]))
            } else if self.is_punct(0, "+:") || self.is_punct(0, "-:") {
                let down = self.is_punct(0, "-:");
                self.advance();
                let width = self.expression()?;
                ExprKind::Part { parts: Box::new([expr, first, width]), down }
            } else {
                ExprKind::Index(Box::new(expr), Box::new(first))
            };
            self.expect_punct("]")?;
            expr = self.expr(start, kind)?;
        }
    }

    fn concat(&mut self) -> Result<Expr> {
        let start = self.span();
        self.expect_punct("{")?;
        let first = self.expression()?;
        if self.is_punct(0, "{") {
            self.advance();
            let list = self.list(Self::expression)?;
            self.expect_punct("}")?;
            self.expect_punct("}")?;
            return self.expr(start, ExprKind::Repeat(Box::new(first), list));
        }
        let mut list = vec![first];
        while self.take_punct(",") {
            list.push(self.expression()?);
        }
        self.expect_punct("}")?;
        self.expr(start, ExprKind::Concat(list))
    }

    pub(super) fn range(&mut self) -> Result<Range> {
        self.expect_punct("[")?;
        let left = self.expression()?;
        self.expect_punct(":")?;
        let right = self.expression()?;
        self.expect_punct("]")?;
        Ok((left, right))
    }

    /// Skips `#` and what follows, which has no effect on hardware.
    pub(super) fn skip_delay(&mut self) -> Result<()> {
        if !self.take_punct("#") {
            return Ok(());
        }
        if self.take_punct("(") {
            self.list(|parser| {
                parser.delay_value()?;
                while parser.take_punct(":") {
                    parser.delay_value()?;
                }
                Ok(())
            })?;
            return self.expect_punct(")");
        }
        if matches!(self.kind(), TokenKind::Decimal(_) | TokenKind::Real | TokenKind::Name(_)) {
            self.advance();
            return Ok(());
        }
        self.unexpected("a delay")
    }

    fn delay_value(&mut self) -> Result<()> {
        if matches!(self.kind(), TokenKind::Real) {
            self.advance();
            return Ok(());
        }
        self.expression().map(|_| ())
    }
}
