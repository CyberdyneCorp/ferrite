//! The logic cells of iCE40 FPGAs.

use ferrite_aig::{Aig, Lit, Network};

use crate::netlist::{Cell, CellKind, Control, Net, Netlist, Primitive};

/// Changes flip-flops into what the FPGA has: 0 at power-on, one reset, and a synchronous reset that acts
/// only with the enable. Optimization should come after it.
///
/// A flip-flop with the value 1 at power-on stores the inverse, and `$inverse` is added to its name.
#[must_use]
pub fn adapt_to_ice40(network: &Network) -> Network {
    let mut network = invert_registers(network);
    for at in 0..network.flops.len() {
        let mut flop = network.flops[at].clone();
        let aig = &mut network.aig;
        if let Some((active, value)) = flop.sync_reset {
            flop.enable = flop.enable.map(|enable| aig.or(enable, active));
            if flop.async_reset.is_some() {
                flop.sync_reset = None;
                let kept = if value { !flop.data } else { flop.data };
                flop.data = aig.and(!active, kept).flip(value);
            }
        }
        network.flops[at] = flop;
    }
    network
}

fn invert_registers(network: &Network) -> Network {
    let old = &network.aig;
    let inverse = |flop: &ferrite_aig::Flop| flop.initial == Some(true);
    if !network.flops.iter().any(inverse) {
        return network.clone();
    }
    let (mut aig, mut map) = (Aig::default(), vec![Lit::FALSE; old.len()]);
    let mut inverted = vec![false; old.len()];
    for flop in network.flops.iter().filter(|flop| inverse(flop)) {
        inverted[flop.output.node() as usize] = true;
    }
    for node in 1..old.len() as u32 {
        if let Some(fanins) = old.fanins(node) {
            let [a, b] = fanins.map(|lit| map[lit.node() as usize].flip(lit.inverted()));
            map[node as usize] = aig.and(a, b);
        } else {
            map[node as usize] = aig.copy_input(old, node, &map).flip(inverted[node as usize]);
        }
    }
    let mut network = network.with_logic(aig, &map);
    for flop in network.flops.iter_mut().filter(|flop| inverse(flop)) {
        flop.name.push_str("$inverse");
        flop.output = !flop.output;
        flop.data = !flop.data;
        flop.initial = Some(false);
        for reset in [&mut flop.async_reset, &mut flop.sync_reset].into_iter().flatten() {
            reset.1 = !reset.1;
        }
    }
    network
}

/// Gives LUTs with up to four inputs and flip-flops the names and pins of the FPGA's cells. The
/// flip-flops must come from [`adapt_to_ice40`], and their enables and resets must act while high.
pub(crate) fn name_cells(netlist: &mut Netlist) {
    for Cell { kind, .. } in &mut netlist.cells {
        let primitive = match kind {
            CellKind::Lut { inputs, table, output } => lut(inputs, *table, *output),
            CellKind::Flop { clock, data, output, async_reset, sync_reset, enable, .. } => {
                let pins = [("C", clock.net), ("D", *data)];
                flop(*clock, &pins, *output, *async_reset, *sync_reset, *enable)
            }
            CellKind::Library { .. } | CellKind::Primitive(_) => continue,
        };
        *kind = CellKind::Primitive(primitive);
    }
}

fn lut(inputs: &[Net], table: u64, output: Net) -> Primitive {
    let pins = ["I0", "I1", "I2", "I3"];
    let net = |at: usize| inputs.get(at).copied().unwrap_or(Net::Constant(false));
    // The table repeats for inputs that are not in use.
    let used = (1usize << inputs.len()) - 1;
    let table: String =
        (0..16).rev().map(|at| if table >> (at & used) & 1 == 1 { '1' } else { '0' }).collect();
    Primitive {
        kind: "SB_LUT4".into(),
        parameters: vec![("LUT_INIT", table)],
        attributes: Vec::new(),
        inputs: pins.into_iter().enumerate().map(|(at, pin)| (pin, vec![net(at)])).collect(),
        outputs: vec![("O", vec![output])],
    }
}

/// One bit of a carry chain. The LUT has the inputs on the pins for which nextpnr puts both cells in one
/// place.
pub(crate) fn adder(inputs: [Net; 3], sum: Option<Net>, carry: Option<Net>) -> Vec<Primitive> {
    let [a, b, c] = inputs;
    let sum = sum.map(|sum| {
        // The first input is not in use.
        lut(&[Net::Constant(false), a, b, c], 0xC33C, sum)
    });
    let carry = carry.map(|carry| Primitive {
        kind: "SB_CARRY".into(),
        parameters: Vec::new(),
        attributes: Vec::new(),
        inputs: vec![("I0", vec![a]), ("I1", vec![b]), ("CI", vec![c])],
        outputs: vec![("CO", vec![carry])],
    });
    sum.into_iter().chain(carry).collect()
}

/// The name has a letter for the falling edge, the enable and the reset, in this order.
fn flop(
    clock: Control,
    pins: &[(&'static str, Net)],
    output: Net,
    async_reset: Option<(Control, bool)>,
    sync_reset: Option<(Control, bool)>,
    enable: Option<Control>,
) -> Primitive {
    let mut kind = String::from("SB_DFF");
    let mut inputs: Vec<_> = pins.iter().map(|&(pin, net)| (pin, vec![net])).collect();
    if !clock.high {
        kind.push('N');
    }
    if let Some(enable) = enable {
        kind.push('E');
        inputs.push(("E", vec![enable.net]));
    }
    if async_reset.is_none() && sync_reset.is_some() {
        kind.push('S');
    }
    if let Some((reset, value)) = async_reset.or(sync_reset) {
        let pin = if value { "S" } else { "R" };
        kind.push_str(pin);
        inputs.push((pin, vec![reset.net]));
    }
    Primitive {
        kind,
        parameters: Vec::new(),
        attributes: Vec::new(),
        inputs,
        outputs: vec![("Q", vec![output])],
    }
}
