//! The JSON netlists of Yosys, which nextpnr reads too.

use std::fmt::Write as _;

use ferrite_ir::Direction;
use ferrite_map::{Cell, CellKind, Control, Net, Netlist, NetlistPort, Primitive};
use rustc_hash::FxHashMap;

/// Writes a design in the JSON format of Yosys. LUTs and flip-flops have the names of its internal
/// cells, such as `$lut` and `$_DFF_P_`.
#[must_use]
pub fn write_json(netlist: &Netlist) -> String {
    let mut out = String::with_capacity(netlist.cells.len() * 300 + 1000);
    out.push_str("{\n  \"creator\": \"Ferrite ");
    out.push_str(env!("CARGO_PKG_VERSION"));
    out.push_str("\",\n  \"modules\": {\n    ");
    text(&mut out, &netlist.name);
    out.push_str(": {\n      \"attributes\": { \"top\": \"");
    let _ = write!(out, "{:032b}", 1);
    out.push_str("\" },\n      \"ports\": {");
    entries(&mut out, &netlist.ports, |out, port| {
        text(out, &port.name);
        let direction = match port.direction {
            Direction::Input => "input",
            Direction::Output => "output",
        };
        let _ = write!(out, ": {{ \"direction\": \"{direction}\"");
        bits(out, &port.bits);
        range(out, port);
        out.push_str(" }");
    });
    out.push_str("},\n      \"cells\": {");
    entries(&mut out, &netlist.cells, cell);
    out.push_str("},\n      \"netnames\": {");
    net_names(&mut out, netlist);
    out.push_str("}\n    }\n  }\n}\n");
    out
}

fn entries<T>(out: &mut String, list: &[T], mut f: impl FnMut(&mut String, &T)) {
    for (at, entry) in list.iter().enumerate() {
        out.push_str(if at == 0 { "\n        " } else { ",\n        " });
        f(out, entry);
    }
    out.push_str("\n      ");
}

fn text(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn net(out: &mut String, net: Net) {
    // Yosys counts wires from 2, as 0 and 1 could be mistaken for constants.
    let _ = match net {
        Net::Constant(bit) => write!(out, "\"{}\"", u8::from(bit)),
        Net::Wire(number) => write!(out, "{}", number + 2),
    };
}

fn bits(out: &mut String, nets: &[Net]) {
    out.push_str(", \"bits\": [");
    list(out, nets);
    out.push(']');
}

fn list(out: &mut String, nets: &[Net]) {
    for (at, &bit) in nets.iter().enumerate() {
        out.push_str(if at == 0 { " " } else { ", " });
        net(out, bit);
    }
    out.push(' ');
}

fn range(out: &mut String, port: &NetlistPort) {
    if port.offset != 0 {
        let _ = write!(out, ", \"offset\": {}", port.offset);
    }
    if port.ascending {
        out.push_str(", \"upto\": 1");
    }
}

fn cell(out: &mut String, cell: &Cell) {
    text(out, &cell.name);
    match &cell.kind {
        CellKind::Lut { inputs, table, output } => {
            let (width, count) = (inputs.len(), 1usize << inputs.len());
            let _ = write!(
                out,
                ": {{ \"type\": \"$lut\", \"parameters\": {{ \"LUT\": \"{table:0count$b}\", \
                 \"WIDTH\": \"{width:032b}\" }}, \"port_directions\": {{ \"A\": \"input\", \
                 \"Y\": \"output\" }}, \"connections\": {{ \"A\": ["
            );
            list(out, inputs);
            out.push_str("], \"Y\": [ ");
            net(out, *output);
            out.push_str(" ] } }");
        }
        CellKind::Flop { clock, data, output, async_reset, sync_reset, enable, .. } => {
            let kind = flop_type(*clock, *async_reset, *sync_reset, *enable);
            let reset = async_reset.or(*sync_reset).map(|(control, _)| control.net);
            let inputs = [("C", Some(clock.net)), ("D", Some(*data)), ("R", reset)];
            let enable = ("E", enable.map(|enable| enable.net));
            let inputs: Vec<(&str, Net)> = inputs
                .into_iter()
                .chain([enable])
                .filter_map(|(name, net)| net.map(|net| (name, net)))
                .collect();
            pins(out, &kind, &inputs, ("Q", *output));
        }
        CellKind::Library { cell, inputs, output } => {
            let inputs: Vec<_> = inputs.iter().map(|(name, net)| (&**name, *net)).collect();
            pins(out, cell, &inputs, (&output.0, output.1));
        }
        CellKind::Primitive(cell) => primitive(out, cell),
    }
}

fn pins(out: &mut String, kind: &str, inputs: &[(&str, Net)], output: (&str, Net)) {
    out.push_str(": { \"type\": ");
    text(out, kind);
    out.push_str(", \"port_directions\": { ");
    for (name, _) in inputs {
        text(out, name);
        out.push_str(": \"input\", ");
    }
    text(out, output.0);
    out.push_str(": \"output\" }, \"connections\": { ");
    for (name, wire) in inputs {
        text(out, name);
        out.push_str(": [ ");
        net(out, *wire);
        out.push_str(" ], ");
    }
    text(out, output.0);
    out.push_str(": [ ");
    net(out, output.1);
    out.push_str(" ] } }");
}

fn primitive(out: &mut String, cell: &Primitive) {
    let list_of = |out: &mut String, count: usize, write: &mut dyn FnMut(&mut String, usize)| {
        for at in 0..count {
            out.push_str(if at == 0 { " " } else { ", " });
            write(out, at);
        }
    };
    let pins: Vec<_> = cell.inputs.iter().map(|pin| (pin, "input")).collect();
    let pins: Vec<_> = pins.into_iter().chain(cell.outputs.iter().map(|p| (p, "output"))).collect();
    let _ = write!(out, ": {{ \"type\": \"{}\", \"parameters\": {{", cell.kind);
    list_of(out, cell.parameters.len(), &mut |out, at| {
        let (name, bits) = &cell.parameters[at];
        let _ = write!(out, "\"{name}\": \"{bits}\"");
    });
    out.push_str(" }, \"attributes\": {");
    list_of(out, cell.attributes.len(), &mut |out, at| {
        let (name, value) = &cell.attributes[at];
        text(out, name);
        out.push_str(": ");
        text(out, value);
    });
    out.push_str(" }, \"port_directions\": {");
    list_of(out, pins.len(), &mut |out, at| {
        let ((name, _), direction) = pins[at];
        let _ = write!(out, "\"{name}\": \"{direction}\"");
    });
    out.push_str(" }, \"connections\": {");
    list_of(out, pins.len(), &mut |out, at| {
        let ((name, nets), _) = pins[at];
        let _ = write!(out, "\"{name}\": [");
        list(out, nets);
        out.push(']');
    });
    out.push_str(" } }");
}

/// The name of the internal cell of Yosys, in which letters tell the polarity of each control.
fn flop_type(
    clock: Control,
    async_reset: Option<(Control, bool)>,
    sync_reset: Option<(Control, bool)>,
    enable: Option<Control>,
) -> String {
    let polarity = |control: Control| if control.high { 'P' } else { 'N' };
    let mut name = String::from(if async_reset.is_none() && sync_reset.is_some() {
        "$_SDFF"
    } else {
        "$_DFF"
    });
    if enable.is_some() {
        name.push('E');
    }
    name.push('_');
    name.push(polarity(clock));
    if let Some((control, value)) = async_reset.or(sync_reset) {
        name.push(polarity(control));
        name.push(if value { '1' } else { '0' });
    }
    name.extend(enable.map(polarity));
    name.push('_');
    name
}

fn net_names(out: &mut String, netlist: &Netlist) {
    let mut initial: FxHashMap<Net, bool> = FxHashMap::default();
    for cell in &netlist.cells {
        if let CellKind::Flop { output, initial: Some(value), .. } = &cell.kind {
            initial.insert(*output, *value);
        }
    }
    // A register may have the name of the port that it drives.
    let is_port = |name: &str| netlist.ports.iter().any(|port| port.name == name);
    let names: Vec<_> = netlist.names.iter().filter(|(name, _)| !is_port(name)).collect();
    for (at, (name, wire)) in names.iter().enumerate() {
        out.push_str(if at == 0 { "\n        " } else { ",\n        " });
        text(out, name);
        out.push_str(": { \"hide_name\": 0");
        bits(out, &[*wire]);
        match initial.get(wire) {
            Some(value) => {
                let _ =
                    write!(out, ", \"attributes\": {{ \"init\": \"{}\" }} }}", u8::from(*value));
            }
            None => out.push_str(", \"attributes\": { } }"),
        }
    }
    for (at, port) in netlist.ports.iter().enumerate() {
        out.push_str(if at == 0 && names.is_empty() { "\n        " } else { ",\n        " });
        text(out, &port.name);
        out.push_str(": { \"hide_name\": 0");
        bits(out, &port.bits);
        range(out, port);
        let known: Vec<_> = port.bits.iter().map(|bit| initial.get(bit)).collect();
        if port.direction == Direction::Output && known.iter().any(Option::is_some) {
            let digit = |bit: &Option<&bool>| bit.map_or('x', |bit| if *bit { '1' } else { '0' });
            let digits: String = known.iter().rev().map(digit).collect();
            let _ = write!(out, ", \"attributes\": {{ \"init\": \"{digits}\" }}");
        }
        out.push_str(" }");
    }
    out.push_str("\n      ");
}
