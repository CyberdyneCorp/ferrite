//! Types of variables and constants.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};
use ferrite_ir::Bits;

use super::{Elaborator, Entity, MAX_BITS, Result, ScopeId, error};
use crate::syntax::tree::{DataType, EnumTree, Expr, ExprKind, Range, StructTree, TypeKind};

#[derive(Clone, Debug)]
pub(super) struct Type {
    /// Number of bits, with all elements and members.
    pub(super) width: u32,
    pub(super) signed: bool,
    /// Whether its bits start as 0 and not as unknown.
    pub(super) two_state: bool,
    pub(super) shape: Shape,
}

#[derive(Clone, Debug)]
pub(super) enum Shape {
    /// One bit of a word.
    Bit,
    Bits {
        left: i64,
        right: i64,
    },
    Array {
        left: i64,
        right: i64,
        element: Rc<Type>,
        packed: bool,
    },
    Struct {
        fields: Vec<Field>,
        packed: bool,
        /// Whether all members share the same bits.
        union: bool,
    },
}

#[derive(Clone, Debug)]
pub(super) struct Field {
    pub(super) name: Symbol,
    /// Its lowest bit.
    pub(super) lo: u32,
    pub(super) data_type: Rc<Type>,
}

impl Type {
    /// A word with a range.
    pub(super) fn bits(left: i64, right: i64, signed: bool) -> Self {
        let width = left.abs_diff(right) as u32 + 1;
        Self { width, signed, two_state: false, shape: Shape::Bits { left, right } }
    }

    /// A word that counts its bits from 0.
    pub(super) fn word(width: u32, signed: bool) -> Self {
        Self::bits(i64::from(width) - 1, 0, signed)
    }

    pub(super) fn bit() -> Self {
        Self { width: 1, signed: false, two_state: false, shape: Shape::Bit }
    }

    pub(super) fn array(element: Rc<Self>, left: i64, right: i64, packed: bool) -> Self {
        Self {
            width: (left.abs_diff(right) as u32 + 1).saturating_mul(element.width),
            signed: false,
            two_state: element.two_state,
            shape: Shape::Array { left, right, element, packed },
        }
    }

    /// The bounds and the element of an array that is not one word.
    pub(super) fn unpacked(&self) -> Option<(i64, i64, &Rc<Self>)> {
        match &self.shape {
            Shape::Array { left, right, element, packed: false } => Some((*left, *right, element)),
            _ => None,
        }
    }

    /// What its bits are before the first assignment.
    pub(super) fn initial(&self) -> Bits {
        if self.two_state { Bits::zero(self.width) } else { Bits::unknown(self.width) }
    }

    /// The numbers that name its bits.
    pub(super) fn bit_range(&self) -> (i64, i64) {
        match self.shape {
            Shape::Bits { left, right } => (left, right),
            _ => (i64::from(self.width) - 1, 0),
        }
    }

    /// The bounds that an index or a system function refers to.
    pub(super) fn bounds(&self) -> (i64, i64) {
        match self.shape {
            Shape::Array { left, right, .. } => (left, right),
            _ => self.bit_range(),
        }
    }
}

impl Elaborator<'_> {
    /// Evaluates a type. This declares the names of an enumeration in it.
    pub(super) fn resolve(
        &mut self,
        tree: &DataType,
        scope: ScopeId,
        span: Span,
    ) -> Result<Rc<Type>> {
        let signed = tree.signed.unwrap_or(false);
        let word = match &tree.kind {
            TypeKind::Implicit => Type::word(1, signed),
            TypeKind::Vector { two_state } => {
                Type { two_state: *two_state, ..Type::word(1, signed) }
            }
            TypeKind::Integer { width, signed, two_state } => {
                let signed = tree.signed.unwrap_or(*signed);
                let word = Type { two_state: *two_state, ..Type::word(*width, signed) };
                return self.packed_array(Rc::new(word), &tree.ranges, scope);
            }
            TypeKind::String => return error(span, "a variable cannot be a `string`"),
            TypeKind::Named(package, name) => {
                let entity = match package {
                    Some(package) => self.find_scoped(*package, *name, span)?,
                    None => self.find(*name, scope, span)?,
                };
                let Entity::Type(named) = entity else {
                    return error(span, format!("`{}` is not a type", self.names.name(*name)));
                };
                return self.packed_array(named, &tree.ranges, scope);
            }
            TypeKind::Enum(tree_) => {
                let named = self.enumeration(tree_, scope, span)?;
                return self.packed_array(named, &tree.ranges, scope);
            }
            TypeKind::Struct(fields) => {
                let named = self.structure(fields, signed, scope, span)?;
                return self.packed_array(named, &tree.ranges, scope);
            }
            TypeKind::Union(fields) => {
                let named = self.union(fields, signed, scope, span)?;
                return self.packed_array(named, &tree.ranges, scope);
            }
        };
        // The last range is that of the bits.
        let Some((range, outer)) = tree.ranges.split_last() else { return Ok(Rc::new(word)) };
        let (left, right) = self.range(range, scope)?;
        self.width_of((left, right), range.0.span)?;
        let bits = Type { two_state: word.two_state, ..Type::bits(left, right, signed) };
        let array = self.packed_array(Rc::new(bits), outer, scope)?;
        if signed && !outer.is_empty() {
            return Ok(Rc::new(Type { signed, ..(*array).clone() }));
        }
        Ok(array)
    }

    fn packed_array(
        &mut self,
        element: Rc<Type>,
        ranges: &[Range],
        scope: ScopeId,
    ) -> Result<Rc<Type>> {
        if let (Some((_, _, _)), Some(range)) = (element.unpacked(), ranges.first()) {
            return error(range.0.span, "a packed array needs packed elements");
        }
        self.array(element, ranges, true, scope)
    }

    /// An array with ranges, the outermost first.
    pub(super) fn array(
        &mut self,
        mut element: Rc<Type>,
        ranges: &[Range],
        packed: bool,
        scope: ScopeId,
    ) -> Result<Rc<Type>> {
        for range in ranges.iter().rev() {
            let (left, right) = self.range(range, scope)?;
            let count = u64::from(self.width_of((left, right), range.0.span)?);
            if count.saturating_mul(u64::from(element.width)) > MAX_BITS {
                return error(range.0.span, "this array is too large to become registers");
            }
            element = Rc::new(Type::array(element, left, right, packed));
        }
        Ok(element)
    }

    fn range(&mut self, range: &Range, scope: ScopeId) -> Result<(i64, i64)> {
        Ok((self.integer(&range.0, scope)?, self.integer(&range.1, scope)?))
    }

    fn width_of(&self, (left, right): (i64, i64), span: Span) -> Result<u32> {
        let width = left.abs_diff(right).saturating_add(1);
        if width > MAX_BITS {
            return error(span, "this range is too large");
        }
        Ok(width as u32)
    }

    fn enumeration(&mut self, tree: &EnumTree, scope: ScopeId, span: Span) -> Result<Rc<Type>> {
        let base = match &tree.base {
            Some(base) => self.resolve(base, scope, span)?,
            None => Rc::new(Type { two_state: true, ..Type::word(32, true) }),
        };
        let mut next = Bits::zero(base.width);
        let mut seen: Vec<Bits> = Vec::new();
        for (name, value, span) in &tree.names {
            if let Some(value) = value {
                let value = self.typed(value, scope, &base)?;
                let Some(bits) = self.out.graph.constant_of(value) else {
                    return error(*span, "this must be constant");
                };
                next = bits.clone();
            }
            if seen.contains(&next) {
                let name = self.names.name(*name);
                return error(*span, format!("`{name}` has the value of another name"));
            }
            let entity = Entity::Constant { bits: next.clone(), data_type: base.clone() };
            self.declare(scope, *name, entity, *span)?;
            seen.push(next.clone());
            next = next.add(&Bits::from_u64(base.width, 1));
        }
        Ok(base)
    }

    /// The members with their types, in order.
    fn members(
        &mut self,
        tree: &StructTree,
        scope: ScopeId,
        span: Span,
    ) -> Result<Vec<(Symbol, Rc<Type>, Span)>> {
        let mut members: Vec<(Symbol, Rc<Type>, Span)> = Vec::new();
        for (data_type, names) in &tree.fields {
            let data_type = self.resolve(data_type, scope, span)?;
            for name in names {
                if name.value.is_some() {
                    return error(name.span, "a member with a value of its own is not supported");
                }
                if tree.packed && (!name.dimensions.is_empty() || data_type.unpacked().is_some()) {
                    return error(name.span, "an array in something packed must be packed");
                }
                if members.iter().any(|(other, ..)| *other == name.name) {
                    let name_ = self.names.name(name.name);
                    return error(name.span, format!("`{name_}` is declared twice"));
                }
                let data_type = self.array(data_type.clone(), &name.dimensions, false, scope)?;
                members.push((name.name, data_type, name.span));
            }
        }
        Ok(members)
    }

    fn structure(
        &mut self,
        tree: &StructTree,
        signed: bool,
        scope: ScopeId,
        span: Span,
    ) -> Result<Rc<Type>> {
        let (mut fields, mut width, mut two_state) = (Vec::new(), 0u64, true);
        // The first member has the highest bits.
        for (name, data_type, span) in self.members(tree, scope, span)?.into_iter().rev() {
            fields.push(Field { name, lo: width as u32, data_type: data_type.clone() });
            width += u64::from(data_type.width);
            two_state &= data_type.two_state;
            if width > MAX_BITS {
                return error(span, "this structure is too large");
            }
        }
        fields.reverse();
        let shape = Shape::Struct { fields, packed: tree.packed, union: false };
        Ok(Rc::new(Type { width: width as u32, signed, two_state, shape }))
    }

    fn union(
        &mut self,
        tree: &StructTree,
        signed: bool,
        scope: ScopeId,
        span: Span,
    ) -> Result<Rc<Type>> {
        let members = self.members(tree, scope, span)?;
        let width = members.first().map_or(1, |(_, data_type, _)| data_type.width);
        if let Some((.., span)) = members.iter().find(|(_, other, _)| other.width != width) {
            return error(*span, "the members of a packed union must have the same width");
        }
        let two_state = members.iter().all(|(_, data_type, _)| data_type.two_state);
        let fields =
            members.into_iter().map(|(name, data_type, _)| Field { name, lo: 0, data_type });
        let shape = Shape::Struct { fields: fields.collect(), packed: true, union: true };
        Ok(Rc::new(Type { width, signed, two_state, shape }))
    }

    /// The type that an expression names, or `None` if it is a value.
    pub(super) fn named_type(&mut self, expr: &Expr, scope: ScopeId) -> Result<Option<Rc<Type>>> {
        match &expr.kind {
            ExprKind::Type(tree) => self.resolve(tree, scope, expr.span).map(Some),
            ExprKind::Name(name) => Ok(match self.lookup(*name, scope) {
                Some(Entity::Type(named)) => Some(named.clone()),
                _ => None,
            }),
            ExprKind::Scoped(package, name) => {
                Ok(match self.find_scoped(*package, *name, expr.span)? {
                    Entity::Type(named) => Some(named),
                    _ => None,
                })
            }
            // A range after the name of a type makes an array of it.
            ExprKind::Range(parts) => {
                let Some(element) = self.named_type(&parts[0], scope)? else { return Ok(None) };
                let bounds = (self.integer(&parts[1], scope)?, self.integer(&parts[2], scope)?);
                let count = self.width_of(bounds, expr.span)?;
                if u64::from(count) * u64::from(element.width) > MAX_BITS {
                    return error(expr.span, "this range is too large");
                }
                Ok(Some(Rc::new(Type::array(element, bounds.0, bounds.1, true))))
            }
            _ => Ok(None),
        }
    }
}
