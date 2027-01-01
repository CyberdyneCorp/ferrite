//! Source texts, and positions in them.

use std::sync::Arc;

/// A range of positions. Positions are unique over all files of a [`SourceMap`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    /// First position.
    pub lo: u32,
    /// Position after the last one.
    pub hi: u32,
}

impl Span {
    /// The smallest span that covers both.
    #[must_use]
    pub fn to(self, other: Self) -> Self {
        Self { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }
}

/// A position for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location<'a> {
    /// Name of the file.
    pub file: &'a str,
    /// Line, from 1.
    pub line: usize,
    /// Column in characters, from 1.
    pub column: usize,
    /// Text of the line.
    pub text: &'a str,
}

#[derive(Debug)]
struct SourceFile {
    name: String,
    text: Arc<str>,
    base: u32,
}

/// All source texts of a run.
#[derive(Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
}

impl SourceMap {
    /// Adds a text and returns it with the position of its first byte, or `None` when all texts
    /// together exceed 4 GiB.
    pub fn add(&mut self, name: &str, text: String) -> Option<(Arc<str>, u32)> {
        let base = self.files.last().map_or(0, |file| file.base + file.text.len() as u32 + 1);
        let len = u32::try_from(text.len()).ok()?;
        base.checked_add(len)?.checked_add(1)?;
        let text: Arc<str> = text.into();
        self.files.push(SourceFile { name: name.to_owned(), text: text.clone(), base });
        Some((text, base))
    }

    /// Finds the file, line and column of a position.
    #[must_use]
    pub fn locate(&self, position: u32) -> Option<Location<'_>> {
        let index = self.files.partition_point(|file| file.base <= position).checked_sub(1)?;
        let file = &self.files[index];
        let mut offset = ((position - file.base) as usize).min(file.text.len());
        while !file.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let before = &file.text[..offset];
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        let end = file.text[offset..].find('\n').map_or(file.text.len(), |at| offset + at);
        Some(Location {
            file: &file.name,
            line: before.bytes().filter(|&byte| byte == b'\n').count() + 1,
            column: before[start..].chars().count() + 1,
            text: file.text[start..end].trim_end(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_positions_in_several_files() {
        let mut map = SourceMap::default();
        map.add("a.v", "one\ntwo\n".into()).unwrap();
        let (_, base) = map.add("b.v", "é x\nlast".into()).unwrap();
        let first = map.locate(5).unwrap();
        assert_eq!((first.file, first.line, first.column, first.text), ("a.v", 2, 2, "two"));
        let second = map.locate(base + 3).unwrap();
        assert_eq!((second.file, second.line, second.column), ("b.v", 1, 3));
        assert_eq!(map.locate(u32::MAX).unwrap().text, "last");
    }
}
