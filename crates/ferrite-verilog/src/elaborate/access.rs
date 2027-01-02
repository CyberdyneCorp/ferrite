//! Reading and writing parts of variables.

use std::rc::Rc;

use ferrite_base::{Span, Symbol};
use ferrite_ir::{Bits, Graph, Value};

use super::mask::Mask;
use super::types::{Shape, Type};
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

/// A selection inside of what the steps before select.
#[derive(Clone, Copy, Debug)]
struct Step {
    at: Position,
    /// Number of bits that one step of the position moves.
    stride: u32,
    width: u32,
}

impl Step {
    /// The first bit, if it is known and everything lies inside of a word.
    fn inside(&self, width: u32) -> Option<u32> {
        let Position::Fixed(at) = self.at else { return None };
        let lo = at.checked_mul(i64::from(self.stride))?;
        let lo = u32::try_from(lo).ok()?;
        (lo.checked_add(self.width)? <= width).then_some(lo)
    }
}

/// The element of an array with the indices read so far, as one number.
#[derive(Clone, Copy, Debug)]
struct Element {
    at: Position,
    /// Whether every index of several dimensions is inside of its own, if one is variable.
    inside: Option<Value>,
}

/// A part of a variable.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) root: Root,
    /// Number of dimensions of the array.
    dimensions: usize,
    /// Set by the first index of an array.
    element: Option<Element>,
    /// Width of what the element selects.
    chunk: u32,
    /// Selections in the element.
    steps: Vec<Step>,
    pub(super) data_type: Rc<Type>,
    /// Whether a range is selected, after which nothing may follow.
    sliced: bool,
    pub(super) span: Span,
}

/// The change of a word.
struct Change {
    value: Value,
    /// Bits that may change, as the first one and the one after the last.
    range: (u32, u32),
    /// Whether all of them do.
    exact: bool,
}

impl Elaborator<'_> {
    /// What a name stands for, as a whole.
    fn root_place(&mut self, path: &Expr, scope: ScopeId) -> Result<Place> {
        let (root, data_type) = match self.find_path(path, scope)? {
            Entity::Variable(id) => (Root::Variable(id), self.variables[id].data_type.clone()),
            Entity::Constant { bits, data_type } => {
                (Root::Value(self.out.graph.constant(bits)), data_type)
            }
            Entity::Type(_) => return error(path.span, "this is a type, not a value"),
            _ => return error(path.span, "this is not a signal"),
        };
        let mut dimensions = 0;
        let mut element = &data_type;
        while let Some((_, _, inner)) = element.unpacked() {
            (element, dimensions) = (inner, dimensions + 1);
        }
        Ok(Place {
            root,
            dimensions,
            element: None,
            chunk: data_type.width,
            steps: Vec::new(),
            data_type,
            sliced: false,
            span: path.span,
        })
    }

    /// Whether an expression is a path to a name, so that its parts are not selections.
    fn is_path(&mut self, expr: &Expr, scope: ScopeId) -> bool {
        match &expr.kind {
            ExprKind::Name(_) | ExprKind::Scoped(..) => true,
            ExprKind::Member(base, _) => {
                self.is_path(base, scope)
                    && matches!(self.find_path(base, scope), Ok(Entity::Scope(_)))
            }
            ExprKind::Index(base, _) => {
                self.is_path(base, scope)
                    && matches!(self.find_path(base, scope), Ok(Entity::Loop(_)))
            }
            _ => false,
        }
    }

    /// Finds the part of a variable that an expression names, which is no array.
    pub(super) fn place(&mut self, expr: &Expr, scope: ScopeId) -> Result<Place> {
        let place = self.any_place(expr, scope)?;
        if place.data_type.unpacked().is_some() {
            return error(expr.span, "an array can only be used one element at a time");
        }
        Ok(place)
    }

    /// Finds the part of a variable that an expression names, which may be a whole array.
    pub(super) fn any_place(&mut self, expr: &Expr, scope: ScopeId) -> Result<Place> {
        if self.is_path(expr, scope) {
            return self.root_place(expr, scope);
        }
        let mut place = match &expr.kind {
            ExprKind::Member(base, name) => {
                let mut place = self.any_place(base, scope)?;
                let (lo, data_type) = self.member(&place.data_type, *name, expr.span)?;
                let at = Position::Fixed(i64::from(lo));
                Self::select(&mut place, Step { at, stride: 1, width: data_type.width });
                place.data_type = data_type;
                place
            }
            ExprKind::Index(base, index) => {
                let mut place = self.any_place(base, scope)?;
                self.index(&mut place, index, scope, expr.span)?;
                place
            }
            ExprKind::Range(parts) => {
                let mut place = self.any_place(&parts[0], scope)?;
                let high = self.integer(&parts[1], scope)?;
                let low = self.integer(&parts[2], scope)?;
                let (left, right) = place.data_type.bounds();
                if high != low && (high > low) != (left >= right) {
                    return error(expr.span, "the bounds are in the wrong order for this signal");
                }
                let count = Self::part_width(high.abs_diff(low).saturating_add(1), expr.span)?;
                self.select_range(&mut place, Position::Fixed(low), count, expr.span)?;
                place
            }
            ExprKind::Part { parts, down } => {
                let mut place = self.any_place(&parts[0], scope)?;
                let count = self.integer(&parts[2], scope)?;
                let count = Self::part_width(u64::try_from(count).unwrap_or(0), parts[2].span)?;
                let start = self.position(&parts[1], scope)?;
                // The lowest bit is at the start or at the other end.
                let (left, right) = place.data_type.bounds();
                let shift = match (left >= right, *down) {
                    (true, true) => 1 - i64::from(count),
                    (false, false) => i64::from(count) - 1,
                    _ => 0,
                };
                let start = self.offset(start, shift, false);
                self.select_range(&mut place, start, count, expr.span)?;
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

    /// The first bit and the type of a member.
    fn member(&self, of: &Type, name: Symbol, span: Span) -> Result<(u32, Rc<Type>)> {
        let Shape::Struct { fields, .. } = &of.shape else {
            return error(span, "this has no members");
        };
        match fields.iter().find(|field| field.name == name) {
            Some(field) => Ok((field.lo, field.data_type.clone())),
            None => error(span, format!("there is no member `{}`", self.names.name(name))),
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
                let shift = graph.constant(Bits::from_i64(width, shift));
                Position::Variable(if negate {
                    graph.sub(shift, value)
                } else {
                    graph.add(value, shift)
                })
            }
        }
    }

    /// The width of an element of a word or array, and its type.
    pub(super) fn element_of(of: &Type, span: Span) -> Result<Rc<Type>> {
        match &of.shape {
            Shape::Array { element, .. } => Ok(element.clone()),
            Shape::Bits { .. } | Shape::Struct { packed: true, .. } => Ok(Rc::new(Type::bit())),
            _ => error(span, "a selection of a selection is not allowed"),
        }
    }

    fn index(&mut self, place: &mut Place, index: &Expr, scope: ScopeId, span: Span) -> Result<()> {
        if place.sliced {
            return error(span, "a selection of a selection is not allowed");
        }
        let element = Self::element_of(&place.data_type, span)?;
        if place.steps.is_empty() && place.data_type.unpacked().is_some() {
            self.index_array(place, index, scope)?;
            place.chunk = element.width;
        } else {
            let at = self.position(index, scope)?;
            let at = self.upward(&place.data_type, at, 1);
            Self::select(place, Step { at, stride: element.width, width: element.width });
        }
        place.data_type = element;
        Ok(())
    }

    /// Counts a position from the element with the lowest bits, where a part of `count` starts.
    fn upward(&mut self, of: &Type, index: Position, count: u32) -> Position {
        let (left, right) = of.bounds();
        let array = of.unpacked().is_some();
        if left >= right {
            self.offset(index, right.saturating_neg(), false)
        } else if array {
            // Arrays that are not one word always have the lowest index first.
            let low = left.saturating_neg().saturating_sub(i64::from(count) - 1);
            self.offset(index, low, false)
        } else {
            self.offset(index, right, true)
        }
    }

    fn select_range(
        &mut self,
        place: &mut Place,
        index: Position,
        count: u32,
        span: Span,
    ) -> Result<()> {
        if place.sliced {
            return error(span, "a selection of a selection is not allowed");
        }
        let element = Self::element_of(&place.data_type, span)?;
        let at = self.upward(&place.data_type, index, count);
        let Some(width) = element.width.checked_mul(count) else {
            return error(span, "this selection has a bad width");
        };
        Self::select(place, Step { at, stride: element.width, width });
        place.data_type = Rc::new(match place.data_type.unpacked() {
            Some((left, right, _)) => {
                let last = i64::from(count) - 1;
                let (left, right) = if left >= right { (last, 0) } else { (0, last) };
                Type::array(element, left, right, false)
            }
            None => Type::word(width, false),
        });
        place.sliced = true;
        Ok(())
    }

    /// Adds a selection. Known ones that follow each other become one.
    fn select(place: &mut Place, step: Step) {
        let before = match &place.steps[..] {
            [] => place.chunk,
            [.., last] => last.width,
        };
        if let (Some(lo), [rest @ .., last]) = (step.inside(before), &mut place.steps[..])
            && let Some(outer) =
                last.inside(rest.last().map_or(place.chunk, |step: &Step| step.width))
        {
            let at = Position::Fixed(i64::from(outer) + i64::from(lo));
            *last = Step { at, stride: 1, width: step.width };
            return;
        }
        place.steps.push(step);
    }

    fn index_array(&mut self, place: &mut Place, index: &Expr, scope: ScopeId) -> Result<()> {
        let (first, second) = place.data_type.bounds();
        let (low, count) = (first.min(second), first.abs_diff(second) as i64 + 1);
        let index = self.position(index, scope)?;
        let index = self.offset(index, low.saturating_neg(), false);
        let before = place.element.unwrap_or(Element { at: Position::Fixed(0), inside: None });
        place.element = Some(if place.dimensions == 1 {
            Element { at: index, inside: None }
        } else if let (Position::Fixed(index), Position::Fixed(outer)) = (index, before.at) {
            let inside = (0..count).contains(&index) && outer >= 0;
            let at = Position::Fixed(if inside { outer * count + index } else { -1 });
            Element { at, inside: None }
        } else {
            self.index_variable(before, index, count)
        });
        Ok(())
    }

    /// Adds an index to those of outer dimensions, where one of them is not constant.
    fn index_variable(&mut self, before: Element, index: Position, count: i64) -> Element {
        const WIDTH: u32 = 40;
        let graph = &mut self.out.graph;
        let word = |graph: &mut Graph, position| match position {
            Position::Fixed(at) => graph.constant(Bits::from_i64(WIDTH, at)),
            Position::Variable(value) => graph.extend(value, WIDTH, true),
        };
        let (outer, index) = (word(graph, before.at), word(graph, index));
        let count = graph.constant(Bits::from_i64(WIDTH, count));
        // A negative index is a large number here.
        let fits = graph.less(index, count);
        let before = before.inside.unwrap_or_else(|| graph.number(1, 1));
        let inside = Some(graph.and(before, fits));
        let scaled = graph.mul(outer, count);
        Element { at: Position::Variable(graph.add(scaled, index)), inside }
    }

    pub(super) fn read_place(&mut self, place: &Place) -> Value {
        let mut value = match place.root {
            Root::Variable(id) => self.read(id),
            Root::Value(value) => value,
        };
        let width = place.chunk;
        match place.element.map(|element| element.at) {
            None => {}
            Some(Position::Fixed(at)) => {
                value = self.slice_signed(value, at.saturating_mul(width.into()), width);
            }
            Some(Position::Variable(at)) => {
                value = self.out.graph.select(value, at, width, width);
            }
        }
        for step in &place.steps {
            value = match step.at {
                Position::Fixed(at) => {
                    self.slice_signed(value, at.saturating_mul(step.stride.into()), step.width)
                }
                Position::Variable(at) => self.select_at(value, at, step.stride, step.width),
            };
        }
        value
    }

    /// Bits from a signed position. Where they begin below the word, those inside still count.
    fn select_at(&mut self, of: Value, at: Value, stride: u32, width: u32) -> Value {
        let graph = &mut self.out.graph;
        let wide = graph.width(at);
        let sign = graph.slice(at, wide - 1, 1);
        let positive = graph.constant_of(sign).is_some_and(Bits::is_zero);
        if width == stride || positive {
            return graph.select(of, at, stride, width);
        }
        let below = graph.unknown(width - stride);
        let padded = graph.concat(&[below, of]);
        let wide = (wide + 1).max(34);
        let shift = graph.number(wide, u64::from(width / stride - 1));
        let at = graph.extend(at, wide, true);
        let at = graph.add(at, shift);
        graph.select(padded, at, stride, width)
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
        let mut steps = place.steps.clone();
        if let Some(element) = place.element {
            steps.insert(0, Step { at: element.at, stride: place.chunk, width: place.chunk });
        }
        let Some(change) = self.write(old, &steps, value) else {
            return (old, Mask::None, Mask::None);
        };
        let graph = &mut self.out.graph;
        let total = graph.width(old);
        let mask = Mask::range(change.range.0, change.range.1, total);
        let must = if change.exact { mask.clone() } else { Mask::None };
        match place.element.and_then(|element| element.inside) {
            Some(inside) => (graph.mux(inside, change.value, old), mask, Mask::None),
            None => (change.value, mask, must),
        }
    }

    /// Writes to what the steps select in a word. Returns nothing if that lies outside.
    fn write(&mut self, old: Value, steps: &[Step], value: Value) -> Option<Change> {
        let total = self.out.graph.width(old);
        let Some((step, rest)) = steps.split_first() else {
            return Some(Change { value, range: (0, total), exact: true });
        };
        let Position::Variable(at) = step.at else {
            return self.write_fixed(old, step, rest, value);
        };
        // A known part of an element is written without reading the others.
        if let [Step { at: Position::Fixed(_), .. }] = rest {
            let lo = rest[0].inside(step.width);
            if let Some(lo) = lo {
                let value = self.out.graph.insert(old, at, step.stride, lo, value);
                return Some(Change { value, range: (0, total), exact: false });
            }
        }
        let value = if rest.is_empty() {
            value
        } else {
            let inner = self.out.graph.select(old, at, step.stride, step.width);
            self.write(inner, rest, value)?.value
        };
        let value = self.out.graph.insert(old, at, step.stride, 0, value);
        Some(Change { value, range: (0, total), exact: false })
    }

    fn write_fixed(
        &mut self,
        old: Value,
        step: &Step,
        rest: &[Step],
        value: Value,
    ) -> Option<Change> {
        let Position::Fixed(at) = step.at else { return None };
        let total = i64::from(self.out.graph.width(old));
        let at = at.saturating_mul(step.stride.into());
        let end = at.saturating_add(step.width.into()).clamp(0, total);
        let start = at.clamp(0, end);
        if start == end {
            return None;
        }
        let (lo, width) = (start as u32, (end - start) as u32);
        let change = if rest.is_empty() {
            // Only the bits that lie inside.
            let value = self.out.graph.slice(value, (start - at) as u32, width);
            Change { value, range: (0, width), exact: true }
        } else {
            let inner = self.out.graph.slice(old, lo, width);
            self.write(inner, rest, value)?
        };
        let value = self.out.graph.insert_at(old, start, change.value);
        let range = (lo + change.range.0, lo + change.range.1);
        Some(Change { value, range, exact: change.exact })
    }

    /// The type of what an expression names, without evaluating variable indices.
    pub(super) fn place_type(&mut self, expr: &Expr, scope: ScopeId) -> Result<Rc<Type>> {
        if self.is_path(expr, scope) {
            return Ok(self.root_place(expr, scope)?.data_type);
        }
        match &expr.kind {
            ExprKind::Member(base, name) => {
                let of = self.place_type(base, scope)?;
                Ok(self.member(&of, *name, expr.span)?.1)
            }
            ExprKind::Index(base, _) => {
                let of = self.place_type(base, scope)?;
                Self::element_of(&of, expr.span)
            }
            ExprKind::Range(parts) => {
                let high = self.integer(&parts[1], scope)?;
                let low = self.integer(&parts[2], scope)?;
                self.part_type(&parts[0], high.abs_diff(low).saturating_add(1), scope, expr.span)
            }
            ExprKind::Part { parts, .. } => {
                let count = self.integer(&parts[2], scope)?;
                let count = u64::try_from(count).unwrap_or(0);
                self.part_type(&parts[0], count, scope, expr.span)
            }
            _ => error(expr.span, "this cannot be selected from"),
        }
    }

    fn part_type(
        &mut self,
        base: &Expr,
        count: u64,
        scope: ScopeId,
        span: Span,
    ) -> Result<Rc<Type>> {
        let count = Self::part_width(count, span)?;
        let of = self.place_type(base, scope)?;
        let element = Self::element_of(&of, span)?;
        let width = Self::part_width(u64::from(count) * u64::from(element.width), span)?;
        Ok(Rc::new(match of.unpacked() {
            Some((left, right, _)) => {
                let last = i64::from(count) - 1;
                let (left, right) = if left >= right { (last, 0) } else { (0, last) };
                Type::array(element, left, right, false)
            }
            None => Type::word(width, false),
        }))
    }
}
