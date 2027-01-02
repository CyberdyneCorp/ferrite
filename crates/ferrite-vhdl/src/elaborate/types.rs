//! Types, and how their values become bits.
//!
//! A vector of bits has its leftmost element in the highest bit. Arrays of anything wider have the
//! element with the lowest index in the lowest bits, so that the index of a memory is its address.
//! The first field of a record is the lowest one.

use std::rc::Rc;

use ferrite_base::Symbol;
use ferrite_ir::Bits;

/// The range of an array or of an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bounds {
    pub(super) left: i64,
    pub(super) right: i64,
    pub(super) descending: bool,
}

impl Bounds {
    pub(super) fn up_to(count: u32) -> Self {
        Self { left: 0, right: i64::from(count) - 1, descending: false }
    }

    pub(super) fn down_from(count: u32) -> Self {
        Self { left: i64::from(count) - 1, right: 0, descending: true }
    }

    pub(super) fn low(self) -> i64 {
        if self.descending { self.right } else { self.left }
    }

    pub(super) fn high(self) -> i64 {
        if self.descending { self.left } else { self.right }
    }

    /// Number of elements. A range in the wrong direction has none.
    pub(super) fn count(self) -> u64 {
        u64::try_from(self.high().saturating_sub(self.low()).saturating_add(1)).unwrap_or(0)
    }

    pub(super) fn contains(self, index: i64) -> bool {
        (self.low()..=self.high()).contains(&index)
    }

    pub(super) fn indices(self) -> impl Iterator<Item = i64> {
        let (left, descending) = (self.left, self.descending);
        (0..self.count() as i64).map(move |at| if descending { left - at } else { left + at })
    }

    pub(super) fn reversed(self) -> Self {
        Self { left: self.right, right: self.left, descending: !self.descending }
    }
}

/// How the values of an enumeration become bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Encoding {
    /// The number of the value.
    Number,
    /// `std_ulogic`, in one bit.
    Logic,
}

#[derive(Debug)]
pub(super) struct Enumeration {
    pub(super) name: String,
    pub(super) literals: Vec<Symbol>,
    pub(super) encoding: Encoding,
}

impl Enumeration {
    pub(super) fn width(&self) -> u32 {
        match self.encoding {
            Encoding::Logic => 1,
            Encoding::Number => bits_for(self.literals.len().saturating_sub(1) as u64),
        }
    }
}

/// What all subtypes of an array type share.
#[derive(Debug)]
pub(super) struct ArrayBase {
    pub(super) name: String,
    /// Type of the index.
    pub(super) index: Type,
    pub(super) kind: ArrayKind,
}

/// Arrays with operations of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArrayKind {
    /// `std_ulogic_vector`, of which `std_logic_vector` is a subtype.
    Logic,
    Unsigned,
    Signed,
    Other,
}

#[derive(Debug)]
pub(super) struct Field {
    pub(super) name: Symbol,
    pub(super) ty: Type,
    pub(super) lo: u32,
}

#[derive(Debug)]
pub(super) struct Record {
    pub(super) name: String,
    pub(super) fields: Vec<Field>,
    pub(super) width: u32,
}

/// What all subtypes of an integer type share.
#[derive(Debug)]
pub(super) struct IntegerBase {
    pub(super) name: String,
}

#[derive(Clone, Debug)]
pub(super) enum Type {
    Enumeration(Rc<Enumeration>),
    /// Without a base for numbers in the source, which fit every integer type.
    Integer {
        base: Option<Rc<IntegerBase>>,
        low: i64,
        high: i64,
    },
    /// Without bounds if each object chooses them.
    Array {
        base: Rc<ArrayBase>,
        bounds: Option<Bounds>,
        element: Rc<Type>,
    },
    Record(Rc<Record>),
}

/// Bits of an unsigned number. Even a zero has one.
fn bits_for(number: u64) -> u32 {
    (64 - number.leading_zeros()).max(1)
}

/// Width of the numbers from `low` to `high`, and whether they are signed.
pub(super) fn integer_shape(low: i64, high: i64) -> (u32, bool) {
    if low >= 0 {
        return (bits_for(high.max(0) as u64), false);
    }
    let magnitude = bits_for(low.unsigned_abs() - 1).max(bits_for(high.max(0) as u64));
    let zero = low == -1 && high <= 0;
    (if zero { 1 } else { magnitude + 1 }, true)
}

/// The numbers that a word can hold.
pub(super) fn integer_limits(width: u32, signed: bool) -> (i64, i64) {
    if signed { (-(1 << (width - 1)), (1 << (width - 1)) - 1) } else { (0, (1 << width) - 1) }
}

impl Type {
    /// A number that fits every integer type.
    pub(super) fn universal(low: i64, high: i64) -> Self {
        Self::Integer { base: None, low, high }
    }

    /// Number of bits. `None` if it has no bounds.
    pub(super) fn width(&self) -> Option<u64> {
        match self {
            Self::Enumeration(info) => Some(info.width().into()),
            Self::Integer { low, high, .. } => Some(integer_shape(*low, *high).0.into()),
            Self::Array { bounds, element, .. } => {
                Some(bounds.as_ref()?.count().saturating_mul(element.width()?))
            }
            Self::Record(record) => Some(record.width.into()),
        }
    }

    pub(super) fn is_signed(&self) -> bool {
        matches!(self, Self::Integer { low, .. } if *low < 0)
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Enumeration(info) => &info.name,
            Self::Integer { base, .. } => base.as_ref().map_or("integer", |base| &base.name),
            Self::Array { base, .. } => &base.name,
            Self::Record(record) => &record.name,
        }
    }

    pub(super) fn has_same_base(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Enumeration(a), Self::Enumeration(b)) => Rc::ptr_eq(a, b),
            (Self::Integer { base: Some(a), .. }, Self::Integer { base: Some(b), .. }) => {
                Rc::ptr_eq(a, b)
            }
            (Self::Integer { .. }, Self::Integer { .. }) => true,
            (Self::Array { base: a, .. }, Self::Array { base: b, .. }) => Rc::ptr_eq(a, b),
            (Self::Record(a), Self::Record(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    pub(super) fn bounds(&self) -> Option<Bounds> {
        match self {
            Self::Array { bounds, .. } => *bounds,
            _ => None,
        }
    }

    pub(super) fn array_kind(&self) -> Option<ArrayKind> {
        match self {
            Self::Array { base, .. } => Some(base.kind),
            _ => None,
        }
    }

    pub(super) fn element(&self) -> Option<&Self> {
        match self {
            Self::Array { element, .. } => Some(element),
            _ => None,
        }
    }

    /// The same array type with other bounds.
    pub(super) fn with_bounds(&self, new: Option<Bounds>) -> Self {
        match self {
            Self::Array { base, element, .. } => {
                Self::Array { base: base.clone(), bounds: new, element: element.clone() }
            }
            other => other.clone(),
        }
    }

    pub(super) fn is_integer(&self) -> bool {
        matches!(self, Self::Integer { .. })
    }

    /// `std_ulogic`, `bit`, `boolean` or another type with two values.
    pub(super) fn is_bit(&self) -> bool {
        matches!(self, Self::Enumeration(info) if info.width() == 1)
    }

    pub(super) fn is_logic(&self) -> bool {
        matches!(self, Self::Enumeration(info) if info.encoding == Encoding::Logic)
    }

    /// Whether it is an array of bits, whose leftmost element is the highest bit.
    pub(super) fn is_vector(&self) -> bool {
        self.element().is_some_and(Self::is_bit)
    }

    /// Whether it is an array of words.
    pub(super) fn is_memory(&self) -> bool {
        self.element().is_some_and(|element| !element.is_bit())
    }

    /// The bits of a literal of an enumeration.
    pub(super) fn literal_bits(info: &Enumeration, position: usize) -> Bits {
        match info.encoding {
            Encoding::Number => Bits::from_u64(info.width(), position as u64),
            Encoding::Logic => {
                let mut bits = Bits::unknown(1);
                match position {
                    LOGIC_ZERO => bits.set(0, Some(false)),
                    LOGIC_ONE => bits.set(0, Some(true)),
                    _ => {}
                }
                bits
            }
        }
    }

    /// Where GHDL has a bit: there, all arrays have their leftmost element in the highest bits.
    pub(super) fn place_in_ghdl(&self, bit: u32) -> u32 {
        match self {
            Self::Array { bounds: Some(bounds), element, .. } if self.is_memory() => {
                let width = element.width().unwrap_or(1).max(1) as u32;
                let (number, inside) = (bit / width, element.place_in_ghdl(bit % width));
                let count = bounds.count() as u32;
                let number = if bounds.descending { number } else { count - 1 - number };
                number * width + inside
            }
            Self::Record(record) => {
                let field = record.fields.iter().rev().find(|field| field.lo <= bit);
                field.map_or(bit, |field| field.lo + field.ty.place_in_ghdl(bit - field.lo))
            }
            _ => bit,
        }
    }
}

/// Numbers of `'0'`, `'1'` and the rest in `std_ulogic`, whose values are `UX01ZWLH-`.
pub(super) const LOGIC_ZERO: usize = 2;
pub(super) const LOGIC_ONE: usize = 3;
pub(super) const LOGIC_Z: usize = 4;
pub(super) const LOGIC_WEAK: std::ops::RangeInclusive<usize> = 6..=7;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_take_as_few_bits_as_their_range_needs() {
        assert_eq!(integer_shape(0, 9), (4, false));
        assert_eq!(integer_shape(0, 0), (1, false));
        assert_eq!(integer_shape(-3, 2), (3, true));
        assert_eq!(integer_shape(-4, 3), (3, true));
        assert_eq!(integer_shape(-1, 0), (1, true));
        assert_eq!(integer_shape(-1, 1), (2, true));
        assert_eq!(integer_shape(-5, -2), (4, true));
        assert_eq!(integer_shape(i32::MIN.into(), i32::MAX.into()), (32, true));
        assert_eq!(integer_limits(4, true), (-8, 7));
        assert_eq!(integer_limits(4, false), (0, 15));
    }

    #[test]
    fn ranges_count_their_elements() {
        assert_eq!(Bounds { left: 7, right: 4, descending: true }.count(), 4);
        assert_eq!(Bounds { left: -1, right: 0, descending: true }.count(), 0);
        let up: Vec<i64> = Bounds { left: 2, right: 4, descending: false }.indices().collect();
        assert_eq!(up, [2, 3, 4]);
    }
}
