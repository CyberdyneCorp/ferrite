//! The logic cells of ECP5 FPGAs.

use ferrite_aig::Network;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::flops::reset_in_logic;
use crate::netlist::{AdderBit, Cell, CellKind, Net, Netlist, Primitive};

const ZERO: Net = Net::Constant(false);
const ONE: Net = Net::Constant(true);

/// Changes flip-flops into what the FPGA has: one reset, which gives the same value as power-on. Optimization
/// should come after it. Returns the number of flip-flops whose asynchronous reset gives another value than
/// they should have at power-on, and that lose the latter.
pub fn adapt_to_ecp5(network: &mut Network) -> usize {
    let mut lost = 0;
    for flop in &mut network.flops {
        let initial = flop.initial;
        let differs = |value: bool| initial.is_some_and(|initial| initial != value);
        if flop.sync_reset.is_some_and(|(_, value)| flop.async_reset.is_some() || differs(value)) {
            reset_in_logic(&mut network.aig, flop);
        }
        if flop.async_reset.is_some_and(|(_, value)| differs(value)) {
            flop.initial = None;
            lost += 1;
        }
    }
    lost
}

/// Most inputs of a LUT. With 6, PicoRV32 gets larger and no faster.
pub(crate) const LUT_INPUTS: usize = 5;

/// Gives LUTs with up to five inputs and flip-flops the names and pins of the FPGA's cells.
pub(crate) fn name_cells(netlist: &mut Netlist) {
    for Cell { name, kind } in std::mem::take(&mut netlist.cells) {
        match kind {
            CellKind::Lut { inputs, table, output } => {
                add_lut(netlist, &name, &inputs, table, output);
            }
            CellKind::Flop { .. } => {
                let kind = CellKind::Primitive(flop(&kind));
                netlist.cells.push(Cell { name, kind });
            }
            kind => netlist.cells.push(Cell { name, kind }),
        }
    }
}

fn push(netlist: &mut Netlist, name: &str, primitive: Primitive) {
    netlist.cells.push(Cell { name: name.to_owned(), kind: CellKind::Primitive(primitive) });
}

/// Adds a LUT. With 5 inputs, the last one chooses between two smaller LUTs.
fn add_lut(netlist: &mut Netlist, name: &str, inputs: &[Net], table: u64, output: Net) {
    let &[ref rest @ .., choice] = inputs else { unreachable!("every LUT has an input") };
    if rest.len() < 4 {
        push(netlist, name, lut4(inputs, table, output));
        return;
    }
    let [low, high] = [("low", table & 0xFFFF), ("high", table >> 16)].map(|(half, table)| {
        let wire = netlist.add_wire();
        push(netlist, &format!("{name}${half}"), lut4(rest, table, wire));
        wire
    });
    let primitive = Primitive {
        kind: "PFUMX".into(),
        parameters: Vec::new(),
        attributes: Vec::new(),
        inputs: vec![("BLUT", vec![low]), ("ALUT", vec![high]), ("C0", vec![choice])],
        outputs: vec![("Z", vec![output])],
    };
    push(netlist, name, primitive);
}

fn lut4(inputs: &[Net], table: u64, output: Net) -> Primitive {
    let net = |at: usize| vec![inputs.get(at).copied().unwrap_or(ZERO)];
    // The table repeats for inputs that are not in use.
    let used = (1usize << inputs.len()) - 1;
    let table: String =
        (0..16).rev().map(|at| if table >> (at & used) & 1 == 1 { '1' } else { '0' }).collect();
    Primitive {
        kind: "LUT4".into(),
        parameters: vec![("INIT", table)],
        attributes: Vec::new(),
        inputs: ["A", "B", "C", "D"]
            .into_iter()
            .enumerate()
            .map(|(at, pin)| (pin, net(at)))
            .collect(),
        outputs: vec![("Z", vec![output])],
    }
}

/// Every control of a flip-flop can be inverted.
fn flop(flop: &CellKind) -> Primitive {
    let CellKind::Flop { clock, data, output, async_reset, sync_reset, enable, initial } = flop
    else {
        unreachable!("only flip-flops get here")
    };
    let choose = |high: bool, name: &str| if high { name } else { "INV" }.to_owned();
    let reset = async_reset.or(*sync_reset);
    let value = reset.map_or(*initial == Some(true), |(_, value)| value);
    let mut parameters = vec![
        ("GSR", "DISABLED".to_owned()),
        ("CLKMUX", choose(clock.high, "CLK")),
        // A text of digits would be a number without the space.
        ("CEMUX", enable.map_or("1 ".to_owned(), |enable| choose(enable.high, "CE"))),
        ("LSRMUX", reset.map_or("LSR".to_owned(), |(reset, _)| choose(reset.high, "LSR"))),
        ("REGSET", if value { "SET" } else { "RESET" }.to_owned()),
    ];
    if reset.is_some() {
        let mode = if async_reset.is_some() { "ASYNC" } else { "LSR_OVER_CE" };
        parameters.push(("SRMODE", mode.to_owned()));
    }
    let mut inputs = vec![
        ("CLK", vec![clock.net]),
        ("DI", vec![*data]),
        ("LSR", vec![reset.map_or(ZERO, |(reset, _)| reset.net)]),
    ];
    inputs.extend(enable.map(|enable| ("CE", vec![enable.net])));
    Primitive {
        kind: "TRELLIS_FF".into(),
        parameters,
        attributes: Vec::new(),
        inputs,
        outputs: vec![("Q", vec![*output])],
    }
}

/// Half of a carry cell: adds two bits and the carry.
struct Half {
    a: Net,
    b: Net,
    sum: Option<Net>,
}

/// Builds adders from carry cells. Each cell has two bits, and its carry goes only to the next cell. So a chain
/// starts with one more bit if its carry comes from other logic.
///
/// # Panics
///
/// When a carry goes anywhere else than to the next bit, which [`ferrite_aig::Adder`] rules out.
pub(crate) fn add_chains(netlist: &mut Netlist, bits: &[AdderBit]) {
    let carries: FxHashSet<Net> = bits.iter().filter_map(|bit| bit.carry).collect();
    let next: FxHashMap<Net, &AdderBit> = bits.iter().map(|bit| (bit.inputs[2], bit)).collect();
    let mut placed = 0;
    for start in bits.iter().filter(|bit| !carries.contains(&bit.inputs[2])) {
        let mut halves = Vec::new();
        let mut entry = start.inputs[2];
        if !matches!(entry, Net::Constant(_)) {
            halves.push(Half { a: entry, b: entry, sum: None });
            entry = ZERO;
        }
        let mut bit = Some(start);
        while let Some(&AdderBit { inputs: [a, b, _], sum, carry }) = bit {
            halves.push(Half { a, b, sum });
            placed += 1;
            bit = carry.map(|carry| next[&carry]);
        }
        add_cells(netlist, &halves, entry);
    }
    assert_eq!(placed, bits.len(), "a carry goes to one bit");
}

fn add_cells(netlist: &mut Netlist, halves: &[Half], mut carry: Net) {
    // With one input 0 and one 1, this gives the sum of the others, and the first of them as the carry if both
    // are equal.
    const TABLE: &str = "1001011010101010";
    for pair in halves.chunks(2) {
        let empty = Half { a: ZERO, b: ZERO, sum: None };
        let (low, high) = (&pair[0], pair.get(1).unwrap_or(&empty));
        let pins = ["CIN", "A0", "B0", "C0", "D0", "A1", "B1", "C1", "D1"];
        let nets = [carry, low.a, low.b, ZERO, ONE, high.a, high.b, ZERO, ONE];
        // nextpnr needs all outputs, also those that nothing reads.
        let [low, high] = [low.sum, high.sum].map(|sum| sum.unwrap_or_else(|| netlist.add_wire()));
        carry = netlist.add_wire();
        let outputs = vec![("S0", vec![low]), ("S1", vec![high]), ("COUT", vec![carry])];
        let name = format!("add${}", netlist.cells.len());
        let primitive = Primitive {
            kind: "CCU2C".into(),
            parameters: vec![
                ("INIT0", TABLE.into()),
                ("INIT1", TABLE.into()),
                ("INJECT1_0", "NO".into()),
                ("INJECT1_1", "NO".into()),
            ],
            attributes: Vec::new(),
            inputs: pins.into_iter().zip(nets).map(|(pin, net)| (pin, vec![net])).collect(),
            outputs,
        };
        push(netlist, &name, primitive);
    }
}
