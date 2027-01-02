//! Tokens.

use ferrite_base::{Span, Symbol};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TokenKind {
    /// A name in lower case, or a character between quotes, which also names a value.
    Name(Symbol),
    Keyword(Symbol),
    Integer(i64),
    Real,
    /// Text between quotes. Bit strings such as `x"1f"` are written out.
    Text(Symbol),
    /// One or two characters.
    Punct(&'static str),
    End,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) span: Span,
}
