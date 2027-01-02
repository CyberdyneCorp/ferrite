//! Expressions.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::number;
use super::super::token::{TokenKind, p};
use super::super::tree::{
    Binary, Connection, DataType, Expr, ExprKind, PatternKey, Range, TypeKind, Unary,
};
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
    ("==?", 7, Binary::Matches),
    ("!=?", 7, Binary::Differs),
    ("&", 6, Binary::And),
    ("^", 5, Binary::Xor),
    ("~^", 5, Binary::Xnor),
    ("^~", 5, Binary::Xnor),
    ("|", 4, Binary::Or),
    ("&&", 3, Binary::LogicalAnd),
    ("||", 2, Binary::LogicalOr),
];

/// How tightly `inside` binds.
const INSIDE: u8 = 8;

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
        ExprKind::Number { .. }
        | ExprKind::Text(_)
        | ExprKind::Fill(_)
        | ExprKind::Name(_)
        | ExprKind::Scoped(..) => 0,
        ExprKind::Type(data_type) => type_depth(data_type),
        ExprKind::Cast(parts) | ExprKind::ValueRange(parts) => deepest(&parts[..]),
        ExprKind::Pattern(data_type, parts) => {
            let keys = parts.iter().map(|(key, value)| match key {
                PatternKey::Key(key) => key.depth.max(value.depth),
                _ => value.depth,
            });
            keys.chain(data_type.as_ref().map(|name| name.depth)).max().unwrap_or(0)
        }
        ExprKind::Inside(value, list) => value.depth.max(deepest(list)),
        ExprKind::Reverse(slice, list) => {
            slice.as_ref().map_or(0, |slice| slice.depth).max(deepest(list))
        }
        ExprKind::Member(a, _) | ExprKind::Unary(_, a) => a.depth,
        ExprKind::Index(a, b) => a.depth.max(b.depth),
        ExprKind::Binary(_, parts) => deepest(&parts[..]),
        ExprKind::Range(parts) | ExprKind::Part { parts, .. } | ExprKind::Conditional(parts) => {
            deepest(&parts[..])
        }
        ExprKind::Concat(list) | ExprKind::SystemCall(_, list) => deepest(list),
        ExprKind::Call(_, arguments) => {
            let values = arguments.iter().filter_map(|(_, value, _)| value.as_ref());
            values.map(|value| value.depth).max().unwrap_or(0)
        }
        ExprKind::Repeat(count, list) | ExprKind::RepeatPattern(count, list) => {
            count.depth.max(deepest(list))
        }
    }
}

fn type_depth(data_type: &DataType) -> u32 {
    let ranges = data_type.ranges.iter().map(|(left, right)| left.depth.max(right.depth));
    let inside = match &data_type.kind {
        TypeKind::Enum(tree) => {
            let values = tree.names.iter().filter_map(|(_, value, _)| value.as_ref());
            let base = tree.base.as_ref().map_or(0, type_depth);
            values.map(|value| value.depth).max().unwrap_or(0).max(base)
        }
        TypeKind::Struct(tree) | TypeKind::Union(tree) => {
            tree.fields.iter().map(|(field, _)| type_depth(field)).max().unwrap_or(0)
        }
        _ => 0,
    };
    1 + ranges.max().unwrap_or(0).max(inside)
}

impl Parser<'_> {
    pub(super) fn expr(&self, start: Span, kind: ExprKind) -> Result<Expr> {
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
            for (text, op) in [("->", Binary::Implies), ("<->", Binary::Equivalent)] {
                if parser.take_punct(text) {
                    let parts = Box::new([condition, parser.expression()?]);
                    return parser.expr(start, ExprKind::Binary(op, parts));
                }
            }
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
            if min < INSIDE && self.take_keyword(kw::INSIDE) {
                let list = self.value_set()?;
                left = self.expr(start, ExprKind::Inside(Box::new(left), list))?;
                continue;
            }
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

    /// The list after `inside`.
    fn value_set(&mut self) -> Result<Vec<Expr>> {
        self.expect_punct("{")?;
        let list = self.list(Self::value_or_range)?;
        self.expect_punct("}")?;
        Ok(list)
    }

    /// A value, or `[low:high]`.
    pub(super) fn value_or_range(&mut self) -> Result<Expr> {
        let start = self.span();
        if !self.is_punct(0, "[") {
            return self.expression();
        }
        let (low, high) = self.range()?;
        self.expr(start, ExprKind::ValueRange(Box::new([low, high])))
    }

    /// A value without operators around it, with the casts that it is the type or width of.
    fn primary(&mut self) -> Result<Expr> {
        let start = self.span();
        let mut expr = self.simple()?;
        loop {
            if self.is_punct(0, "'{") {
                expr = self.nested(|parser| parser.pattern(start, Some(Box::new(expr))))?;
            } else if self.take_punct("'") {
                let value = self.parenthesized()?;
                expr = self.expr(start, ExprKind::Cast(Box::new([expr, value])))?;
            } else {
                return Ok(expr);
            }
        }
    }

    fn simple(&mut self) -> Result<Expr> {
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
            TokenKind::Fill(digit) => {
                self.advance();
                self.expr(start, ExprKind::Fill(digit))
            }
            TokenKind::Name(_) => self.named(),
            TokenKind::Keyword(kw::SIGNED | kw::UNSIGNED) if self.is_punct(1, "'") => {
                let signed = Some(self.is_keyword(kw::SIGNED));
                self.advance();
                let data_type = DataType { signed, ..DataType::default() };
                self.expr(start, ExprKind::Type(Box::new(data_type)))
            }
            TokenKind::Keyword(_) if self.is_type_keyword(0) => {
                let data_type = self.data_type()?;
                self.expr(start, ExprKind::Type(Box::new(data_type)))
            }
            TokenKind::Punct(punct) if punct == p("'{") => self.pattern(start, None),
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

    /// A name, which may be one of a package.
    pub(super) fn plain_name(&mut self) -> Result<Expr> {
        let start = self.span();
        let name = self.expect_name()?;
        if self.take_punct("::") {
            let inner = self.expect_name()?;
            return self.expr(start, ExprKind::Scoped(name, inner));
        }
        self.expr(start, ExprKind::Name(name))
    }

    /// A name with its selections, or the call of a function.
    fn named(&mut self) -> Result<Expr> {
        let start = self.span();
        let name = self.plain_name()?;
        if self.is_punct(0, "(") {
            let arguments: Vec<Connection> = self.connections()?;
            return self.expr(start, ExprKind::Call(Box::new(name), arguments));
        }
        self.selections(start, name)
    }

    /// `'{...}` with the type before it.
    fn pattern(&mut self, start: Span, data_type: Option<Box<Expr>>) -> Result<Expr> {
        self.expect_punct("'{")?;
        let mut parts = Vec::new();
        loop {
            if self.take_keyword(kw::DEFAULT) {
                self.expect_punct(":")?;
                parts.push((PatternKey::Default, self.expression()?));
            } else {
                let first = self.expression()?;
                if parts.is_empty() && self.take_punct("{") {
                    let list = self.list(Self::expression)?;
                    self.expect_punct("}")?;
                    self.expect_punct("}")?;
                    if data_type.is_some() {
                        let message = "a repeated pattern with a type is not supported";
                        return Err(Diagnostic::error(start, message));
                    }
                    return self.expr(start, ExprKind::RepeatPattern(Box::new(first), list));
                }
                if self.take_punct(":") {
                    parts.push((PatternKey::Key(first), self.expression()?));
                } else {
                    parts.push((PatternKey::Position, first));
                }
            }
            if !self.take_punct(",") {
                break;
            }
        }
        self.expect_punct("}")?;
        self.expr(start, ExprKind::Pattern(data_type, parts))
    }

    /// The left side of an assignment.
    pub(super) fn target(&mut self) -> Result<Expr> {
        if self.is_punct(0, "{") {
            return self.nested(Self::concat);
        }
        let start = self.span();
        let name = self.plain_name()?;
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
        for (text, reverse) in [("<<", true), (">>", false)] {
            if self.take_punct(text) {
                return self.stream(start, reverse);
            }
        }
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

    /// What follows `{<<` or `{>>`.
    fn stream(&mut self, start: Span, reverse: bool) -> Result<Expr> {
        let slice = if self.is_punct(0, "{") { None } else { Some(Box::new(self.simple()?)) };
        self.expect_punct("{")?;
        let list = self.list(Self::expression)?;
        self.expect_punct("}")?;
        self.expect_punct("}")?;
        let kind = if reverse { ExprKind::Reverse(slice, list) } else { ExprKind::Concat(list) };
        self.expr(start, kind)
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
