//! Groups and attributes.

use std::fmt;

/// Why a library cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibertyError {
    /// Line of the problem, from 1.
    pub line: usize,
    /// What it is.
    pub message: String,
}

impl fmt::Display for LibertyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for LibertyError {}

/// `kind(name) { ... }`
#[derive(Debug, Default)]
pub(crate) struct Group<'a> {
    pub(crate) kind: &'a str,
    pub(crate) names: Vec<&'a str>,
    pub(crate) attributes: Vec<(&'a str, &'a str)>,
    pub(crate) groups: Vec<Group<'a>>,
}

impl<'a> Group<'a> {
    pub(crate) fn attribute(&self, name: &str) -> Option<&'a str> {
        self.attributes.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
    }

    pub(crate) fn groups_of<'b>(&'b self, kind: &'b str) -> impl Iterator<Item = &'b Group<'a>> {
        self.groups.iter().filter(move |group| group.kind == kind)
    }
}

/// Groups that mapping reads. Others are skipped without storing them.
const KINDS: &[&str] = &[
    "library",
    "cell",
    "pin",
    "ff",
    "latch",
    "statetable",
    "ff_bank",
    "bus",
    "timing",
    "cell_rise",
    "cell_fall",
    "rise_transition",
    "fall_transition",
    "rise_constraint",
    "fall_constraint",
    "lu_table_template",
    "wire_load",
];
/// Attributes with values in parentheses that timing reads. They are kept as they are in the file.
const LISTS: &[&str] = &["index_1", "index_2", "values", "capacitive_load_unit", "fanout_length"];
/// Groups inside groups.
const MAX_DEPTH: usize = 32;

pub(crate) struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T, LibertyError> {
        let before = &self.text.as_bytes()[..self.at.min(self.text.len())];
        let line = before.iter().filter(|&&byte| byte == b'\n').count() + 1;
        Err(LibertyError { line, message: message.into() })
    }

    fn peek(&mut self) -> u8 {
        let bytes = self.text.as_bytes();
        loop {
            match bytes.get(self.at) {
                Some(b' ' | b'\t' | b'\r' | b'\n' | b'\\') => self.at += 1,
                Some(b'/') if bytes.get(self.at + 1) == Some(&b'*') => {
                    let end = self.text[self.at + 2..].find("*/");
                    self.at = end.map_or(bytes.len(), |len| self.at + len + 4);
                }
                Some(b'/') if bytes.get(self.at + 1) == Some(&b'/') => {
                    let end = self.text[self.at..].find('\n');
                    self.at = end.map_or(bytes.len(), |len| self.at + len);
                }
                Some(&byte) => return byte,
                None => return 0,
            }
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        let found = self.peek() == byte;
        self.at += usize::from(found);
        found
    }

    fn word(&mut self) -> Result<&'a str, LibertyError> {
        if self.peek() == b'"' {
            let start = self.at + 1;
            let Some(len) = self.text[start..].find('"') else {
                return self.fail("text without closing quote");
            };
            self.at = start + len + 1;
            return Ok(&self.text[start..start + len]);
        }
        let start = self.at;
        let rest = &self.text.as_bytes()[start..];
        let stops = |byte: &u8| byte.is_ascii_whitespace() || b"(){};:,\"".contains(byte);
        let len = rest.iter().position(stops).unwrap_or(rest.len());
        if len == 0 {
            return self.fail("expected a name or value");
        }
        self.at += len;
        Ok(&self.text[start..start + len])
    }

    /// Reads the outermost group.
    pub(crate) fn file(&mut self) -> Result<Group<'a>, LibertyError> {
        let mut outer = Group::default();
        self.entry(&mut outer, 0)?;
        match outer.groups.pop() {
            Some(library) if library.kind == "library" => Ok(library),
            _ => self.fail("expected `library (...) { ... }`"),
        }
    }

    fn entry(&mut self, group: &mut Group<'a>, depth: usize) -> Result<(), LibertyError> {
        let name = self.word()?;
        if self.take(b':') {
            let value = self.value()?;
            group.attributes.push((name, value));
            return Ok(());
        }
        if !self.take(b'(') {
            return self.fail(format!("expected `:` or `(` after `{name}`"));
        }
        if LISTS.contains(&name) {
            let rest = &self.text[self.at..];
            let Some(len) = rest.find(')') else { return self.fail("expected `)`") };
            group.attributes.push((name, &rest[..len]));
            self.at += len + 1;
            self.take(b';');
            return Ok(());
        }
        let mut names = Vec::new();
        while !self.take(b')') {
            if !self.take(b',') {
                names.push(self.word()?);
            }
        }
        if !self.take(b'{') {
            self.take(b';');
            return Ok(());
        }
        if !KINDS.contains(&name) {
            return self.skip_group();
        }
        if depth >= MAX_DEPTH {
            return self.fail("groups are nested too deeply");
        }
        let mut inner = Group { kind: name, names, ..Group::default() };
        while !self.take(b'}') {
            if self.peek() == 0 {
                return self.fail("the end of a group is missing");
            }
            if !self.take(b';') {
                self.entry(&mut inner, depth + 1)?;
            }
        }
        group.groups.push(inner);
        Ok(())
    }

    /// A value up to the semicolon or the end of the line, as some files have expressions there.
    fn value(&mut self) -> Result<&'a str, LibertyError> {
        if self.peek() == b'"' {
            let value = self.word()?;
            self.take(b';');
            return Ok(value);
        }
        let rest = &self.text[self.at..];
        let len = rest.find([';', '\n', '}']).unwrap_or(rest.len());
        self.at += len;
        self.take(b';');
        Ok(rest[..len].trim())
    }

    fn skip_group(&mut self) -> Result<(), LibertyError> {
        let mut depth = 1;
        let mut quoted = false;
        for (at, byte) in self.text.as_bytes()[self.at..].iter().enumerate() {
            match byte {
                b'"' => quoted = !quoted,
                b'{' if !quoted => depth += 1,
                b'}' if !quoted => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                self.at += at + 1;
                return Ok(());
            }
        }
        self.fail("the end of a group is missing")
    }
}
