//! Reading and writing parts of variables.

use ferrite_base::Span;
use ferrite_ir::Value;

use super::mask::Mask;
use super::{Elaborator, Entity, Result, ScopeId, VariableId, error};
use crate::syntax::tree::{Expr, ExprKind};

/// Where a selection starts.
#[derive(Clone, Copy, Debug)]
enum Position {
    Fixed(i64),
    /// A signed word.
    Variable(Value),
}

/// A variable or constant.
#[derive(Clone, Copy, Debug)]
pub(super) enum Root {
    Variable(VariableId),
    Value(Value),
}

/// A part of a variable.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) root: Root,
    /// Number of the element in an array.
    element: Position,
    /// Whether an index with several dimensions is inside of each.
    inside: Option<Value>,
    /// Indices of the array that are still missing.
    missing: usize,
    /// First bit in the element, and the number of bits.
    bit: Position,
    pub(super) width: u32,
    /// Width of the element.
    element_width: u32,
    left: i64,
    right: i64,
    dimensions: Vec<(i64, i64)>,
    pub(super) signed: bool,
    /// Whether bits of the element are selected.
    selected: bool,
    pub(super) span: Span,
}

impl Elaborator<'_> {
    fn root_place(&mut self, path: &Expr, scope: ScopeId) -> Result<Place> {
        let (root, width, signed, left, right, dimensions) = match self.find_path(path, scope)? {
            Entity::Variable(id) => {
                let v = &self.variables[id];
                (Root::Variable(id), v.width, v.signed, v.left, v.right, v.dimensions.clone())
            }
            Entity::Constant { bits, signed } => {
                let width = bits.width();
                let value = self.out.graph.constant(bits);
                (Root::Value(value), width, signed, i64::from(width) - 1, 0, Vec::new())
            }
            _ => return error(path.span, "this is not a signal"),
        };
        Ok(Place {
            root,
            element: Position::Fixed(0),
            inside: None,
            missing: dimensions.len(),
            bit: Position::Fixed(0),
            width,
            element_width: width,
            left,
            right,
            dimensions,
            signed,
            selected: false,
            span: path.span,
        })
    }

    /// Whether the base of a selection names a generate loop, so that the index belongs to a path.
    fn is_path(&mut self, expr: &Expr, scope: ScopeId) -> bool {
        match &expr.kind {
            ExprKind::Name(_) | ExprKind::Member(..) => true,
            ExprKind::Index(base, _) => {
                self.is_path(base, scope)
                    && matches!(self.find_path(base, scope), Ok(Entity::Loop(_)))
            }
            _ => false,
        }
    }

    /// Finds the part of a variable that an expression names, with one array element at most.
    pub(super) fn place(&mut self, expr: &Expr, scope: ScopeId) -> Result<Place> {
        let place = self.partial_place(expr, scope)?;
        if place.missing > 0 {
            return error(expr.span, "an array can only be used one element at a time");
        }
        Ok(place)
    }

    fn partial_place(&mut self, expr: &Expr, scope: ScopeId) -> Result<Place> {
        if self.is_path(expr, scope) {
            return self.root_place(expr, scope);
        }
        let mut place = match &expr.kind {
            ExprKind::Index(base, index) => {
                let mut place = self.partial_place(base, scope)?;
                if place.missing > 0 {
                    self.index_array(&mut place, index, scope)?;
                } else {
                    let at = self.position(index, scope)?;
                    self.select_bits(&mut place, at, 1, expr.span)?;
                }
                place
            }
            ExprKind::Range(parts) => {
                let mut place = self.partial_place(&parts[0], scope)?;
                let high = self.integer(&parts[1], scope)?;
                let low = self.integer(&parts[2], scope)?;
                let descending = place.left >= place.right;
                if high != low && (high > low) != descending {
                    return error(expr.span, "the bounds are in the wrong order for this signal");
                }
                let width = Self::part_width(high.abs_diff(low).saturating_add(1), expr.span)?;
                self.select_bits(&mut place, Position::Fixed(low), width, expr.span)?;
                place
            }
            ExprKind::Part { parts, down } => {
                let mut place = self.partial_place(&parts[0], scope)?;
                let width = self.integer(&parts[2], scope)?;
                let width = Self::part_width(u64::try_from(width).unwrap_or(0), parts[2].span)?;
                let start = self.position(&parts[1], scope)?;
                // The lowest bit is at the start or at the other end.
                let descending = place.left >= place.right;
                let shift = match (descending, *down) {
                    (true, true) => 1 - i64::from(width),
                    (false, false) => i64::from(width) - 1,
                    _ => 0,
                };
                let start = self.offset(start, shift, false);
                self.select_bits(&mut place, start, width, expr.span)?;
                place
            }
            _ => return error(expr.span, "this cannot be selected from"),
        };
        place.span = expr.span;
        Ok(place)
    }

    fn part_width(width: u64, span: Span) -> Result<u32> {
        match u32::try_from(width) {
            Ok(width) if width > 0 && width < 1 << 26 => Ok(width),
            _ => error(span, "this selection has a bad width"),
        }
    }

    /// An index as a number, or as a signed word.
    fn position(&mut self, index: &Expr, scope: ScopeId) -> Result<Position> {
        let (value, signed) = self.free(index, scope)?;
        if let Some(number) = self.out.graph.constant_of(value).and_then(|b| b.to_i64(signed)) {
            return Ok(Position::Fixed(number));
        }
        let width = self.out.graph.width(value);
        Ok(Position::Variable(self.out.graph.extend(value, width + 1, signed)))
    }

    /// `position + shift`, or `shift - position` if `negate`.
    fn offset(&mut self, position: Position, shift: i64, negate: bool) -> Position {
        match position {
            Position::Fixed(at) => {
                Position::Fixed(shift.saturating_add(if negate { at.saturating_neg() } else { at }))
            }
            Position::Variable(value) if shift == 0 && !negate => Position::Variable(value),
            Position::Variable(value) => {
                let graph = &mut self.out.graph;
                // Enough for both numbers and their sum.
                let needed = 66 - shift.unsigned_abs().leading_zeros();
                let width = (graph.width(value) + 1).max(needed);
                let value = graph.extend(value, width, true);
                let shift = graph.constant(ferrite_ir::Bits::from_i64(width, shift));
                Position::Variable(if negate {
                    graph.sub(shift, value)
                } else {
                    graph.add(value, shift)
                })
            }
        }
    }

    fn select_bits(
        &mut self,
        place: &mut Place,
        index: Position,
        width: u32,
        span: Span,
    ) -> Result<()> {
        if place.selected {
            return error(span, "a selection of a selection is not allowed");
        }
        place.bit = if place.left >= place.right {
            self.offset(index, place.right.saturating_neg(), false)
        } else {
            self.offset(index, place.right, true)
        };
        (place.width, place.signed, place.selected) = (width, false, true);
        Ok(())
    }

    fn index_array(&mut self, place: &mut Place, index: &Expr, scope: ScopeId) -> Result<()> {
        let at = place.dimensions.len() - place.missing;
        let (first, second) = place.dimensions[at];
        let (low, count) = (first.min(second), first.abs_diff(second) as i64 + 1);
        let index = self.position(index, scope)?;
        let index = self.offset(index, low.saturating_neg(), false);
        place.missing -= 1;
        if place.dimensions.len() == 1 {
            place.element = index;
            return Ok(());
        }
        match (index, place.element) {
            (Position::Fixed(index), Position::Fixed(outer)) => {
                let inside = (0..count).contains(&index) && outer >= 0;
                place.element = Position::Fixed(if inside { outer * count + index } else { -1 });
            }
            _ => self.index_variable(place, index, count),
        }
        Ok(())
    }

    /// Adds an index to those of outer dimensions, where one of them is not constant.
    fn index_variable(&mut self, place: &mut Place, index: Position, count: i64) {
        const WIDTH: u32 = 40;
        let graph = &mut self.out.graph;
        let word = |graph: &mut ferrite_ir::Graph, position| match position {
            Position::Fixed(at) => graph.constant(ferrite_ir::Bits::from_i64(WIDTH, at)),
            Position::Variable(value) => graph.extend(value, WIDTH, true),
        };
        let (outer, index) = (word(graph, place.element), word(graph, index));
        let count = graph.constant(ferrite_ir::Bits::from_i64(WIDTH, count));
        // A negative index is a large number here.
        let fits = graph.less(index, count);
        let before = place.inside.unwrap_or_else(|| graph.number(1, 1));
        place.inside = Some(graph.and(before, fits));
        let scaled = graph.mul(outer, count);
        place.element = Position::Variable(graph.add(scaled, index));
    }

    pub(super) fn read_place(&mut self, place: &Place) -> Value {
        let all = match place.root {
            Root::Variable(id) => self.read(id),
            Root::Value(value) => value,
        };
        let width = place.element_width;
        let element = match place.element {
            Position::Fixed(at) => self.slice_signed(all, at.saturating_mul(width.into()), width),
            Position::Variable(at) => self.out.graph.select(all, at, width, width),
        };
        match place.bit {
            Position::Fixed(at) => self.slice_signed(element, at, place.width),
            Position::Variable(at) => self.select_bits_at(element, at, place.width),
        }
    }

    /// Bits from a signed position. Where they begin below the word, those inside still count.
    fn select_bits_at(&mut self, of: Value, at: Value, width: u32) -> Value {
        let graph = &mut self.out.graph;
        let wide = graph.width(at);
        let sign = graph.slice(at, wide - 1, 1);
        let positive = graph.constant_of(sign).is_some_and(ferrite_ir::Bits::is_zero);
        if width == 1 || positive {
            return graph.select(of, at, 1, width);
        }
        let below = graph.unknown(width - 1);
        let padded = graph.concat(&[below, of]);
        let wide = (wide + 1).max(34);
        let (at, shift) = (graph.extend(at, wide, true), graph.number(wide, u64::from(width - 1)));
        let at = graph.add(at, shift);
        graph.select(padded, at, 1, width)
    }

    /// Bits from a position that may be outside, where they are unknown.
    fn slice_signed(&mut self, of: Value, lo: i64, width: u32) -> Value {
        let graph = &mut self.out.graph;
        if let Ok(lo) = u32::try_from(lo) {
            return graph.slice(of, lo, width);
        }
        let below = lo.unsigned_abs().min(width.into()) as u32;
        if lo > 0 || below == width {
            return graph.unknown(width);
        }
        let (unknown, rest) = (graph.unknown(below), graph.slice(of, 0, width - below));
        graph.concat(&[unknown, rest])
    }

    /// The new value of a whole variable after a write, and which bits it may and must change.
    pub(super) fn write_place(
        &mut self,
        place: &Place,
        old: Value,
        value: Value,
    ) -> (Value, Mask, Mask) {
        let graph = &mut self.out.graph;
        let (total, width) = (graph.width(old), place.element_width);
        // The bits that lie inside of the element.
        let (value, bit) = match place.bit {
            Position::Fixed(at) => {
                let end = at.saturating_add(place.width.into()).clamp(0, width.into());
                let start = at.clamp(0, end);
                if start == end {
                    return (old, Mask::None, Mask::None);
                }
                let value = graph.slice(value, (start - at) as u32, (end - start) as u32);
                (value, Position::Fixed(start))
            }
            variable => (value, variable),
        };
        match (place.element, bit) {
            (Position::Fixed(at), _) if at < 0 || at as u64 >= u64::from(total / width) => {
                (old, Mask::None, Mask::None)
            }
            (Position::Fixed(at), Position::Fixed(bit)) => {
                let lo = at * i64::from(width) + bit;
                let mask = Mask::range(lo as u32, lo as u32 + graph.width(value), total);
                (graph.insert_at(old, lo, value), mask.clone(), mask)
            }
            (Position::Fixed(at), Position::Variable(bit)) => {
                let lo = at as u32 * width;
                let element = graph.slice(old, lo, width);
                let element = graph.insert(element, bit, 1, 0, value);
                let mask = Mask::range(lo, lo + width, total);
                (graph.insert_at(old, lo.into(), element), mask, Mask::None)
            }
            (Position::Variable(at), bit) => {
                let (lo, value) = match bit {
                    Position::Fixed(bit) => (bit as u32, value),
                    Position::Variable(bit) => {
                        let element = graph.select(old, at, width, width);
                        (0, graph.insert(element, bit, 1, 0, value))
                    }
                };
                let new = graph.insert(old, at, width, lo, value);
                let new = place.inside.map_or(new, |inside| graph.mux(inside, new, old));
                (new, Mask::All, Mask::None)
            }
        }
    }

    /// Width and signedness of what an expression names, without evaluating variable indices.
    pub(super) fn place_type(&mut self, expr: &Expr, scope: ScopeId) -> Result<(u32, bool)> {
        self.partial_type(expr, scope).map(|(width, signed, _)| (width, signed))
    }

    fn partial_type(&mut self, expr: &Expr, scope: ScopeId) -> Result<(u32, bool, usize)> {
        if self.is_path(expr, scope) {
            let place = self.root_place(expr, scope)?;
            return Ok((place.width, place.signed, place.missing));
        }
        match &expr.kind {
            ExprKind::Index(base, _) => {
                let (width, signed, missing) = self.partial_type(base, scope)?;
                Ok(if missing > 0 { (width, signed, missing - 1) } else { (1, false, 0) })
            }
            ExprKind::Range(parts) => {
                let high = self.integer(&parts[1], scope)?;
                let low = self.integer(&parts[2], scope)?;
                let width = Self::part_width(high.abs_diff(low).saturating_add(1), expr.span)?;
                Ok((width, false, 0))
            }
            ExprKind::Part { parts, .. } => {
                let width = self.integer(&parts[2], scope)?;
                let width = Self::part_width(u64::try_from(width).unwrap_or(0), expr.span)?;
                Ok((width, false, 0))
            }
            _ => error(expr.span, "this cannot be selected from"),
        }
    }
}
