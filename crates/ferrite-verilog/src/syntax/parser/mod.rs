//! From tokens to the syntax tree.

mod expression;
mod item;
mod module;
mod statement;

use ferrite_base::{Diagnostic, Diagnostics, Interner, Span, Symbol};

use super::keyword as kw;
use super::token::{Token, TokenKind, p};
use super::tree::ModuleTree;

/// Nesting of expressions, statements and blocks. Each level takes stack in later steps too.
pub(crate) const MAX_DEPTH: u32 = 400;
/// Errors after which reading stops.
const MAX_ERRORS: usize = 50;

type Result<T> = std::result::Result<T, Diagnostic>;

/// Parses all modules. Problems inside one item do not hide those in the next.
pub(crate) fn parse(
    tokens: &[Token],
    names: &mut Interner,
    problems: &mut Diagnostics,
) -> Vec<ModuleTree> {
    let mut parser =
        Parser { tokens, at: 0, names, problems, depth: 0, implicit_wires: true, blocks: 0 };
    let mut modules = Vec::new();
    while !matches!(parser.kind(), TokenKind::End) && !parser.gave_up() {
        match parser.design_unit() {
            Ok(module) => modules.extend(module),
            Err(problem) => {
                parser.problems.push(problem);
                parser.skip_to(&[kw::ENDMODULE]);
                parser.take_keyword(kw::ENDMODULE);
            }
        }
    }
    modules
}

/// The attributes that change what a design means.
#[derive(Clone, Copy, Debug, Default)]
struct Attributes {
    /// One arm of the case always matches.
    full_case: bool,
    /// At most one arm of the case matches.
    parallel_case: bool,
    /// Reading an element of an array while it is written may give any value.
    no_rw_check: bool,
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    names: &'a mut Interner,
    problems: &'a mut Diagnostics,
    depth: u32,
    implicit_wires: bool,
    /// Number of instances without a name so far.
    blocks: u32,
}

impl Parser<'_> {
    fn gave_up(&self) -> bool {
        self.problems.error_count() >= MAX_ERRORS
    }

    fn token(&self, ahead: usize) -> Token {
        self.tokens[(self.at + ahead).min(self.tokens.len() - 1)]
    }

    fn kind(&self) -> TokenKind {
        self.token(0).kind
    }

    fn span(&self) -> Span {
        self.token(0).span
    }

    /// Span of the token before the current one.
    fn last_span(&self) -> Span {
        self.tokens[self.at.saturating_sub(1)].span
    }

    fn advance(&mut self) {
        self.at = (self.at + 1).min(self.tokens.len() - 1);
    }

    fn is_punct(&self, ahead: usize, text: &str) -> bool {
        self.token(ahead).kind == TokenKind::Punct(p(text))
    }

    fn is_keyword(&self, keyword: Symbol) -> bool {
        self.kind() == TokenKind::Keyword(keyword)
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
            TokenKind::Name(name) | TokenKind::Keyword(name) | TokenKind::System(name) => {
                format!("`{}`", self.names.name(name))
            }
            TokenKind::Decimal(_) | TokenKind::Based { .. } | TokenKind::Real => "a number".into(),
            TokenKind::Text(_) => "a text".into(),
            TokenKind::Punct(punct) => {
                let bytes = punct.0.to_be_bytes();
                let text: String =
                    bytes.iter().filter(|b| **b != 0).map(|&b| char::from(b)).collect();
                format!("`{text}`")
            }
            TokenKind::Directive(_) | TokenKind::Newline => "a directive".into(),
            TokenKind::End => "the end of the source".into(),
        }
    }

    fn unexpected<T>(&self, wanted: &str) -> Result<T> {
        let message = format!("expected {wanted}, found {}", self.describe());
        Err(Diagnostic::error(self.span(), message))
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
            return Err(Diagnostic::error(self.span(), "the source is nested too deeply"));
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// Parses `f` once or more, with commas between.
    fn list<T>(&mut self, mut f: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut out = vec![f(self)?];
        while self.take_punct(",") {
            out.push(f(self)?);
        }
        Ok(out)
    }

    fn skip_to(&mut self, keywords: &[Symbol]) {
        loop {
            match self.kind() {
                TokenKind::End => return,
                TokenKind::Keyword(keyword) if keywords.contains(&keyword) => return,
                _ => self.advance(),
            }
        }
    }

    /// Skips `(* ... *)`, and returns which of the attributes with a meaning it has.
    fn attributes(&mut self) -> Result<Attributes> {
        let mut found = Attributes::default();
        while self.is_punct(0, "(") && self.is_punct(1, "*") && !self.is_punct(2, ")") {
            self.advance();
            while !(self.is_punct(0, "*") && self.is_punct(1, ")")) {
                if let TokenKind::Name(name) = self.kind() {
                    match self.names.name(name) {
                        "full_case" => found.full_case = true,
                        "parallel_case" => found.parallel_case = true,
                        "no_rw_check" => found.no_rw_check = true,
                        _ => {}
                    }
                }
                if matches!(self.kind(), TokenKind::End) {
                    return self.unexpected("`*)`");
                }
                self.advance();
            }
            self.advance();
            self.advance();
        }
        Ok(found)
    }
}
