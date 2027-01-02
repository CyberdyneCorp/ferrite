//! Operations on words. Equal operations are stored once, and simple ones vanish while building.

use std::cmp::Ordering;

use rustc_hash::FxHashMap;

use crate::{Bits, RegisterId, WireId};

/// The result of an operation in a [`Graph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Value(pub u32);

/// A list of values in a [`Graph`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ListId {
    start: u32,
    len: u32,
}

/// An operation. Operands of bitwise and arithmetic operations have the width of the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Op {
    /// A constant, see [`Graph::constant_of`].
    Constant(u32),
    /// What drives a wire.
    Wire(WireId),
    /// The output of a register.
    Register(RegisterId),
    /// An input port of the module, by its number in the list of ports.
    Input(u32),
    /// An output of a block, by the numbers of both.
    Output {
        block: u32,
        output: u32,
    },
    Not(Value),
    And(Value, Value),
    Or(Value, Value),
    Xor(Value, Value),
    ReduceAnd(Value),
    ReduceOr(Value),
    ReduceXor(Value),
    Add(Value, Value),
    Sub(Value, Value),
    Mul(Value, Value),
    /// Unsigned quotient. Anything when the divisor is zero.
    Divide(Value, Value),
    /// Unsigned remainder. Anything when the divisor is zero.
    Remainder(Value, Value),
    /// Equality of two words of one width.
    Equal(Value, Value),
    /// Unsigned comparison of two words of one width.
    Less(Value, Value),
    /// Shift left by an unsigned amount of any width, filling with 0.
    ShiftLeft(Value, Value),
    /// Shift right by an unsigned amount of any width, filling with 0.
    ShiftRight(Value, Value),
    /// Shift right by an unsigned amount of any width, filling with the highest bit.
    ShiftRightSigned(Value, Value),
    /// `when_true` if the one-bit `select` is 1, else `when_false`.
    Mux {
        select: Value,
        when_true: Value,
        when_false: Value,
    },
    /// A list of a default and pairs of select and value. At most one select may be 1.
    OneHotMux(ListId),
    /// Joined words, the least significant first.
    Concat(ListId),
    /// Bits of a word from `lo` on.
    Slice {
        of: Value,
        lo: u32,
    },
    /// Extension with copies of the highest bit.
    SignExtend(Value),
    /// Bits from `index * stride` on. Anything where that is outside of the word.
    Select {
        of: Value,
        index: Value,
        stride: u32,
    },
    /// The word with `data` at `index * stride + lo`. The index is signed, and bits that would lie
    /// outside are dropped.
    Insert {
        of: Value,
        index: Value,
        data: Value,
        stride: u32,
        lo: u32,
    },
}

/// An operation and the width of its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Node {
    /// The operation.
    pub op: Op,
    /// Width of the result.
    pub width: u32,
}

/// All operations of a module. Operands come before the operations that use them.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<Node>,
    index: FxHashMap<Node, Value>,
    lists: Vec<Value>,
    list_index: FxHashMap<Box<[Value]>, ListId>,
    constants: Vec<Bits>,
    constant_index: FxHashMap<Bits, Value>,
    deep_slices: FxHashMap<(Value, u32, u32), Value>,
}

impl Graph {
    /// The operation behind a value.
    #[must_use]
    pub fn node(&self, value: Value) -> Node {
        self.nodes[value.0 as usize]
    }

    /// Width of a value.
    #[must_use]
    pub fn width(&self, value: Value) -> u32 {
        self.node(value).width
    }

    /// All operations in order.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The values of a list.
    #[must_use]
    pub fn list(&self, list: ListId) -> &[Value] {
        &self.lists[list.start as usize..(list.start + list.len) as usize]
    }

    /// The constant that a value is, if it is one.
    #[must_use]
    pub fn constant_of(&self, value: Value) -> Option<&Bits> {
        match self.node(value).op {
            Op::Constant(index) => Some(&self.constants[index as usize]),
            _ => None,
        }
    }

    /// Calls `f` with every operand of a value.
    pub fn for_operands(&self, value: Value, mut f: impl FnMut(Value)) {
        match self.node(value).op {
            Op::Constant(_) | Op::Wire(_) | Op::Register(_) | Op::Input(_) | Op::Output { .. } => {}
            Op::Not(a)
            | Op::ReduceAnd(a)
            | Op::ReduceOr(a)
            | Op::ReduceXor(a)
            | Op::SignExtend(a)
            | Op::Slice { of: a, .. } => f(a),
            Op::And(a, b)
            | Op::Or(a, b)
            | Op::Xor(a, b)
            | Op::Add(a, b)
            | Op::Sub(a, b)
            | Op::Mul(a, b)
            | Op::Divide(a, b)
            | Op::Remainder(a, b)
            | Op::Equal(a, b)
            | Op::Less(a, b)
            | Op::ShiftLeft(a, b)
            | Op::ShiftRight(a, b)
            | Op::ShiftRightSigned(a, b)
            | Op::Select { of: a, index: b, .. } => {
                f(a);
                f(b);
            }
            Op::Mux { select: a, when_true: b, when_false: c }
            | Op::Insert { of: a, index: b, data: c, .. } => {
                f(a);
                f(b);
                f(c);
            }
            Op::OneHotMux(list) | Op::Concat(list) => self.list(list).iter().copied().for_each(f),
        }
    }

    fn add_node(&mut self, op: Op, width: u32) -> Value {
        let node = Node { op, width };
        *self.index.entry(node).or_insert_with(|| {
            self.nodes.push(node);
            Value(self.nodes.len() as u32 - 1)
        })
    }

    /// Adds an operation of another graph, whose operands `map` translates. It must not be a leaf.
    pub(crate) fn copy(&mut self, from: &Self, node: Node, map: impl Fn(Value) -> Value) -> Value {
        let op = match node.op {
            Op::Constant(index) => return self.constant(from.constants[index as usize].clone()),
            Op::Wire(_) | Op::Register(_) | Op::Input(_) | Op::Output { .. } => node.op,
            Op::Not(a) => Op::Not(map(a)),
            Op::And(a, b) => Op::And(map(a), map(b)),
            Op::Or(a, b) => Op::Or(map(a), map(b)),
            Op::Xor(a, b) => Op::Xor(map(a), map(b)),
            Op::ReduceAnd(a) => Op::ReduceAnd(map(a)),
            Op::ReduceOr(a) => Op::ReduceOr(map(a)),
            Op::ReduceXor(a) => Op::ReduceXor(map(a)),
            Op::Add(a, b) => Op::Add(map(a), map(b)),
            Op::Sub(a, b) => Op::Sub(map(a), map(b)),
            Op::Mul(a, b) => Op::Mul(map(a), map(b)),
            Op::Divide(a, b) => Op::Divide(map(a), map(b)),
            Op::Remainder(a, b) => Op::Remainder(map(a), map(b)),
            Op::Equal(a, b) => Op::Equal(map(a), map(b)),
            Op::Less(a, b) => Op::Less(map(a), map(b)),
            Op::ShiftLeft(a, b) => Op::ShiftLeft(map(a), map(b)),
            Op::ShiftRight(a, b) => Op::ShiftRight(map(a), map(b)),
            Op::ShiftRightSigned(a, b) => Op::ShiftRightSigned(map(a), map(b)),
            Op::Mux { select, when_true, when_false } => Op::Mux {
                select: map(select),
                when_true: map(when_true),
                when_false: map(when_false),
            },
            Op::OneHotMux(list) => Op::OneHotMux(self.copy_list(from.list(list), map)),
            Op::Concat(list) => Op::Concat(self.copy_list(from.list(list), map)),
            Op::Slice { of, lo } => Op::Slice { of: map(of), lo },
            Op::SignExtend(a) => Op::SignExtend(map(a)),
            Op::Select { of, index, stride } => {
                Op::Select { of: map(of), index: map(index), stride }
            }
            Op::Insert { of, index, data, stride, lo } => {
                Op::Insert { of: map(of), index: map(index), data: map(data), stride, lo }
            }
        };
        self.add_node(op, node.width)
    }

    fn copy_list(&mut self, list: &[Value], map: impl Fn(Value) -> Value) -> ListId {
        let list: Vec<_> = list.iter().map(|&value| map(value)).collect();
        self.add_list(&list)
    }

    fn add_list(&mut self, values: &[Value]) -> ListId {
        if let Some(&list) = self.list_index.get(values) {
            return list;
        }
        let list = ListId { start: self.lists.len() as u32, len: values.len() as u32 };
        self.lists.extend_from_slice(values);
        self.list_index.insert(values.into(), list);
        list
    }

    /// A constant.
    pub fn constant(&mut self, bits: Bits) -> Value {
        if let Some(&value) = self.constant_index.get(&bits) {
            return value;
        }
        let width = bits.width();
        let value = self.add_node(Op::Constant(self.constants.len() as u32), width);
        self.constants.push(bits.clone());
        self.constant_index.insert(bits, value);
        value
    }

    /// A constant from a number.
    pub fn number(&mut self, width: u32, number: u64) -> Value {
        self.constant(Bits::from_u64(width, number))
    }

    /// A word of unknown bits.
    pub fn unknown(&mut self, width: u32) -> Value {
        self.constant(Bits::unknown(width))
    }

    /// The value on a wire.
    pub fn wire(&mut self, wire: WireId, width: u32) -> Value {
        self.add_node(Op::Wire(wire), width)
    }

    /// The value of an input port.
    pub fn input(&mut self, port: u32, width: u32) -> Value {
        self.add_node(Op::Input(port), width)
    }

    /// The output of a register.
    pub fn register(&mut self, register: RegisterId, width: u32) -> Value {
        self.add_node(Op::Register(register), width)
    }

    /// An output of a block.
    pub fn output(&mut self, block: u32, output: u32, width: u32) -> Value {
        self.add_node(Op::Output { block, output }, width)
    }

    /// Makes an operation one without operands, for everything that reads it.
    pub(crate) fn replace_with_leaf(&mut self, value: Value, op: Op) {
        let node = &mut self.nodes[value.0 as usize];
        self.index.remove(node);
        node.op = op;
        self.index.insert(*node, value);
    }

    fn is_unknown(&self, value: Value) -> bool {
        self.constant_of(value).is_some_and(Bits::is_all_unknown)
    }

    fn is_zero(&self, value: Value) -> bool {
        self.constant_of(value).is_some_and(Bits::is_zero)
    }

    fn is_ones(&self, value: Value) -> bool {
        self.constant_of(value).is_some_and(Bits::is_ones)
    }

    /// Bitwise NOT.
    pub fn not(&mut self, a: Value) -> Value {
        if let Op::Not(inner) = self.node(a).op {
            return inner;
        }
        match self.constant_of(a).map(Bits::not) {
            Some(bits) => self.constant(bits),
            None => self.add_node(Op::Not(a), self.width(a)),
        }
    }

    fn fold(&mut self, a: Value, b: Value, f: impl FnOnce(&Bits, &Bits) -> Bits) -> Option<Value> {
        let bits = f(self.constant_of(a)?, self.constant_of(b)?);
        Some(self.constant(bits))
    }

    /// Bitwise AND.
    pub fn and(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(value) = self.fold(a, b, Bits::and) {
            return value;
        }
        if a == b || self.is_ones(b) || self.is_zero(a) {
            return a;
        }
        if self.is_ones(a) || self.is_zero(b) {
            return b;
        }
        self.add_node(Op::And(a, b), self.width(a))
    }

    /// Bitwise OR.
    pub fn or(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(value) = self.fold(a, b, Bits::or) {
            return value;
        }
        if a == b || self.is_zero(b) || self.is_ones(a) {
            return a;
        }
        if self.is_zero(a) || self.is_ones(b) {
            return b;
        }
        self.add_node(Op::Or(a, b), self.width(a))
    }

    /// Bitwise XOR.
    pub fn xor(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(value) = self.fold(a, b, Bits::xor) {
            return value;
        }
        if a == b {
            return self.number(self.width(a), 0);
        }
        for (constant, other) in [(a, b), (b, a)] {
            if self.is_zero(constant) {
                return other;
            }
            if self.is_ones(constant) {
                return self.not(other);
            }
        }
        self.add_node(Op::Xor(a, b), self.width(a))
    }

    /// Whether all bits are 1.
    pub fn reduce_and(&mut self, a: Value) -> Value {
        let inverted = self.not(a);
        let any = self.reduce_or(inverted);
        self.not(any)
    }

    /// Whether any bit is 1.
    pub fn reduce_or(&mut self, a: Value) -> Value {
        if self.width(a) == 1 {
            return a;
        }
        if let Some(bits) = self.constant_of(a) {
            let any = (0..bits.width()).any(|i| bits.get(i) == Some(true));
            let mut out = Bits::unknown(1);
            if any || bits.is_known() {
                out.set(0, Some(any));
            }
            return self.constant(out);
        }
        self.add_node(Op::ReduceOr(a), 1)
    }

    /// Whether the number of bits that are 1 is odd.
    pub fn reduce_xor(&mut self, a: Value) -> Value {
        if self.width(a) == 1 {
            return a;
        }
        if let Some(bits) = self.constant_of(a) {
            let bit = (0..bits.width()).try_fold(false, |odd, i| bits.get(i).map(|bit| odd ^ bit));
            let mut out = Bits::unknown(1);
            out.set(0, bit);
            return self.constant(out);
        }
        self.add_node(Op::ReduceXor(a), 1)
    }

    /// Sum.
    pub fn add(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(value) = self.fold(a, b, Bits::add) {
            return value;
        }
        if self.is_zero(a) {
            return b;
        }
        if self.is_zero(b) {
            return a;
        }
        self.add_node(Op::Add(a, b), self.width(a))
    }

    /// Difference.
    pub fn sub(&mut self, a: Value, b: Value) -> Value {
        if let Some(value) = self.fold(a, b, Bits::sub) {
            return value;
        }
        if self.is_zero(b) {
            return a;
        }
        if a == b {
            return self.number(self.width(a), 0);
        }
        self.add_node(Op::Sub(a, b), self.width(a))
    }

    /// Product.
    pub fn mul(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(value) = self.fold(a, b, Bits::mul) {
            return value;
        }
        for (constant, other) in [(a, b), (b, a)] {
            if let Some(power) = self.power_of_two(constant) {
                let amount = self.number(32, u64::from(power));
                return self.shift_left(other, amount);
            }
            if self.is_zero(constant) {
                return constant;
            }
        }
        self.add_node(Op::Mul(a, b), self.width(a))
    }

    fn power_of_two(&self, value: Value) -> Option<u32> {
        let bits = self.constant_of(value).filter(|bits| bits.is_known())?;
        let mut ones = (0..bits.width()).filter(|&i| bits.get(i) == Some(true));
        ones.next().filter(|_| ones.next().is_none())
    }

    /// Unsigned quotient.
    pub fn divide(&mut self, a: Value, b: Value) -> Value {
        if let Some(value) = self.fold(a, b, |a, b| a.divide(b).0) {
            return value;
        }
        if let Some(power) = self.power_of_two(b) {
            let amount = self.number(32, u64::from(power));
            return self.shift_right(a, amount, false);
        }
        self.add_node(Op::Divide(a, b), self.width(a))
    }

    /// Unsigned remainder.
    pub fn remainder(&mut self, a: Value, b: Value) -> Value {
        if let Some(value) = self.fold(a, b, |a, b| a.divide(b).1) {
            return value;
        }
        if let Some(power) = self.power_of_two(b) {
            let low = self.slice(a, 0, power);
            return self.zero_extend(low, self.width(a));
        }
        self.add_node(Op::Remainder(a, b), self.width(a))
    }

    /// Whether two words are equal.
    pub fn equal(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (a.min(b), a.max(b));
        if a == b {
            return self.number(1, 1);
        }
        if self.width(a) == 1 {
            let differ = self.xor(a, b);
            return self.not(differ);
        }
        if let Some(value) = self.fold(a, b, Self::fold_equal) {
            return value;
        }
        self.add_node(Op::Equal(a, b), 1)
    }

    fn fold_equal(a: &Bits, b: &Bits) -> Bits {
        let differ = a.xor(b);
        let certain = (0..differ.width()).any(|i| differ.get(i) == Some(true));
        let mut out = Bits::unknown(1);
        if certain || differ.is_known() {
            out.set(0, Some(!certain));
        }
        out
    }

    /// Unsigned `a < b`.
    pub fn less(&mut self, a: Value, b: Value) -> Value {
        let compared = self.fold(a, b, |a, b| {
            let mut out = Bits::unknown(1);
            out.set(0, a.compare(b).map(|order| order == Ordering::Less));
            out
        });
        if let Some(value) = compared {
            return value;
        }
        if a == b || self.is_zero(b) {
            return self.number(1, 0);
        }
        self.add_node(Op::Less(a, b), 1)
    }

    /// Two's complement `a < b`.
    pub fn less_signed(&mut self, a: Value, b: Value) -> Value {
        let (a, b) = (self.flip_top(a), self.flip_top(b));
        self.less(a, b)
    }

    fn flip_top(&mut self, a: Value) -> Value {
        let width = self.width(a);
        if width == 0 {
            return a;
        }
        let low = self.slice(a, 0, width - 1);
        let top = self.slice(a, width - 1, 1);
        let top = self.not(top);
        self.concat(&[low, top])
    }

    fn shift_amount(&self, amount: Value, width: u32) -> Option<u32> {
        let bits = self.constant_of(amount).filter(|bits| bits.is_known())?;
        Some(bits.to_u64().unwrap_or(u64::MAX).min(u64::from(width)) as u32)
    }

    /// Shifts left.
    pub fn shift_left(&mut self, a: Value, amount: Value) -> Value {
        let width = self.width(a);
        if let Some(amount) = self.shift_amount(amount, width) {
            let zeros = self.number(amount, 0);
            let kept = self.slice(a, 0, width - amount);
            return self.concat(&[zeros, kept]);
        }
        self.add_node(Op::ShiftLeft(a, amount), width)
    }

    /// Shifts right, with copies of the highest bit if `signed`.
    pub fn shift_right(&mut self, a: Value, amount: Value, signed: bool) -> Value {
        let width = self.width(a);
        if let Some(amount) = self.shift_amount(amount, width) {
            let amount = if signed { amount.min(width.saturating_sub(1)) } else { amount };
            let kept = self.slice(a, amount, width - amount);
            return self.extend(kept, width, signed);
        }
        let op = if signed { Op::ShiftRightSigned(a, amount) } else { Op::ShiftRight(a, amount) };
        self.add_node(op, width)
    }

    /// A choice by one bit.
    pub fn mux(&mut self, select: Value, when_true: Value, when_false: Value) -> Value {
        // Before unknown values, as choosing the other one would keep logic that is not needed.
        if let Some(bit) = self.constant_of(select).map(|bits| bits.get(0)) {
            return if bit == Some(true) { when_true } else { when_false };
        }
        if when_true == when_false || self.is_unknown(when_false) {
            return when_true;
        }
        if self.is_unknown(when_true) {
            return when_false;
        }
        if let Op::Not(inner) = self.node(select).op {
            return self.mux(inner, when_false, when_true);
        }
        if self.width(when_true) == 1 {
            if self.is_zero(when_false) {
                return self.and(select, when_true);
            }
            if self.is_ones(when_true) {
                return self.or(select, when_false);
            }
            if self.is_zero(when_true) {
                let otherwise = self.not(select);
                return self.and(otherwise, when_false);
            }
            if self.is_ones(when_false) {
                let otherwise = self.not(select);
                return self.or(otherwise, when_true);
            }
        }
        let width = self.width(when_true);
        self.add_node(Op::Mux { select, when_true, when_false }, width)
    }

    /// A choice by several bits of which at most one may be 1, with a default for when none is.
    pub fn one_hot_mux(&mut self, default: Value, arms: &[(Value, Value)]) -> Value {
        let mut groups: Vec<(Value, Value)> = Vec::new();
        let mut places: FxHashMap<Value, usize> = FxHashMap::default();
        for &(select, value) in arms {
            if self.is_zero(select) || value == default || self.is_unknown(value) {
                continue;
            }
            if let Some(&place) = places.get(&value) {
                groups[place].0 = self.or(groups[place].0, select);
            } else {
                places.insert(value, groups.len());
                groups.push((select, value));
            }
        }
        match groups[..] {
            [] => default,
            [(select, value)] => self.mux(select, value, default),
            _ => {
                let mut list = vec![default];
                list.extend(groups.iter().flat_map(|&(select, value)| [select, value]));
                let list = self.add_list(&list);
                self.add_node(Op::OneHotMux(list), self.width(default))
            }
        }
    }

    /// Joins words, the least significant first.
    pub fn concat(&mut self, parts: &[Value]) -> Value {
        let mut flat: Vec<Value> = Vec::with_capacity(parts.len());
        for &part in parts {
            match self.node(part).op {
                _ if self.width(part) == 0 => {}
                Op::Concat(list) => {
                    for inner in self.list(list).to_vec() {
                        self.push_part(&mut flat, inner);
                    }
                }
                _ => self.push_part(&mut flat, part),
            }
        }
        match flat[..] {
            [] => self.number(0, 0),
            [only] => only,
            _ => {
                let width = flat.iter().map(|&part| self.width(part)).sum();
                let list = self.add_list(&flat);
                self.add_node(Op::Concat(list), width)
            }
        }
    }

    fn push_part(&mut self, flat: &mut Vec<Value>, part: Value) {
        let joined = flat.last().and_then(|&last| self.join(last, part));
        if let (Some(joined), Some(last)) = (joined, flat.last_mut()) {
            *last = joined;
        } else {
            flat.push(part);
        }
    }

    fn join(&mut self, low: Value, high: Value) -> Option<Value> {
        if let (Some(a), Some(b)) = (self.constant_of(low), self.constant_of(high)) {
            let bits = Bits::concat([a, b]);
            return Some(self.constant(bits));
        }
        let Op::Slice { of, lo } = self.node(low).op else { return None };
        let Op::Slice { of: other, lo: next } = self.node(high).op else { return None };
        let width = self.width(low);
        (of == other && lo + width == next).then(|| self.slice(of, lo, width + self.width(high)))
    }

    /// Bits of a word. Those outside are unknown.
    pub fn slice(&mut self, of: Value, lo: u32, width: u32) -> Value {
        let have = self.width(of);
        if lo == 0 && width == have {
            return of;
        }
        let inside = width.min(have.saturating_sub(lo));
        if inside < width {
            let kept = self.slice(of, lo.min(have), inside);
            let rest = self.unknown(width - inside);
            return self.concat(&[kept, rest]);
        }
        if width == 0 {
            return self.number(0, 0);
        }
        match self.node(of).op {
            Op::Constant(index) => {
                let bits = self.constants[index as usize].slice(lo, width);
                self.constant(bits)
            }
            Op::Slice { of: inner, lo: base } => self.slice(inner, base + lo, width),
            Op::Concat(list) => self.slice_concat(list, lo, width),
            _ => self.add_node(Op::Slice { of, lo }, width),
        }
    }

    fn slice_concat(&mut self, list: ListId, lo: u32, width: u32) -> Value {
        let mut parts = Vec::new();
        let mut start = 0;
        for part in self.list(list).to_vec() {
            let end = start + self.width(part);
            let (from, to) = (lo.max(start), (lo + width).min(end));
            if from < to {
                parts.push(self.slice(part, from - start, to - from));
            }
            start = end;
        }
        self.concat(&parts)
    }

    /// Like [`Graph::slice`], but pulls the slice through choices and writes, so that one element of
    /// an array no longer depends on the others.
    pub fn slice_deep(&mut self, of: Value, lo: u32, width: u32) -> Value {
        if let Some(&value) = self.deep_slices.get(&(of, lo, width)) {
            return value;
        }
        let value = match self.node(of).op {
            Op::Mux { select, when_true, when_false } => {
                let when_true = self.slice_deep(when_true, lo, width);
                let when_false = self.slice_deep(when_false, lo, width);
                self.mux(select, when_true, when_false)
            }
            Op::OneHotMux(list) => {
                let list = self.list(list).to_vec();
                let default = self.slice_deep(list[0], lo, width);
                let arms: Vec<_> = list[1..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|arm| (arm[0], self.slice_deep(arm[1], lo, width)))
                    .collect();
                self.one_hot_mux(default, &arms)
            }
            Op::Insert { of: inner, index, data, stride, lo: at }
                if stride == width
                    && lo.is_multiple_of(stride)
                    && at + self.width(data) <= stride =>
            {
                let old = self.slice_deep(inner, lo, width);
                let (low, high) = (self.slice(old, 0, at), at + self.width(data));
                let high = self.slice(old, high, width - high);
                let new = self.concat(&[low, data, high]);
                let element = lo / stride;
                let wide = self.width(index);
                // The index is signed, so a narrow one cannot reach every element.
                if wide < 33 && u64::from(element) >= 1 << (wide.max(1) - 1) {
                    return old;
                }
                let element = self.number(wide, u64::from(element));
                let hit = self.equal(index, element);
                self.mux(hit, new, old)
            }
            _ => self.slice(of, lo, width),
        };
        self.deep_slices.insert((of, lo, width), value);
        value
    }

    /// Extends with zeros, or cuts.
    pub fn zero_extend(&mut self, a: Value, width: u32) -> Value {
        self.extend(a, width, false)
    }

    /// Extends with zeros or with copies of the highest bit, or cuts.
    pub fn extend(&mut self, a: Value, width: u32, signed: bool) -> Value {
        let have = self.width(a);
        if width <= have {
            return self.slice(a, 0, width);
        }
        if !signed || have == 0 {
            let zeros = self.number(width - have, 0);
            return self.concat(&[a, zeros]);
        }
        match self.constant_of(a).map(|bits| bits.resize(width, true)) {
            Some(bits) => self.constant(bits),
            None => self.add_node(Op::SignExtend(a), width),
        }
    }

    /// Reads `width` bits at `index * stride`.
    pub fn select(&mut self, of: Value, index: Value, stride: u32, width: u32) -> Value {
        if let Some(bits) = self.constant_of(index).filter(|bits| bits.is_known()) {
            let lo = bits.to_u64().and_then(|index| index.checked_mul(u64::from(stride)));
            return match lo.and_then(|lo| u32::try_from(lo).ok()) {
                Some(lo) if lo < self.width(of) => self.slice(of, lo, width),
                _ => self.unknown(width),
            };
        }
        self.add_node(Op::Select { of, index, stride }, width)
    }

    /// Writes `data` at `index * stride + lo`. The index is signed.
    pub fn insert(&mut self, of: Value, index: Value, stride: u32, lo: u32, data: Value) -> Value {
        let width = self.width(of);
        let known = self.constant_of(index).filter(|bits| bits.is_known());
        if let Some(bits) = known {
            let at = bits.to_i64(true).and_then(|index| index.checked_mul(i64::from(stride)));
            let at = at.and_then(|at| at.checked_add(i64::from(lo))).unwrap_or(i64::MAX);
            return self.insert_at(of, at, data);
        }
        self.add_node(Op::Insert { of, index, data, stride, lo }, width)
    }

    /// Writes `data` at a position, and drops what lies outside.
    pub fn insert_at(&mut self, of: Value, at: i64, data: Value) -> Value {
        let width = i64::from(self.width(of));
        let end = at.saturating_add(i64::from(self.width(data)));
        let (from, to) = (at.clamp(0, width), end.clamp(0, width));
        if from >= to {
            return of;
        }
        let low = self.slice(of, 0, from as u32);
        let data = self.slice(data, (from - at) as u32, (to - from) as u32);
        let high = self.slice(of, to as u32, (width - to) as u32);
        self.concat(&[low, data, high])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_operations_are_stored_once() {
        let mut graph = Graph::default();
        let (a, b) = (graph.input(0, 8), graph.input(1, 8));
        assert_eq!(graph.add(a, b), graph.add(b, a));
        let zero = graph.number(8, 0);
        assert_eq!(graph.add(a, zero), a);
        assert_eq!(graph.and(a, zero), zero);
        let inverted = graph.not(a);
        assert_eq!(graph.not(inverted), a);
    }

    #[test]
    fn slices_and_concatenations_cancel() {
        let mut graph = Graph::default();
        let (a, b) = (graph.input(0, 8), graph.input(1, 8));
        let (low, high) = (graph.slice(a, 0, 3), graph.slice(a, 3, 5));
        assert_eq!(graph.concat(&[low, high]), a);
        let both = graph.concat(&[a, b]);
        assert_eq!(graph.slice(both, 8, 8), b);
    }

    #[test]
    fn elements_of_an_array_separate() {
        let mut graph = Graph::default();
        let (array, index, data) = (graph.input(0, 32), graph.input(1, 3), graph.input(2, 8));
        let written = graph.insert(array, index, 8, 0, data);
        let element = graph.slice_deep(written, 8, 8);
        let Op::Mux { when_true, when_false, .. } = graph.node(element).op else {
            unreachable!("a write is a choice");
        };
        assert_eq!(when_true, data);
        assert_eq!(when_false, graph.slice(array, 8, 8));
    }

    /// Regression: the number of the element was cut to the width of the index, and matched.
    #[test]
    fn a_narrow_index_does_not_reach_high_elements() {
        let mut graph = Graph::default();
        let (array, index, data) = (graph.input(0, 64), graph.input(1, 3), graph.input(2, 8));
        let written = graph.insert(array, index, 8, 0, data);
        // Three signed bits end at 3.
        assert_eq!(graph.slice_deep(written, 40, 8), graph.slice(array, 40, 8));
        assert_ne!(graph.slice_deep(written, 24, 8), graph.slice(array, 24, 8));
    }

    #[test]
    fn unknown_alternatives_disappear() {
        let mut graph = Graph::default();
        let (select, a) = (graph.input(0, 1), graph.input(1, 8));
        let unknown = graph.unknown(8);
        assert_eq!(graph.mux(select, unknown, a), a);
        assert_eq!(graph.one_hot_mux(unknown, &[(select, a)]), a);
    }

    #[test]
    fn writes_outside_are_dropped() {
        let mut graph = Graph::default();
        let (word, data) = (graph.input(0, 8), graph.input(1, 4));
        assert_eq!(graph.insert_at(word, 8, data), word);
        assert_eq!(graph.insert_at(word, -4, data), word);
        let partial = graph.insert_at(word, -2, data);
        assert_eq!(graph.slice(partial, 0, 2), graph.slice(data, 2, 2));
        assert_eq!(graph.slice(partial, 2, 6), graph.slice(word, 2, 6));
    }
}
