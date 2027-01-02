//! From characters to tokens, without directives.

use std::sync::Arc;

use ferrite_base::{Diagnostic, Interner, Span};

use super::keyword::{self, is_keyword};
use super::token::{Punct, Token, TokenKind, p};

/// Punctuation that only SystemVerilog has, the longest first.
const SYSTEM_PUNCTS: &[&str] = &[
    "<<<=", ">>>=", "<<=", ">>=", "==?", "!=?", "<->", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
    "^=", "++", "--", "::", "'{",
];
/// Punctuation with more than one character, the longest first.
const LONG_PUNCTS: &[&str] = &[
    "<<<", ">>>", "===", "!==", "&&&", "<<", ">>", "==", "!=", "<=", ">=", "&&", "||", "~&", "~|",
    "~^", "^~", "**", "+:", "-:", "->", "=>", "*>",
];

pub(crate) struct Lexer {
    text: Arc<str>,
    base: u32,
    at: usize,
    /// Whether the text is SystemVerilog.
    system: bool,
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

fn is_fill(byte: u8) -> bool {
    matches!(byte, b'0' | b'1' | b'x' | b'X' | b'z' | b'Z')
}

impl Lexer {
    pub(crate) fn new(text: Arc<str>, base: u32, system: bool) -> Self {
        Self { text, base, at: 0, system }
    }

    fn peek(&self, ahead: usize) -> u8 {
        self.text.as_bytes().get(self.at + ahead).copied().unwrap_or(0)
    }

    fn take_while(&mut self, f: impl Fn(u8) -> bool) -> std::ops::Range<usize> {
        let start = self.at;
        let rest = &self.text.as_bytes()[start..];
        self.at += rest.iter().position(|&byte| !f(byte)).unwrap_or(rest.len());
        start..self.at
    }

    fn span_from(&self, start: usize) -> Span {
        Span { lo: self.base + start as u32, hi: self.base + self.at as u32 }
    }

    /// Skips blanks and comments. Returns whether a line ended outside of a comment.
    fn skip_blanks(&mut self, stop_at_newline: bool) -> Result<bool, Diagnostic> {
        loop {
            match (self.peek(0), self.peek(1)) {
                (b'\n', _) if stop_at_newline => return Ok(true),
                (b' ' | b'\t' | b'\r' | b'\n' | 0x0c, _) => self.at += 1,
                // A backslash before the end of the line continues a directive.
                (b'\\', b'\n') if stop_at_newline => self.at += 2,
                (b'\\', b'\r') if stop_at_newline && self.peek(2) == b'\n' => self.at += 3,
                (b'/', b'/') => {
                    self.take_while(|byte| byte != b'\n');
                }
                (b'/', b'*') => self.skip_comment()?,
                _ => return Ok(false),
            }
        }
    }

    fn skip_comment(&mut self) -> Result<(), Diagnostic> {
        let start = self.at;
        let Some(len) = self.text[start + 2..].find("*/") else {
            self.at = self.text.len();
            let span = Span { lo: self.base + start as u32, hi: self.base + start as u32 + 2 };
            return Err(Diagnostic::error(span, "comment without end"));
        };
        self.at = start + len + 4;
        Ok(())
    }

    /// Reads a token. With `lines`, the end of a line is one too.
    pub(crate) fn next(&mut self, names: &mut Interner, lines: bool) -> Result<Token, Diagnostic> {
        if self.skip_blanks(lines)? {
            let start = self.at;
            self.at += 1;
            return Ok(Token { kind: TokenKind::Newline, span: self.span_from(start) });
        }
        let start = self.at;
        let kind = match self.peek(0) {
            _ if start >= self.text.len() => TokenKind::End,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let symbol = self.word(names);
                if is_keyword(symbol, self.system) {
                    // In SystemVerilog both words mean the same.
                    let same = self.system && symbol == keyword::REG;
                    TokenKind::Keyword(if same { keyword::LOGIC } else { symbol })
                } else {
                    TokenKind::Name(symbol)
                }
            }
            b'0'..=b'9' => self.decimal(names),
            b'\'' if self.system && matches!(self.peek(1), b'(' | b'{') => self.punct()?,
            b'\'' if self.system && is_fill(self.peek(1)) => {
                self.at += 2;
                TokenKind::Fill(self.text.as_bytes()[self.at - 1].to_ascii_lowercase())
            }
            b'\'' => self.based(names)?,
            b'"' => self.string(names)?,
            b'\\' => {
                self.at += 1;
                let range = self.take_while(|byte| !byte.is_ascii_whitespace());
                TokenKind::Name(names.intern(&self.text[range]))
            }
            b'$' if is_word(self.peek(1)) => TokenKind::System(self.word(names)),
            b'`' if self.peek(1) == b'`' => {
                self.at += 2;
                TokenKind::Punct(p("``"))
            }
            b'`' if self.peek(1) == b'"' => {
                self.at += 2;
                TokenKind::Quote
            }
            b'`' => {
                self.at += 1;
                TokenKind::Directive(self.word(names))
            }
            _ => self.punct()?,
        };
        Ok(Token { kind, span: self.span_from(start) })
    }

    fn word(&mut self, names: &mut Interner) -> ferrite_base::Symbol {
        let range = self.take_while(is_word);
        names.intern(&self.text[range])
    }

    fn decimal(&mut self, names: &mut Interner) -> TokenKind {
        let digits = |byte: u8| byte.is_ascii_digit() || byte == b'_';
        let range = self.take_while(digits);
        let mut real = false;
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            self.at += 1;
            self.take_while(digits);
            real = true;
        }
        let sign = usize::from(matches!(self.peek(1), b'+' | b'-'));
        if matches!(self.peek(0), b'e' | b'E') && self.peek(1 + sign).is_ascii_digit() {
            self.at += 1 + sign;
            self.take_while(digits);
            real = true;
        }
        if real {
            return TokenKind::Real;
        }
        TokenKind::Decimal(names.intern(&self.text[range].replace('_', "")))
    }

    fn based(&mut self, names: &mut Interner) -> Result<TokenKind, Diagnostic> {
        let start = self.at;
        self.at += 1;
        let signed = matches!(self.peek(0), b's' | b'S');
        self.at += usize::from(signed);
        let base = self.peek(0).to_ascii_lowercase();
        if !matches!(base, b'b' | b'o' | b'd' | b'h') {
            return Err(Diagnostic::error(self.span_from(start), "expected b, o, d or h after '"));
        }
        self.at += 1;
        self.take_while(|byte| matches!(byte, b' ' | b'\t'));
        let range = self.take_while(|byte| {
            byte.is_ascii_hexdigit() || matches!(byte, b'x' | b'X' | b'z' | b'Z' | b'?' | b'_')
        });
        let digits = self.text[range].replace('_', "").to_ascii_lowercase();
        // Without digits here, a macro may bring them. The parser finds out.
        Ok(TokenKind::Based { base, signed, digits: names.intern(&digits) })
    }

    fn string(&mut self, names: &mut Interner) -> Result<TokenKind, Diagnostic> {
        let start = self.at;
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.at..].chars().next().filter(|&c| c != '\n') else {
                return Err(Diagnostic::error(self.span_from(start), "text without closing quote"));
            };
            self.at += c.len_utf8();
            match c {
                '"' => return Ok(TokenKind::Text(names.intern(&out))),
                '\\' => self.escape(&mut out),
                _ => out.push(c),
            }
        }
    }

    fn escape(&mut self, out: &mut String) {
        let octal = self.text.as_bytes()[self.at..]
            .iter()
            .take(3)
            .take_while(|byte| (b'0'..=b'7').contains(*byte))
            .count();
        if octal > 0 {
            let code = u32::from_str_radix(&self.text[self.at..self.at + octal], 8).unwrap_or(0);
            out.push(char::from((code & 0xff) as u8));
            self.at += octal;
            return;
        }
        let Some(c) = self.text[self.at..].chars().next() else { return };
        self.at += c.len_utf8();
        match c {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '\n' => {}
            _ => out.push(c),
        }
    }

    fn punct(&mut self) -> Result<TokenKind, Diagnostic> {
        let start = self.at;
        let rest = &self.text[start..];
        let system: &[&str] = if self.system { SYSTEM_PUNCTS } else { &[] };
        if let Some(text) = system.iter().chain(LONG_PUNCTS).find(|text| rest.starts_with(**text)) {
            self.at += text.len();
            return Ok(TokenKind::Punct(p(text)));
        }
        let c = rest.chars().next().unwrap_or('\0');
        self.at += c.len_utf8();
        if c.is_ascii_punctuation() {
            return Ok(TokenKind::Punct(Punct(c as u32)));
        }
        Err(Diagnostic::error(self.span_from(start), format!("unexpected character {c:?}")))
    }
}
