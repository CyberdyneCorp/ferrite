//! Types and what declares them.

use ferrite_base::{Diagnostic, Span, Symbol};
use ferrite_ir::Bits;

use super::super::keyword as kw;
use super::super::token::TokenKind;
use super::super::tree::{
    Binary, DataType, EnumTree, Expr, ExprKind, Item, ItemKind, Range, StructTree, TypeKind,
};
use super::{Parser, Result};

/// The types with a fixed width.
fn integer(keyword: Symbol) -> Option<TypeKind> {
    let (width, signed, two_state) = match keyword {
        kw::INTEGER => (32, true, false),
        kw::TIME => (64, false, false),
        kw::BYTE => (8, true, true),
        kw::SHORTINT => (16, true, true),
        kw::INT => (32, true, true),
        kw::LONGINT => (64, true, true),
        _ => return None,
    };
    Some(TypeKind::Integer { width, signed, two_state })
}

impl Parser<'_> {
    /// The token after the brackets that start `ahead` tokens from here.
    pub(super) fn after_brackets(&self, mut ahead: usize) -> usize {
        while self.is_punct(ahead, "[") {
            let mut depth = 0;
            loop {
                if self.is_punct(ahead, "[") {
                    depth += 1;
                } else if self.is_punct(ahead, "]") {
                    depth -= 1;
                } else if matches!(self.token(ahead).kind, TokenKind::End) {
                    return ahead;
                }
                ahead += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        ahead
    }

    /// Whether the name of a type starts `ahead` tokens from here, with the name of what it declares
    /// behind it.
    pub(super) fn is_named_type(&self, ahead: usize) -> bool {
        let is_name = |at| matches!(self.token(at).kind, TokenKind::Name(_));
        let scoped = self.is_punct(ahead + 1, "::");
        let end = if scoped { ahead + 3 } else { ahead + 1 };
        is_name(ahead) && is_name(self.after_brackets(end))
    }

    /// Whether a keyword that starts a type stands `ahead` tokens from here.
    pub(super) fn is_type_keyword(&self, ahead: usize) -> bool {
        let TokenKind::Keyword(keyword) = self.token(ahead).kind else { return false };
        integer(keyword).is_some()
            || matches!(
                keyword,
                kw::LOGIC | kw::BIT | kw::ENUM | kw::STRUCT | kw::UNION | kw::STRING
            )
    }

    /// Whether a declaration with a type starts here.
    pub(super) fn is_type(&self) -> bool {
        self.is_type_keyword(0) || self.is_named_type(0)
    }

    /// A type, or only a sign and ranges.
    pub(super) fn data_type(&mut self) -> Result<DataType> {
        self.nested(Self::data_type_inner)
    }

    fn data_type_inner(&mut self) -> Result<DataType> {
        let mut kind = TypeKind::Implicit;
        match self.kind() {
            TokenKind::Name(name) => {
                self.advance();
                kind = if self.take_punct("::") {
                    TypeKind::Named(Some(name), self.expect_name()?)
                } else {
                    TypeKind::Named(None, name)
                };
            }
            TokenKind::Keyword(keyword) if self.is_type_keyword(0) => {
                self.advance();
                kind = match keyword {
                    kw::ENUM => TypeKind::Enum(Box::new(self.enumeration()?)),
                    kw::STRUCT => return self.structure(false),
                    kw::UNION => return self.structure(true),
                    kw::STRING => TypeKind::String,
                    _ => integer(keyword)
                        .unwrap_or(TypeKind::Vector { two_state: keyword == kw::BIT }),
                };
            }
            _ => {}
        }
        let signed = self.sign();
        Ok(DataType { kind, signed, ranges: self.ranges()? })
    }

    fn sign(&mut self) -> Option<bool> {
        if self.take_keyword(kw::SIGNED) {
            return Some(true);
        }
        self.take_keyword(kw::UNSIGNED).then_some(false)
    }

    fn ranges(&mut self) -> Result<Vec<Range>> {
        let mut ranges = Vec::new();
        while self.is_punct(0, "[") {
            ranges.push(self.range()?);
        }
        Ok(ranges)
    }

    /// Ranges after a name. A size alone counts from 0.
    pub(super) fn dimensions(&mut self) -> Result<Vec<Range>> {
        let mut dimensions = Vec::new();
        while self.is_punct(0, "[") {
            let at = self.at;
            self.advance();
            let size = self.expression()?;
            if !self.take_punct("]") {
                self.at = at;
                dimensions.push(self.range()?);
                continue;
            }
            let (span, depth) = (size.span, size.depth + 1);
            let number = |number| {
                let bits = Bits::from_u64(32, number);
                Expr { kind: ExprKind::Number { bits, signed: true }, span, depth: 1 }
            };
            let last = ExprKind::Binary(Binary::Sub, Box::new([size, number(1)]));
            dimensions.push((number(0), Expr { kind: last, span, depth }));
        }
        Ok(dimensions)
    }

    fn enumeration(&mut self) -> Result<EnumTree> {
        let base = if self.is_punct(0, "{") { None } else { Some(self.data_type()?) };
        self.expect_punct("{")?;
        let names = self.list(|parser| {
            let (name, span) = (parser.expect_name()?, parser.last_span());
            if parser.is_punct(0, "[") {
                let message = "a range of names in an enumeration is not supported";
                return Err(Diagnostic::error(span, message));
            }
            let value = if parser.take_punct("=") { Some(parser.expression()?) } else { None };
            Ok((name, value, span))
        })?;
        self.expect_punct("}")?;
        Ok(EnumTree { base, names })
    }

    fn structure(&mut self, union: bool) -> Result<DataType> {
        let start = self.last_span();
        let packed = self.take_keyword(kw::PACKED);
        if union && !packed {
            return Err(Diagnostic::error(start, "only packed unions can be synthesized"));
        }
        let signed = self.sign();
        self.expect_punct("{")?;
        let mut fields = Vec::new();
        while !self.take_punct("}") {
            let data_type = self.data_type()?;
            fields.push((data_type, self.list(Self::declarator)?));
            self.expect_punct(";")?;
        }
        if fields.is_empty() {
            return Err(Diagnostic::error(start, "this has no members"));
        }
        let tree = Box::new(StructTree { packed, fields });
        let kind = if union { TypeKind::Union(tree) } else { TypeKind::Struct(tree) };
        Ok(DataType { kind, signed, ranges: self.ranges()? })
    }

    pub(super) fn type_definition(&mut self) -> Result<ItemKind> {
        self.advance();
        let data_type = self.data_type()?;
        let name = self.declarator()?;
        self.expect_punct(";")?;
        if name.value.is_some() {
            return Err(Diagnostic::error(name.span, "a type has no value"));
        }
        Ok(ItemKind::Typedef(data_type, name))
    }

    /// `import package::name, package::*;`, or `export` with a name, which is also an import.
    pub(super) fn import(&mut self, items: &mut Vec<Item>) -> Result<()> {
        let export = self.is_keyword(kw::EXPORT);
        self.advance();
        if matches!(self.kind(), TokenKind::Text(_)) {
            let message = "functions in other languages cannot be synthesized";
            return Err(Diagnostic::error(self.span(), message));
        }
        loop {
            let start = self.span();
            if export && self.is_punct(0, "*") {
                return Err(Diagnostic::error(start, "an `export` needs names"));
            }
            let package = self.expect_name()?;
            self.expect_punct("::")?;
            if export && self.is_punct(0, "*") {
                return Err(Diagnostic::error(start, "an `export` needs names"));
            }
            let name = if self.take_punct("*") { None } else { Some(self.expect_name()?) };
            let span: Span = start.to(self.last_span());
            items.push(Item { kind: ItemKind::Import(package, name), span });
            if !self.take_punct(",") {
                return self.expect_punct(";");
            }
        }
    }
}
