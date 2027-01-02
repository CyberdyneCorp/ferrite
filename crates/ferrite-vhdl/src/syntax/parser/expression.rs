//! Expressions.

use ferrite_base::{Diagnostic, Span, Symbol};

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Association, Binary, Comparison, Expr, ExprKind, Logic, LogicKind, Shift, Subtype, Unary,
};
use super::{MAX_DEPTH, Parser, Result};

const COMPARISONS: &[(&str, Binary)] = &[
    ("=", Binary::Compare(Comparison::Equal)),
    ("/=", Binary::Compare(Comparison::NotEqual)),
    ("<", Binary::Compare(Comparison::Less)),
    ("<=", Binary::Compare(Comparison::LessEqual)),
    (">", Binary::Compare(Comparison::Greater)),
    (">=", Binary::Compare(Comparison::GreaterEqual)),
    ("?=", Binary::Match(Comparison::Equal)),
    ("?/=", Binary::Match(Comparison::NotEqual)),
    ("?<", Binary::Match(Comparison::Less)),
    ("?<=", Binary::Match(Comparison::LessEqual)),
    ("?>", Binary::Match(Comparison::Greater)),
    ("?>=", Binary::Match(Comparison::GreaterEqual)),
];
const SUMS: &[(&str, Binary)] = &[("+", Binary::Add), ("-", Binary::Sub), ("&", Binary::Concat)];
const PRODUCTS: &[(&str, Binary)] = &[("*", Binary::Mul), ("/", Binary::Div)];

fn logic_of(keyword: Symbol) -> Option<Logic> {
    let (kind, invert) = match keyword {
        kw::AND => (LogicKind::And, false),
        kw::NAND => (LogicKind::And, true),
        kw::OR => (LogicKind::Or, false),
        kw::NOR => (LogicKind::Or, true),
        kw::XOR => (LogicKind::Xor, false),
        kw::XNOR => (LogicKind::Xor, true),
        _ => return None,
    };
    Some(Logic { kind, invert })
}

fn shift_of(keyword: Symbol) -> Option<Shift> {
    Some(match keyword {
        kw::SLL => Shift::Left,
        kw::SRL => Shift::Right,
        kw::SRA => Shift::RightSigned,
        kw::ROL => Shift::RotateLeft,
        kw::ROR => Shift::RotateRight,
        _ => return None,
    })
}

/// Number of levels of an expression.
fn depth_of(kind: &ExprKind) -> u32 {
    let deepest = |list: &[Expr]| list.iter().map(|expr| expr.depth).max().unwrap_or(0);
    let associated = |list: &[Association]| {
        list.iter().map(|one| one.value.depth.max(deepest(&one.choices))).max().unwrap_or(0)
    };
    1 + match kind {
        ExprKind::Member(a, _) | ExprKind::Attribute(a, _) | ExprKind::Unary(_, a) => a.depth,
        ExprKind::Apply(a, list) => a.depth.max(associated(list)),
        ExprKind::Aggregate(list) => associated(list),
        ExprKind::Qualified(a, b) => a.depth.max(b.depth),
        ExprKind::Binary(_, parts) | ExprKind::Range { bounds: parts, .. } => deepest(&parts[..]),
        _ => 0,
    }
}

impl Parser<'_> {
    pub(super) fn expr(&self, start: Span, kind: ExprKind) -> Result<Expr> {
        let depth = depth_of(&kind);
        let span = self.span_from(start);
        // A long chain such as `a + b + c` is as deep as it is long.
        if depth > MAX_DEPTH * 4 {
            return Err(Diagnostic::error(span, "the expression is nested too deeply"));
        }
        Ok(Expr { kind, span, depth })
    }

    fn binary(&self, start: Span, op: Binary, left: Expr, right: Expr) -> Result<Expr> {
        self.expr(start, ExprKind::Binary(op, Box::new([left, right])))
    }

    /// Operands with operators of one list between them.
    fn chain(
        &mut self,
        mut left: Expr,
        find: impl Fn(TokenKind) -> Option<Binary>,
        operand: impl Fn(&mut Self) -> Result<Expr>,
    ) -> Result<Expr> {
        let start = left.span;
        while let Some(op) = find(self.kind()) {
            self.advance();
            let right = operand(self)?;
            left = self.binary(start, op, left, right)?;
        }
        Ok(left)
    }

    pub(super) fn expression(&mut self) -> Result<Expr> {
        self.nested(|parser| {
            let start = parser.span();
            let mut left = parser.relation()?;
            let mut first = None;
            while let TokenKind::Keyword(keyword) = parser.kind() {
                let Some(logic) = logic_of(keyword) else { break };
                if first
                    .is_some_and(|first| first != keyword || logic.invert && keyword != kw::XNOR)
                {
                    return parser.fail("these operators need parentheses to tell their order");
                }
                first = Some(keyword);
                parser.advance();
                let right = parser.relation()?;
                left = parser.binary(start, Binary::Logic(logic), left, right)?;
            }
            Ok(left)
        })
    }

    fn relation(&mut self) -> Result<Expr> {
        let left = self.shift()?;
        let TokenKind::Punct(text) = self.kind() else { return Ok(left) };
        let Some(&(_, op)) = COMPARISONS.iter().find(|(found, _)| *found == text) else {
            return Ok(left);
        };
        self.advance();
        let right = self.shift()?;
        self.binary(left.span, op, left, right)
    }

    fn shift(&mut self) -> Result<Expr> {
        let left = self.sum()?;
        let TokenKind::Keyword(keyword) = self.kind() else { return Ok(left) };
        let Some(shift) = shift_of(keyword) else { return Ok(left) };
        self.advance();
        let right = self.sum()?;
        self.binary(left.span, Binary::Shift(shift), left, right)
    }

    fn sum(&mut self) -> Result<Expr> {
        let start = self.span();
        let sign = match self.kind() {
            TokenKind::Punct("+") => Some(Unary::Plus),
            TokenKind::Punct("-") => Some(Unary::Minus),
            _ => None,
        };
        let mut left = if let Some(sign) = sign {
            self.advance();
            let operand = self.term()?;
            self.expr(start, ExprKind::Unary(sign, Box::new(operand)))?
        } else {
            self.term()?
        };
        left.span = self.span_from(start);
        self.chain(left, |kind| operator(SUMS, kind), Self::term)
    }

    fn term(&mut self) -> Result<Expr> {
        let left = self.factor()?;
        let find = |kind| match kind {
            TokenKind::Keyword(kw::MOD) => Some(Binary::Mod),
            TokenKind::Keyword(kw::REM) => Some(Binary::Rem),
            _ => operator(PRODUCTS, kind),
        };
        self.chain(left, find, Self::factor)
    }

    fn factor(&mut self) -> Result<Expr> {
        let start = self.span();
        let op = match self.kind() {
            TokenKind::Keyword(kw::NOT) => Some(Unary::Not),
            TokenKind::Keyword(kw::ABS) => Some(Unary::Abs),
            TokenKind::Keyword(keyword) => logic_of(keyword).map(Unary::Reduce),
            TokenKind::Punct("??") => Some(Unary::Condition),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let operand = self.primary()?;
            return self.expr(start, ExprKind::Unary(op, Box::new(operand)));
        }
        let base = self.primary()?;
        if !self.take_punct("**") {
            return Ok(base);
        }
        let exponent = self.primary()?;
        self.binary(start, Binary::Power, base, exponent)
    }

    fn primary(&mut self) -> Result<Expr> {
        let start = self.span();
        let kind = match self.kind() {
            TokenKind::Integer(value) => ExprKind::Integer(value),
            TokenKind::Real => ExprKind::Real,
            TokenKind::Text(text) => ExprKind::Text(text),
            TokenKind::Name(_) => return self.name(),
            TokenKind::Punct("(") => return self.parentheses(),
            _ => return self.unexpected("a value"),
        };
        self.advance();
        if let (ExprKind::Integer(_) | ExprKind::Real, TokenKind::Name(_)) = (&kind, self.kind()) {
            return self.fail("values with a unit, such as times, are not supported");
        }
        let text = self.expr(start, kind)?;
        self.selections(text)
    }

    /// An expression in parentheses, or an aggregate.
    fn parentheses(&mut self) -> Result<Expr> {
        let start = self.span();
        let mut list = self.associations()?;
        let single = list.len() == 1
            && list[0].choices.is_empty()
            && !matches!(list[0].value.kind, ExprKind::Range { .. } | ExprKind::Open);
        if !single {
            return self.expr(start, ExprKind::Aggregate(list));
        }
        match list.pop() {
            Some(only) => Ok(only.value),
            None => self.unexpected("a value"),
        }
    }

    /// A name with everything that selects from it.
    pub(super) fn name(&mut self) -> Result<Expr> {
        let start = self.span();
        let name = self.expect_name()?;
        let name = self.expr(start, ExprKind::Name(name))?;
        self.selections(name)
    }

    fn selections(&mut self, mut base: Expr) -> Result<Expr> {
        let start = base.span;
        loop {
            let kind = match self.kind() {
                TokenKind::Punct(".") => {
                    self.advance();
                    ExprKind::Member(Box::new(base), self.suffix()?)
                }
                TokenKind::Punct("(") => {
                    ExprKind::Apply(Box::new(base), self.nested(Self::associations)?)
                }
                TokenKind::Punct("'") => {
                    self.advance();
                    if self.is_punct(0, "(") {
                        let value = self.nested(Self::parentheses)?;
                        ExprKind::Qualified(Box::new(base), Box::new(value))
                    } else {
                        ExprKind::Attribute(Box::new(base), self.suffix()?)
                    }
                }
                _ => return Ok(base),
            };
            base = self.expr(start, kind)?;
        }
    }

    /// What follows a point or a quote, which may also be `all` or `range`.
    fn suffix(&mut self) -> Result<Symbol> {
        for keyword in [kw::ALL, kw::RANGE, kw::SUBTYPE] {
            if self.take_keyword(keyword) {
                return Ok(keyword);
            }
        }
        self.expect_name()
    }

    /// The name of a type, package or unit, without anything in parentheses.
    pub(super) fn mark(&mut self) -> Result<Expr> {
        let start = self.span();
        let name = self.expect_name()?;
        let mut mark = self.expr(start, ExprKind::Name(name))?;
        while self.take_punct(".") {
            let suffix = self.suffix()?;
            mark = self.expr(start, ExprKind::Member(Box::new(mark), suffix))?;
        }
        Ok(mark)
    }

    /// `(choice => value, ...)`
    pub(super) fn associations(&mut self) -> Result<Vec<Association>> {
        self.expect_punct("(")?;
        let list = self.list(",", |parser| {
            let mut choices = parser.choices()?;
            if parser.take_punct("=>") {
                return Ok(Association { choices, value: parser.choice()? });
            }
            match choices.pop() {
                Some(value) if choices.is_empty() && !matches!(value.kind, ExprKind::Others) => {
                    Ok(Association { choices, value })
                }
                _ => parser.unexpected("`=>`"),
            }
        })?;
        self.expect_punct(")")?;
        Ok(list)
    }

    pub(super) fn choices(&mut self) -> Result<Vec<Expr>> {
        self.list("|", Self::choice)
    }

    /// A value, a range, `others` or `open`.
    pub(super) fn choice(&mut self) -> Result<Expr> {
        let start = self.span();
        if self.take_keyword(kw::OTHERS) {
            return self.expr(start, ExprKind::Others);
        }
        if self.take_keyword(kw::OPEN) {
            return self.expr(start, ExprKind::Open);
        }
        let left = self.expression()?;
        // `natural range 0 to 3` has the same values as its range.
        if self.take_keyword(kw::RANGE) {
            return self.nested(Self::choice);
        }
        let descending = self.is_keyword(kw::DOWNTO);
        if !descending && !self.is_keyword(kw::TO) {
            return Ok(left);
        }
        self.advance();
        let right = self.expression()?;
        self.expr(start, ExprKind::Range { bounds: Box::new([left, right]), descending })
    }

    pub(super) fn subtype(&mut self) -> Result<Subtype> {
        let start = self.span();
        let mark = self.mark()?;
        if matches!(self.kind(), TokenKind::Name(_)) {
            return self.fail("resolution functions are not supported");
        }
        let range = if self.take_keyword(kw::RANGE) { Some(self.choice()?) } else { None };
        let mut indices = Vec::new();
        while range.is_none() && self.take_punct("(") {
            indices.push(self.list(",", Self::choice)?);
            self.expect_punct(")")?;
        }
        Ok(Subtype { mark, range, indices, span: self.span_from(start) })
    }
}

fn operator(list: &[(&str, Binary)], kind: TokenKind) -> Option<Binary> {
    let TokenKind::Punct(text) = kind else { return None };
    list.iter().find(|(found, _)| *found == text).map(|(_, op)| *op)
}
