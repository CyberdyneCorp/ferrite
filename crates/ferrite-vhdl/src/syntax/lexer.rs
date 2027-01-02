//! From characters to tokens.

use ferrite_base::{Diagnostic, Interner, Span};

use super::keyword::{self, is_keyword};
use super::literal;
use super::token::{Token, TokenKind};

/// Punctuation, the longest first.
const PUNCTS: &[&str] = &[
    "?<=", "?>=", "?/=", "=>", "**", ":=", "/=", ">=", "<=", "<>", "??", "?=", "?<", "?>", "?",
    "&", "(", ")", "*", "+", ",", "-", ".", "/", ":", ";", "<", "=", ">", "|", "'", "[", "]", "@",
];
/// What may stand before the quote of a bit string.
const BASES: &[&str] = &["b", "o", "x", "d", "ub", "uo", "ux", "sb", "so", "sx"];

type Result<T> = std::result::Result<T, Diagnostic>;

struct Lexer<'a> {
    text: &'a str,
    base: u32,
    at: usize,
    names: &'a mut Interner,
}

/// Splits a text into tokens, the last of which is the end.
pub(crate) fn tokens(text: &str, base: u32, names: &mut Interner) -> Result<Vec<Token>> {
    let mut lexer = Lexer { text, base, at: 0, names };
    let mut tokens: Vec<Token> = Vec::new();
    loop {
        lexer.skip_blanks()?;
        let start = lexer.at;
        let kind = lexer.next(tokens.last().map(|token| token.kind))?;
        tokens.push(Token { kind, span: lexer.span_from(start) });
        if kind == TokenKind::End {
            return Ok(tokens);
        }
    }
}

/// Whether a quote after this token begins an attribute, and not a character.
fn takes_attribute(before: Option<TokenKind>) -> bool {
    matches!(
        before,
        Some(
            TokenKind::Name(_)
                | TokenKind::Text(_)
                | TokenKind::Keyword(keyword::ALL)
                | TokenKind::Punct(")" | "]")
        )
    )
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> u8 {
        self.text.as_bytes().get(self.at + ahead).copied().unwrap_or(0)
    }

    fn take_while(&mut self, f: impl Fn(u8) -> bool) -> &str {
        let start = self.at;
        let rest = &self.text.as_bytes()[start..];
        self.at += rest.iter().position(|&byte| !f(byte)).unwrap_or(rest.len());
        &self.text[start..self.at]
    }

    fn span_from(&self, start: usize) -> Span {
        Span { lo: self.base + start as u32, hi: self.base + self.at as u32 }
    }

    fn fail<T>(&self, start: usize, message: impl Into<String>) -> Result<T> {
        Err(Diagnostic::error(self.span_from(start), message))
    }

    fn skip_blanks(&mut self) -> Result<()> {
        loop {
            match (self.peek(0), self.peek(1)) {
                (b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c, _) => self.at += 1,
                (b'-', b'-') => {
                    self.take_while(|byte| byte != b'\n');
                }
                (b'/', b'*') => {
                    let start = self.at;
                    self.at += 2;
                    let Some(len) = self.text[self.at..].find("*/") else {
                        return self.fail(start, "comment without end");
                    };
                    self.at += len + 2;
                }
                _ => return Ok(()),
            }
        }
    }

    fn next(&mut self, before: Option<TokenKind>) -> Result<TokenKind> {
        match self.peek(0) {
            _ if self.at >= self.text.len() => Ok(TokenKind::End),
            b'a'..=b'z' | b'A'..=b'Z' => self.word(),
            b'0'..=b'9' => self.number(),
            b'"' => {
                let text = self.quoted('"')?;
                Ok(TokenKind::Text(self.names.intern(&text)))
            }
            b'\\' => {
                // Such a name is never the same as one without backslashes.
                let text = self.quoted('\\')?;
                Ok(TokenKind::Name(self.names.intern(&format!("\\{text}\\"))))
            }
            b'\'' if !takes_attribute(before) => self.character(),
            _ => self.punct(),
        }
    }

    fn word(&mut self) -> Result<TokenKind> {
        let start = self.at;
        let word = self
            .take_while(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            .to_ascii_lowercase();
        if self.peek(0) == b'"' && BASES.contains(&word.as_str()) {
            return self.bit_string(start, None, &word);
        }
        let symbol = self.names.intern(&word);
        Ok(if is_keyword(symbol) { TokenKind::Keyword(symbol) } else { TokenKind::Name(symbol) })
    }

    fn bit_string(&mut self, start: usize, length: Option<i64>, base: &str) -> Result<TokenKind> {
        let text = self.quoted('"')?;
        match literal::bit_string(length, base, &text) {
            Ok(bits) => Ok(TokenKind::Text(self.names.intern(&bits))),
            Err(message) => self.fail(start, message),
        }
    }

    fn number(&mut self) -> Result<TokenKind> {
        let start = self.at;
        let digits = |byte: u8| byte.is_ascii_digit() || byte == b'_';
        let mut text = self.take_while(digits).to_owned();
        let mut base = 10;
        if self.peek(0) == b'#' {
            self.at += 1;
            base = text.parse().unwrap_or(0);
            text = self.take_while(|byte| byte.is_ascii_hexdigit() || byte == b'_').to_owned();
            if self.peek(0) != b'#' || !(2..=16).contains(&base) {
                return self.fail(start, "this is not a whole number with a base from 2 to 16");
            }
            self.at += 1;
        } else if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            self.at += 1;
            self.take_while(|byte| digits(byte) || byte == b'.');
            self.exponent(start)?;
            return Ok(TokenKind::Real);
        } else if let Some(prefix) = self.bit_string_base() {
            self.at += prefix.len();
            let length = literal::integer(&text, 10, 0);
            return self.bit_string(start, Some(length.unwrap_or(-1)), &prefix);
        }
        let exponent = self.exponent(start)?;
        match literal::integer(&text, base, exponent) {
            Some(value) => Ok(TokenKind::Integer(value)),
            None => self.fail(start, "this number is too large, or has a wrong digit"),
        }
    }

    /// The base of a bit string that starts here, after its length.
    fn bit_string_base(&self) -> Option<String> {
        let rest = &self.text.as_bytes()[self.at..];
        let len = rest.iter().take(3).position(|&byte| byte == b'"')?;
        let word = String::from_utf8_lossy(&rest[..len]).to_ascii_lowercase();
        BASES.contains(&word.as_str()).then_some(word)
    }

    fn exponent(&mut self, start: usize) -> Result<u32> {
        let sign = usize::from(matches!(self.peek(1), b'+' | b'-'));
        if !matches!(self.peek(0), b'e' | b'E') || !self.peek(1 + sign).is_ascii_digit() {
            return Ok(0);
        }
        let negative = self.peek(1) == b'-';
        self.at += 1 + sign;
        let digits = self.take_while(|byte| byte.is_ascii_digit());
        let value = digits.parse().unwrap_or(u32::MAX);
        if negative && value != 0 {
            return self.fail(start, "a whole number cannot have a negative exponent");
        }
        Ok(value)
    }

    /// Text up to a closing quote, which stands for itself if it is doubled.
    fn quoted(&mut self, quote: char) -> Result<String> {
        let start = self.at;
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.at..].chars().next().filter(|&c| c != '\n') else {
                return self.fail(start, "text without closing quote");
            };
            self.at += c.len_utf8();
            if c != quote {
                out.push(c);
            } else if self.peek(0) == quote as u8 {
                self.at += 1;
                out.push(quote);
            } else {
                return Ok(out);
            }
        }
    }

    /// A character between quotes. It keeps them as part of its name.
    fn character(&mut self) -> Result<TokenKind> {
        let start = self.at;
        let mut chars = self.text[start + 1..].chars();
        if let (Some(c), Some('\'')) = (chars.next(), chars.next()) {
            self.at += c.len_utf8() + 2;
            return Ok(TokenKind::Name(self.names.intern(&self.text[start..self.at])));
        }
        self.at += 1;
        self.fail(start, "expected one character between quotes")
    }

    fn punct(&mut self) -> Result<TokenKind> {
        let start = self.at;
        let rest = &self.text[start..];
        if let Some(text) = PUNCTS.iter().find(|text| rest.starts_with(**text)) {
            self.at += text.len();
            return Ok(TokenKind::Punct(text));
        }
        let c = rest.chars().next().unwrap_or('\0');
        self.at += c.len_utf8().min(rest.len());
        self.fail(start, format!("unexpected character {c:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_begin_characters_or_attributes() {
        let mut names = keyword::interner();
        let list = tokens("std_logic_vector'('1', a'LENGTH) X\"3\"", 0, &mut names).unwrap();
        let text = |kind| match kind {
            TokenKind::Name(name) | TokenKind::Text(name) => names.name(name).to_owned(),
            TokenKind::Punct(text) => text.to_owned(),
            _ => String::new(),
        };
        let list: Vec<String> = list.iter().map(|token| text(token.kind)).collect();
        let wanted =
            ["std_logic_vector", "'", "(", "'1'", ",", "a", "'", "length", ")", "0011", ""];
        assert_eq!(list, wanted);
    }
}
