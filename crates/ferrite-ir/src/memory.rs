//! Finds arrays that fit memory cells: one write port, and reads that a register stores at once, or whose
//! address comes from a register.

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Bits, Graph, Module, Op, RegisterId, Value, WireId};

/// More writes than this in one procedure are not taken apart, nor those that take more steps to find.
const MAX_WRITES: usize = 64;
const MAX_STEPS: u32 = 10_000;

/// An array of the source. The module also has registers for its elements, which nothing uses any more
/// once memory cells serve all reads.
#[derive(Clone, Debug)]
pub struct Array {
    /// The wire with all elements, the first one lowest.
    pub wire: WireId,
    /// Width of an element.
    pub width: u32,
    /// The rising edge that stores, and the whole array after it. `None` if nothing ever writes.
    pub write: Option<(Value, Value)>,
    /// Value at power-on, where known.
    pub initial: Option<Bits>,
    /// Whether the source accepts any value from a read of an element that is written at that moment.
    pub any_on_collision: bool,
}

/// Neighbouring bits of an element that are written together.
#[derive(Clone, Debug)]
pub struct Lane {
    /// The lowest bit.
    pub lo: u32,
    /// Number of bits.
    pub width: u32,
    /// One bit that is 1 when the lane is written.
    pub enable: Value,
    /// What is written.
    pub data: Value,
}

/// The write port of a memory.
#[derive(Clone, Debug)]
pub struct WritePort {
    /// Stores with its rising edge.
    pub clock: Value,
    /// Number of the element, in as few bits as the memory needs.
    pub address: Value,
    /// Lanes that do not overlap.
    pub lanes: Vec<Lane>,
}

/// What a read port serves.
#[derive(Clone, Debug)]
pub enum ReadResult {
    /// Registers that hold the value from before a write at the same moment, each with the lowest bit that it
    /// reads.
    Registers(Vec<(RegisterId, u32)>),
    /// A value that shows the element at any time, also after later writes. The address of the port is
    /// the one that the registers with the number of the element get at the next edge.
    Always {
        /// The value to replace.
        value: Value,
        /// Names of the registers for each bit of the address, or `0` and `1`.
        address: Vec<String>,
    },
}

/// A read port of a memory.
#[derive(Clone, Debug)]
pub struct ReadPort {
    /// Reads with its rising edge.
    pub clock: Value,
    /// Number of the element, in as few bits as the memory needs.
    pub address: Value,
    /// One bit that is 1 when the port reads. Otherwise, it keeps its value.
    pub enable: Value,
    /// What the port serves.
    pub result: ReadResult,
}

/// A read without a clock.
#[derive(Clone, Debug)]
pub struct DirectRead {
    /// Number of the element, in as few bits as the memory needs.
    pub address: Value,
    /// The values to replace, which all show that element.
    pub values: Vec<Value>,
}

/// An array that fits memory cells.
#[derive(Clone, Debug)]
pub struct Memory<Read = ReadPort> {
    /// Name of the array.
    pub name: String,
    /// Width of an element.
    pub width: u32,
    /// Number of elements.
    pub depth: u32,
    /// The write port, if anything writes.
    pub write: Option<WritePort>,
    /// The read ports.
    pub reads: Vec<Read>,
    /// Value at power-on, where known.
    pub initial: Option<Bits>,
    /// Whether any value will do for a read of an element that is written at that moment.
    pub any_on_collision: bool,
}

impl Memory {
    /// Bits of an address.
    #[must_use]
    pub fn address_width(depth: u32) -> u32 {
        depth.next_power_of_two().trailing_zeros().max(1)
    }
}

impl<Read> Memory<Read> {
    fn with_reads<Other>(self, reads: Vec<Other>) -> Memory<Other> {
        let Self { name, width, depth, write, initial, any_on_collision, .. } = self;
        Memory { name, width, depth, write, reads, initial, any_on_collision }
    }
}

/// Finds the arrays whose reads all go straight into registers without resets and initial values, or have
/// an address that comes straight from registers. Use it
/// after [`infer_controls`](crate::infer_controls), which finds the enables of these registers.
#[must_use]
pub fn find_memories(module: &mut Module) -> Vec<Memory> {
    let (found, uses) = find_arrays(module);
    let mut memories = Vec::new();
    for Found { memory, array, elements } in found {
        let clock = memory.write.as_ref().map(|write| write.clock);
        let readers = uses.readers(module, &elements);
        if let Some(reads) = read_ports(module, &array, clock, readers, memory.depth) {
            memories.push(memory.with_reads(reads));
        }
    }
    memories
}

/// Finds the arrays that something writes, with all reads as they are: at any time, and with any address.
#[must_use]
pub fn find_direct_memories(module: &mut Module) -> Vec<Memory<DirectRead>> {
    let (mut found, _) = find_arrays(module);
    found.retain(|found| found.memory.write.is_some());
    let with_reads = |Found { memory, elements, .. }: Found| {
        let width = Memory::address_width(memory.depth);
        let mut reads: Vec<DirectRead> = Vec::new();
        for Element { index, value } in elements {
            let address = module.graph.extend(index, width, true);
            match reads.iter_mut().find(|read| read.address == address) {
                Some(read) => read.values.push(value),
                None => reads.push(DirectRead { address, values: vec![value] }),
            }
        }
        memory.with_reads(reads)
    };
    found.into_iter().map(with_reads).collect()
}

/// An array with one write port, or none, of which only whole elements are read.
struct Found {
    /// Still without its reads.
    memory: Memory<()>,
    array: Array,
    elements: Vec<Element>,
}

/// An element that something reads.
#[derive(Clone, Copy)]
struct Element {
    index: Value,
    value: Value,
}

fn find_arrays(module: &mut Module) -> (Vec<Found>, Uses) {
    let mut writes = Vec::new();
    for array in &module.arrays {
        let mut port = find_write(&mut module.graph, array);
        if let Some(Some(port)) = &mut port {
            port.clock = module.behind_wires(port.clock, |_| false);
        }
        writes.push(port);
    }
    let uses = Uses::new(module, &writes);
    let mut found = Vec::new();
    for (array, write) in module.arrays.iter().zip(writes) {
        let Some(elements) = uses.elements(module, array) else { continue };
        let Some(write) = write.filter(|_| !elements.is_empty()) else { continue };
        let wire = &module.wires[array.wire.0 as usize];
        let memory = Memory {
            name: wire.name.clone(),
            width: array.width,
            depth: wire.width / array.width,
            write,
            reads: Vec::new(),
            initial: array.initial.clone(),
            any_on_collision: array.any_on_collision,
        };
        found.push(Found { memory, array: array.clone(), elements });
    }
    (found, uses)
}

/// A reader of an element, and the number of the element.
struct Reader {
    index: Value,
    by: ReadBy,
}

enum ReadBy {
    /// A register stores bits from `lo` on.
    Register { register: RegisterId, lo: u32 },
    /// Something else uses the value.
    Value(Value),
}

/// The read ports for all readers, or `None` if memory cells cannot serve one of them.
fn read_ports(
    module: &mut Module,
    array: &Array,
    clock: Option<Value>,
    readers: Vec<Reader>,
    depth: u32,
) -> Option<Vec<ReadPort>> {
    let mut ports: Vec<ReadPort> = Vec::new();
    for Reader { index, by } in readers {
        let (register, lo) = match by {
            ReadBy::Register { register, lo } => (register, lo),
            ReadBy::Value(value) => {
                let mut source = AddressSource { module, clock, starts: false };
                let (next, mut address) = source.follow(index)?;
                let (clock, starts) = (source.clock?, source.starts);
                // The cells cannot show a known element before the first edge.
                if starts && array.initial.as_ref().is_some_and(|bits| !bits.is_all_unknown()) {
                    return None;
                }
                let width = Memory::address_width(depth);
                address.resize(width as usize, address.last()?.clone());
                let (address_next, enable) =
                    (module.graph.extend(next, width, true), module.graph.number(1, 1));
                let result = ReadResult::Always { value, address };
                ports.push(ReadPort { clock, address: address_next, enable, result });
                continue;
            }
        };
        let source = &module.registers[register.0 as usize];
        let clock = module.behind_wires(source.clock, |_| false);
        let graph = &mut module.graph;
        let enable = source.enable.unwrap_or_else(|| graph.number(1, 1));
        let address = graph.extend(index, Memory::address_width(depth), true);
        let same = |port: &&mut ReadPort| {
            (port.clock, port.address, port.enable) == (clock, address, enable)
        };
        let same = ports.iter_mut().filter(same).find_map(|port| match &mut port.result {
            ReadResult::Registers(registers) => Some(registers),
            ReadResult::Always { .. } => None,
        });
        if let Some(registers) = same {
            registers.push((register, lo));
        } else {
            let result = ReadResult::Registers(vec![(register, lo)]);
            ports.push(ReadPort { clock, address, enable, result });
        }
    }
    Some(ports)
}

/// Follows the number of an element back to registers.
struct AddressSource<'a> {
    module: &'a mut Module,
    /// The clock that all of them must have.
    clock: Option<Value>,
    /// Whether one of them has a known value at power-on.
    starts: bool,
}

impl AddressSource<'_> {
    /// What a value becomes with the next edge, and the names of its bits. `None` if it has other sources than
    /// registers with the same rising edge.
    fn follow(&mut self, value: Value) -> Option<(Value, Vec<String>)> {
        let value = self.module.behind_wires(value, |_| false);
        let width = self.module.graph.width(value);
        match self.module.graph.node(value).op {
            Op::Constant(_) => {
                let bits = self.module.graph.constant_of(value)?;
                let names =
                    (0..width).map(|bit| bits.get(bit).map(|bit| u8::from(bit).to_string()));
                Some((value, names.collect::<Option<_>>()?))
            }
            Op::Slice { of, lo } => {
                let (next, names) = self.follow(of)?;
                let names = names[lo as usize..(lo + width) as usize].to_vec();
                Some((self.module.graph.slice(next, lo, width), names))
            }
            Op::SignExtend(of) => {
                let (next, mut names) = self.follow(of)?;
                names.resize(width as usize, names.last()?.clone());
                Some((self.module.graph.extend(next, width, true), names))
            }
            Op::Concat(list) => {
                let (mut parts, mut all) = (Vec::new(), Vec::new());
                for part in self.module.graph.list(list).to_vec() {
                    let (next, names) = self.follow(part)?;
                    parts.push(next);
                    all.extend(names);
                }
                Some((self.module.graph.concat(&parts), all))
            }
            Op::Register(id) => self.register(id),
            _ => None,
        }
    }

    fn register(&mut self, id: RegisterId) -> Option<(Value, Vec<String>)> {
        let register = self.module.registers[id.0 as usize].clone();
        let clock = self.module.behind_wires(register.clock, |_| false);
        let data = self.module.behind_wires(register.next, |_| false);
        // The result of another memory would have to be known a clock earlier.
        let data = match self.module.graph.node(data).op {
            Op::Slice { of, .. } => self.module.behind_wires(of, |_| false),
            _ => data,
        };
        let from_array = matches!(self.module.graph.node(data).op, Op::Select { .. });
        let same_clock = *self.clock.get_or_insert(clock) == clock;
        if !same_clock || register.falling || register.async_reset.is_some() || from_array {
            return None;
        }
        self.starts |= register.initial.as_ref().is_some_and(|bits| !bits.is_all_unknown());
        let graph = &mut self.module.graph;
        let mut next = register.next;
        if let Some(enable) = register.enable {
            next = graph.mux(enable, next, register.hold);
        }
        if let Some(reset) = register.sync_reset {
            let value = graph.constant(reset.value);
            next = graph.mux(reset.active, value, next);
        }
        Some((next, register.names))
    }
}

/// The write port of an array, `Some(None)` if nothing writes, or `None` if it does not fit one port.
fn find_write(graph: &mut Graph, array: &Array) -> Option<Option<WritePort>> {
    let Some((clock, next)) = array.write else { return Some(None) };
    let mut walk = Walk { graph, width: array.width, writes: Vec::new(), steps: 0 };
    let (wire, always) =
        (walk.graph.wire(array.wire, walk.graph.width(next)), walk.graph.number(1, 1));
    walk.collect(next, wire, always)?;
    // The last write was found first.
    let mut writes = walk.writes;
    writes.reverse();
    let depth = graph.width(next) / array.width;
    let index = writes.first()?.index;
    if writes.iter().any(|write| write.index != index) {
        return None;
    }
    let address_width = Memory::address_width(depth);
    let address = graph.extend(index, address_width, true);
    // Writes outside of the array have no effect.
    let wide = graph.width(index).max(address_width + 1);
    let signed = graph.extend(index, wide, true);
    let high = graph.slice(signed, address_width, wide - address_width);
    let outside = graph.reduce_or(high);
    let inside = graph.not(outside);
    let lanes = lanes(graph, &writes, array.width, inside);
    Some(Some(WritePort { clock, address, lanes }))
}

/// A write to some bits of one element.
struct Write {
    enable: Value,
    index: Value,
    lo: u32,
    data: Value,
}

/// Takes the value of an array after a procedure apart.
struct Walk<'a> {
    graph: &'a mut Graph,
    width: u32,
    /// The writes, the last one first.
    writes: Vec<Write>,
    steps: u32,
}

impl Walk<'_> {
    /// Collects the writes that lead from `base` to `value` while `enable` is 1. Returns `None` if something
    /// else does.
    fn collect(&mut self, mut value: Value, base: Value, enable: Value) -> Option<()> {
        while value != base {
            self.steps += 1;
            if self.writes.len() > MAX_WRITES || self.steps > MAX_STEPS {
                return None;
            }
            value = match self.graph.node(value).op {
                Op::Insert { of, index, data, stride, lo } if stride == self.width => {
                    self.writes.push(Write { enable, index, lo, data });
                    of
                }
                Op::Mux { select, when_true, when_false } => {
                    let otherwise = self.graph.not(select);
                    self.branch(when_true, when_false, select, enable)
                        .or_else(|| self.branch(when_false, when_true, otherwise, enable))
                        .or_else(|| {
                            self.branch(when_true, base, select, enable)?;
                            self.branch(when_false, base, otherwise, enable)
                        })?
                }
                Op::OneHotMux(list) => {
                    let list = self.graph.list(list).to_vec();
                    for arm in list[1..].as_chunks::<2>().0 {
                        self.branch(arm[1], list[0], arm[0], enable)?;
                    }
                    list[0]
                }
                _ => return None,
            };
        }
        Some(())
    }

    /// Collects the writes of a branch on top of another value, and returns that value.
    fn branch(&mut self, value: Value, base: Value, select: Value, enable: Value) -> Option<Value> {
        let (count, enable) = (self.writes.len(), self.graph.and(enable, select));
        let found = self.collect(value, base, enable);
        if found.is_none() {
            self.writes.truncate(count);
        }
        found.map(|()| base)
    }
}

/// Splits an element where the writes that reach a bit change.
fn lanes(graph: &mut Graph, writes: &[Write], width: u32, inside: Value) -> Vec<Lane> {
    let mut ends = vec![0, width];
    for write in writes {
        ends.extend([write.lo, write.lo + graph.width(write.data)]);
    }
    ends.sort_unstable();
    ends.dedup();
    let mut lanes = Vec::new();
    for pair in ends.windows(2).filter(|pair| pair[1] <= width) {
        let (lo, width) = (pair[0], pair[1] - pair[0]);
        let (mut enable, mut data) = (graph.number(1, 0), graph.unknown(width));
        for write in writes {
            if write.lo <= lo && lo < write.lo + graph.width(write.data) {
                let bits = graph.slice(write.data, lo - write.lo, width);
                enable = graph.or(enable, write.enable);
                data = graph.mux(write.enable, bits, data);
            }
        }
        let enable = graph.and(enable, inside);
        lanes.push(Lane { lo, width, enable, data });
    }
    lanes
}

/// What reads a value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Node(Value),
    /// The data input of a register.
    Register(RegisterId),
    Other,
}

/// Everything that reads the arrays of a module, and that reads what they give.
struct Uses {
    of: FxHashMap<Value, Vec<Use>>,
}

impl Uses {
    /// Follows the design from its outputs on. Of an array with a write port, only the port counts.
    fn new(module: &Module, writes: &[Option<Option<WritePort>>]) -> Self {
        let ports: FxHashMap<WireId, &Option<WritePort>> = module
            .arrays
            .iter()
            .zip(writes)
            .filter_map(|(array, write)| Some((array.wire, write.as_ref()?)))
            .collect();
        let arrays: FxHashSet<WireId> = module.arrays.iter().map(|array| array.wire).collect();
        let mut of: FxHashMap<Value, Vec<Use>> = FxHashMap::default();
        let mut seen = vec![false; module.graph.nodes().len()];
        let outputs = module.ports.iter().filter_map(|port| port.value);
        let mut stack: Vec<(Value, Use)> = outputs.map(|value| (value, Use::Other)).collect();
        while let Some((value, by)) = stack.pop() {
            let value = module.behind_wires(value, |wire| arrays.contains(&wire));
            let op = module.graph.node(value).op;
            if matches!(op, Op::Wire(_) | Op::Select { .. } | Op::Slice { .. }) {
                of.entry(value).or_default().push(by);
            }
            if std::mem::replace(&mut seen[value.0 as usize], true) {
                continue;
            }
            module.graph.for_operands(value, |operand| stack.push((operand, Use::Node(value))));
            let other = |value: Value| (value, Use::Other);
            match op {
                Op::Wire(wire) => match ports.get(&wire) {
                    Some(Some(port)) => {
                        stack.extend([port.clock, port.address].map(other));
                        stack.extend(port.lanes.iter().flat_map(|l| [l.enable, l.data]).map(other));
                    }
                    Some(None) => {}
                    None => {
                        let drivers = &module.wires[wire.0 as usize].drivers;
                        stack.extend(drivers.iter().map(|driver| other(driver.value)));
                    }
                },
                Op::Register(id) => {
                    let register = &module.registers[id.0 as usize];
                    stack.push((register.next, Use::Register(id)));
                    stack.extend(register.controls().map(other));
                }
                _ => {}
            }
        }
        Self { of }
    }

    fn of(&self, value: Value) -> &[Use] {
        self.of.get(&value).map_or(&[], Vec::as_slice)
    }

    /// The elements of an array that something reads, or `None` if something reads the array in another way.
    fn elements(&self, module: &Module, array: &Array) -> Option<Vec<Element>> {
        let graph = &module.graph;
        let is_array = |&value: &Value| graph.node(value).op == Op::Wire(array.wire);
        let wire = self.of.keys().copied().find(is_array)?;
        let mut elements = Vec::new();
        for &by in self.of(wire) {
            let Use::Node(value) = by else { return None };
            let Op::Select { index, stride, .. } = graph.node(value).op else { return None };
            if stride != array.width || graph.width(value) != array.width {
                return None;
            }
            elements.push(Element { index, value });
        }
        elements.sort_by_key(|element| element.value);
        Some(elements)
    }

    /// What uses each element, registers first.
    fn readers(&self, module: &Module, elements: &[Element]) -> Vec<Reader> {
        let mut readers = Vec::new();
        for &Element { index, value } in elements {
            match self.registers(module, value) {
                Some(registers) => {
                    let by = registers
                        .into_iter()
                        .map(|(register, lo)| ReadBy::Register { register, lo });
                    readers.extend(by.map(|by| Reader { index, by }));
                }
                None => readers.push(Reader { index, by: ReadBy::Value(value) }),
            }
        }
        readers.sort_by_key(|reader| match reader.by {
            ReadBy::Register { register, .. } => (0, register.0),
            ReadBy::Value(value) => (1, value.0),
        });
        readers
    }

    /// The registers that store a value, each with its lowest bit, or `None` if something else reads it.
    fn registers(&self, module: &Module, value: Value) -> Option<Vec<(RegisterId, u32)>> {
        let mut registers = Vec::new();
        for &by in self.of(value) {
            let (lo, users) = match by {
                Use::Node(slice) => match module.graph.node(slice).op {
                    Op::Slice { lo, .. } => (lo, self.of(slice)),
                    _ => return None,
                },
                _ => (0, &[by][..]),
            };
            for &by in users {
                let Use::Register(register) = by else { return None };
                if !module.registers[register.0 as usize].only_stores() {
                    return None;
                }
                registers.push((register, lo));
            }
        }
        Some(registers)
    }
}

/// Whether two bits can never be 1 together, as far as their conditions show it.
#[must_use]
pub fn exclude_each_other(graph: &mut Graph, a: Value, b: Value) -> bool {
    let (a, b) = (conditions(graph, a), conditions(graph, b));
    a.iter().any(|&condition| {
        let opposite = graph.not(condition);
        b.contains(&opposite) || graph.constant_of(condition).is_some_and(Bits::is_zero)
    })
}

/// The bits that must all be 1 for a value to be 1.
fn conditions(graph: &mut Graph, value: Value) -> Vec<Value> {
    let (mut found, mut stack) = (Vec::new(), vec![value]);
    while let Some(value) = stack.pop() {
        match graph.node(value).op {
            Op::And(a, b) => stack.extend([a, b]),
            // `!(a | b)` needs both to be 0.
            Op::Not(inner) => match graph.node(inner).op {
                Op::Or(a, b) => stack.extend([graph.not(a), graph.not(b)]),
                _ => found.push(value),
            },
            _ => found.push(value),
        }
    }
    found
}
