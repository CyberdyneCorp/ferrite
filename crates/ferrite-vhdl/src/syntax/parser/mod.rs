//! From tokens to the syntax tree.

mod concurrent;
mod declaration;
mod expression;
mod statement;
mod unit;

use ferrite_base::{Diagnostic, Diagnostics, Interner, Span, Symbol};

use super::keyword as kw;
use super::token::{Token, TokenKind};
use super::tree::Unit;

/// Nesting of expressions, statements and blocks. Each level takes stack in later steps too.
pub(crate) const MAX_DEPTH: u32 = 400;

type Result<T> = std::result::Result<T, Diagnostic>;

/// Parses all design units of a file. A problem in one does not hide those in the next.
pub(crate) fn parse(
    tokens: &[Token],
    names: &mut Interner,
    problems: &mut Diagnostics,
) -> Vec<Unit> {
    let mut parser = Parser { tokens, at: 0, names, depth: 0 };
    let mut units = Vec::new();
    while parser.kind() != TokenKind::End {
        match parser.design_unit() {
            Ok(unit) => units.push(unit),
            Err(problem) => {
                problems.push(problem);
                parser.skip_to_unit();
            }
        }
    }
    units
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    names: &'a mut Interner,
    depth: u32,
}

impl Parser<'_> {
    fn token(&self, ahead: usize) -> Token {
        self.tokens[(self.at + ahead).min(self.tokens.len() - 1)]
    }

    fn kind(&self) -> TokenKind {
        self.token(0).kind
    }

    fn span(&self) -> Span {
        self.token(0).span
    }

    /// The span from a position to the token before the current one.
    fn span_from(&self, start: Span) -> Span {
        start.to(self.tokens[self.at.saturating_sub(1)].span)
    }

    fn advance(&mut self) {
        self.at = (self.at + 1).min(self.tokens.len() - 1);
    }

    fn is_punct(&self, ahead: usize, text: &str) -> bool {
        matches!(self.token(ahead).kind, TokenKind::Punct(found) if found == text)
    }

    fn is_keyword(&self, keyword: Symbol) -> bool {
        self.kind() == TokenKind::Keyword(keyword)
    }

    fn is_one_of(&self, keywords: &[Symbol]) -> bool {
        matches!(self.kind(), TokenKind::Keyword(keyword) if keywords.contains(&keyword))
    }

    fn take_punct(&mut self, text: &str) -> bool {
        let found = self.is_punct(0, text);
        if found {
            self.advance();
        }
        found
    }

    fn take_keyword(&mut self, keyword: Symbol) -> bool {
        let found = self.is_keyword(keyword);
        if found {
            self.advance();
        }
        found
    }

    fn take_name(&mut self) -> Option<Symbol> {
        let TokenKind::Name(name) = self.kind() else { return None };
        self.advance();
        Some(name)
    }

    fn describe(&self) -> String {
        match self.kind() {
            TokenKind::Name(name) | TokenKind::Keyword(name) => {
                format!("`{}`", self.names.name(name))
            }
            TokenKind::Integer(_) | TokenKind::Real => "a number".into(),
            TokenKind::Text(_) => "a text".into(),
            TokenKind::Punct(text) => format!("`{text}`"),
            TokenKind::End => "the end of the source".into(),
        }
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T> {
        Err(Diagnostic::error(self.span(), message))
    }

    fn unexpected<T>(&self, wanted: &str) -> Result<T> {
        self.fail(format!("expected {wanted}, found {}", self.describe()))
    }

    fn unsupported<T>(&self) -> Result<T> {
        self.fail(format!("{} is not supported here", self.describe()))
    }

    fn expect_punct(&mut self, text: &str) -> Result<()> {
        if self.take_punct(text) { Ok(()) } else { self.unexpected(&format!("`{text}`")) }
    }

    fn expect_keyword(&mut self, keyword: Symbol) -> Result<()> {
        if self.take_keyword(keyword) {
            return Ok(());
        }
        let text = format!("`{}`", self.names.name(keyword));
        self.unexpected(&text)
    }

    fn expect_name(&mut self) -> Result<Symbol> {
        match self.take_name() {
            Some(name) => Ok(name),
            None => self.unexpected("a name"),
        }
    }

    /// Runs `f` one level deeper.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth >= MAX_DEPTH {
            return self.fail("the source is nested too deeply");
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// Parses `f` once or more, with `separator` between.
    fn list<T>(
        &mut self,
        separator: &str,
        mut f: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut out = vec![f(self)?];
        while self.take_punct(separator) {
            out.push(f(self)?);
        }
        Ok(out)
    }

    fn names(&mut self) -> Result<Vec<(Symbol, Span)>> {
        self.list(",", |parser| {
            let span = parser.span();
            Ok((parser.expect_name()?, span))
        })
    }

    /// `name :` before a statement or item.
    fn label(&mut self) -> Option<Symbol> {
        let TokenKind::Name(name) = self.kind() else { return None };
        if !self.is_punct(1, ":") {
            return None;
        }
        self.advance();
        self.advance();
        Some(name)
    }

    /// The rest after `end`: a word that may be left out, and the name again.
    fn end_of(&mut self, keyword: Option<Symbol>, name: Option<Symbol>) -> Result<()> {
        if let Some(keyword) = keyword {
            self.take_keyword(keyword);
        }
        let span = self.span();
        if let Some(found) = self.take_name()
            && Some(found) != name
        {
            let found = self.names.name(found);
            return Err(Diagnostic::error(span, format!("`{found}` is not the name at the start")));
        }
        self.expect_punct(";")
    }

    /// Skips to one of the punctuation characters, which it leaves.
    fn skip_to(&mut self, stops: &[&str]) {
        while !matches!(self.kind(), TokenKind::End)
            && !matches!(self.kind(), TokenKind::Punct(text) if stops.contains(&text))
        {
            self.advance();
        }
    }

    /// Skips the rest of a broken design unit.
    fn skip_to_unit(&mut self) {
        let starts = [kw::ENTITY, kw::ARCHITECTURE, kw::PACKAGE, kw::LIBRARY];
        loop {
            self.skip_to(&[";"]);
            self.advance();
            if self.kind() == TokenKind::End || self.is_one_of(&starts) {
                return;
            }
        }
    }
}
