//! Tokens.

use ferrite_base::{Span, Symbol};

/// Punctuation, as its characters in a number, the first in the highest byte.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Punct(pub(crate) u32);

impl Punct {
    pub(crate) fn text(self) -> String {
        self.0.to_be_bytes().iter().filter(|b| **b != 0).map(|&b| char::from(b)).collect()
    }
}

/// The [`Punct`] of up to four characters.
pub(crate) const fn p(text: &str) -> Punct {
    let bytes = text.as_bytes();
    let mut code = 0;
    let mut at = 0;
    while at < bytes.len() {
        code = code << 8 | bytes[at] as u32;
        at += 1;
    }
    Punct(code)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TokenKind {
    Name(Symbol),
    Keyword(Symbol),
    /// A name after `$`, which the symbol includes.
    System(Symbol),
    /// Decimal digits without a base.
    Decimal(Symbol),
    /// Digits with a base, as `'sh1f`. The symbol has the lower-case digits without underscores.
    Based {
        base: u8,
        signed: bool,
        digits: Symbol,
    },
    /// `'0`, `'1`, `'x` or `'z`, which takes its width from the surroundings.
    Fill(u8),
    /// A number with a point or an exponent.
    Real,
    /// Text between quotes, with escapes resolved.
    Text(Symbol),
    Punct(Punct),
    /// A quote after a backtick. Between two of them, a macro makes a text.
    Quote,
    /// A directive or macro name after a backtick.
    Directive(Symbol),
    /// End of a line, only while a directive is read.
    Newline,
    End,
}

impl TokenKind {
    /// The name, digits or text of a token that consists of nothing else.
    pub(crate) fn symbol(self) -> Option<Symbol> {
        match self {
            Self::Name(name)
            | Self::Keyword(name)
            | Self::System(name)
            | Self::Decimal(name)
            | Self::Text(name)
            | Self::Directive(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) span: Span,
}
