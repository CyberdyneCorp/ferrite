//! Chooses flip-flops from a library.

use ferrite_aig::{Aig, Flop, Lit, Network};
use ferrite_liberty::{FlipFlop, Library};

/// A flip-flop of the library for one of the design, and the signals that it needs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ChosenFlop {
    /// Number of the flip-flop in the library.
    pub(crate) cell: usize,
    /// Number of the output pin in use.
    pub(crate) output: usize,
    /// Whether that output has the inverse of the value.
    pub(crate) inverted: bool,
    pub(crate) data: Lit,
    pub(crate) clock: Lit,
    pub(crate) clear: Option<Lit>,
    pub(crate) preset: Option<Lit>,
    pub(crate) enable: Option<Lit>,
}

impl ChosenFlop {
    pub(crate) fn inputs(&self) -> impl Iterator<Item = Lit> + use<> {
        let data = [Some(self.data), Some(self.clock)];
        data.into_iter().chain([self.clear, self.preset, self.enable]).flatten()
    }
}

/// Moves synchronous controls into the logic before flip-flops, where the library has no flip-flop
/// with them. [`map_cells`](crate::map_cells) needs this, and optimization should come after it.
pub fn adapt_flops(network: &mut Network, library: &Library) {
    for at in 0..network.flops.len() {
        let mut flop = network.flops[at].clone();
        let aig = &mut network.aig;
        reset_in_logic(aig, &mut flop);
        if let Some(enable) = flop.enable
            && choose_flop(library, &flop, 0.0).is_none()
        {
            flop.data = aig.mux(enable, flop.data, flop.output);
            flop.enable = None;
        }
        network.flops[at] = flop;
    }
}

/// Moves the synchronous reset of a flip-flop, if it has one, into the logic before it.
pub(crate) fn reset_in_logic(aig: &mut Aig, flop: &mut Flop) {
    if let Some((active, value)) = flop.sync_reset.take() {
        flop.data = if value { aig.or(active, flop.data) } else { aig.and(!active, flop.data) };
        flop.enable = flop.enable.map(|enable| aig.or(enable, active));
    }
}

/// Finds the cheapest way to build a flip-flop, where each inverter costs `inverter`.
pub(crate) fn choose_flop(library: &Library, flop: &Flop, inverter: f64) -> Option<ChosenFlop> {
    let mut best: Option<(f64, ChosenFlop)> = None;
    for (number, cell) in library.flip_flops.iter().enumerate() {
        for store_inverse in [false, true] {
            let Some((cost, chosen)) = fit(number, cell, flop, store_inverse, inverter) else {
                continue;
            };
            if best.as_ref().is_none_or(|(before, _)| cost < *before) {
                best = Some((cost, chosen));
            }
        }
    }
    best.map(|(_, chosen)| chosen)
}

fn fit(
    number: usize,
    cell: &FlipFlop,
    flop: &Flop,
    store_inverse: bool,
    inverter: f64,
) -> Option<(f64, ChosenFlop)> {
    // The literal that makes a control act, which is never for one that is not needed.
    let active = flop.async_reset.map(|(lit, value)| (lit, value != store_inverse));
    let drive = |pin: &Option<(String, bool)>, value: bool| {
        let wanted = active.filter(|(_, stored)| *stored == value).map(|(lit, _)| lit);
        match (pin, wanted) {
            (Some((_, low)), wanted) => Some(Some(wanted.unwrap_or(Lit::FALSE).flip(*low))),
            (None, None) => Some(None),
            (None, Some(_)) => None,
        }
    };
    let (clear, preset) = (drive(&cell.clear, false)?, drive(&cell.preset, true)?);
    let enable = match (&cell.enable, flop.enable) {
        (Some((_, low)), Some(enable)) => Some(enable.flip(*low)),
        (None, None) => None,
        _ => return None,
    };
    let (output, inverted) = cell
        .outputs
        .iter()
        .enumerate()
        .map(|(at, (_, inverse))| (at, *inverse != store_inverse))
        .min_by_key(|(_, inverted)| *inverted)?;
    let clock = flop.clock.flip(cell.falling != flop.falling);
    let chosen = ChosenFlop {
        cell: number,
        output,
        inverted,
        data: flop.data.flip(store_inverse),
        clock,
        clear,
        preset,
        enable,
    };
    // Inverters for clock and reset are shared by many flip-flops, so they count little.
    let shared = [Some(clock), clear, preset, enable].into_iter().flatten();
    let shared = shared.filter(|lit| lit.inverted() && lit.node() != 0).count() as f64;
    let own = f64::from(u8::from(inverted)) + f64::from(u8::from(store_inverse)) * 0.5;
    Some((cell.area + inverter * (own + shared * 0.01), chosen))
}
