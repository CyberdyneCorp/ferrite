//! Cells that can replace each other, and the best way to drive a large load.

use ferrite_liberty::{CellTiming, Library};
use rustc_hash::FxHashMap;

/// A cell of a family, whose members differ only in strength.
#[derive(Clone, Copy)]
pub(crate) struct Member<'a> {
    pub(crate) name: &'a str,
    pub(crate) timing: &'a CellTiming,
    pub(crate) area: f64,
}

/// A buffer with the load that suits it.
#[derive(Clone, Copy)]
pub(crate) struct Stage<'a> {
    pub(crate) buffer: Member<'a>,
    /// Name of the input and the output.
    pub(crate) pins: (&'a str, &'a str),
    pub(crate) load: f32,
    /// Delay with this load.
    pub(crate) delay: f32,
}

pub(crate) struct Families<'a> {
    /// Members by area.
    lists: Vec<Vec<Member<'a>>>,
    of_cell: FxHashMap<&'a str, usize>,
    pub(crate) stage: Option<Stage<'a>>,
}

impl<'a> Families<'a> {
    pub(crate) fn new(library: &'a Library) -> Self {
        let mut families = Self { lists: Vec::new(), of_cell: FxHashMap::default(), stage: None };
        let mut gates = FxHashMap::default();
        for gate in &library.gates {
            let Some((name, timing)) = library.timing.get_key_value(&gate.name) else { continue };
            let member = Member { name, timing, area: gate.area };
            families.add(&mut gates, (&gate.inputs, &gate.output, gate.table), member);
            if gate.inputs.len() == 1 && gate.table & 0b11 == 0b10 {
                let pins = (gate.inputs[0].as_str(), gate.output.as_str());
                let better = |stage: &Stage<'_>| stage.rate() > families.rate();
                families.stage = Stage::new(member, pins).filter(better).or(families.stage);
            }
        }
        let mut flops = FxHashMap::default();
        for flop in &library.flip_flops {
            let Some((name, timing)) = library.timing.get_key_value(&flop.name) else { continue };
            let member = Member { name, timing, area: flop.area };
            let controls = (&flop.clear, &flop.preset, &flop.enable);
            let key = ((&flop.clock, flop.falling, &flop.data), &flop.outputs, controls);
            families.add(&mut flops, key, member);
        }
        let mut clock_gates = FxHashMap::default();
        for gate in &library.clock_gates {
            let Some((name, timing)) = library.timing.get_key_value(&gate.name) else { continue };
            let member = Member { name, timing, area: gate.area };
            families.add(&mut clock_gates, (&gate.clock, &gate.enable, &gate.output), member);
        }
        for list in &mut families.lists {
            list.sort_by(|a, b| a.area.total_cmp(&b.area).then(a.name.cmp(b.name)));
        }
        families
    }

    fn add<K: std::hash::Hash + Eq>(
        &mut self,
        known: &mut FxHashMap<K, usize>,
        key: K,
        member: Member<'a>,
    ) {
        let family = *known.entry(key).or_insert(self.lists.len());
        if family == self.lists.len() {
            self.lists.push(Vec::new());
        }
        let same_inputs = self.lists[family].first().is_none_or(|first| {
            let names = |timing: &'a CellTiming| timing.inputs.iter().map(|input| &input.name);
            names(first.timing).eq(names(member.timing))
        });
        if same_inputs {
            self.lists[family].push(member);
            self.of_cell.insert(member.name, family);
        }
    }

    fn rate(&self) -> f32 {
        self.stage.map_or(0.0, |stage| stage.rate())
    }

    pub(crate) fn member(&self, cell: &str) -> Option<Member<'a>> {
        self.of(cell).iter().find(|member| member.name == cell).copied()
    }

    /// The cells that can replace a cell, with itself, the smallest first.
    pub(crate) fn of(&self, cell: &str) -> &[Member<'a>] {
        self.of_cell.get(cell).map_or(&[], |&family| &self.lists[family])
    }
}

impl<'a> Stage<'a> {
    /// The load with which a chain of these buffers drives the most in the least time.
    fn new(buffer: Member<'a>, pins: (&'a str, &'a str)) -> Option<Self> {
        let limit = buffer.timing.limits.first().map_or(f32::INFINITY, |limit| limit.1);
        let input = buffer.timing.inputs.first()?.load;
        let loads = (2..=40).map(|factor| input[0].max(input[1]) * factor as f32);
        let stages = loads.take_while(|load| *load < limit).map(|load| {
            let mut slope = 0.0;
            let mut delay = 0.0;
            // The slope of a long chain of equal stages.
            for _ in 0..4 {
                let worst = |table: fn(&ferrite_liberty::Arc) -> &[ferrite_liberty::Table; 2]| {
                    let tables = buffer.timing.arcs.iter().flat_map(table);
                    tables.map(|table| table.at(slope, load)).fold(0.0, f32::max)
                };
                (delay, slope) = (worst(|arc| &arc.delay), worst(|arc| &arc.slope));
            }
            Stage { buffer, pins, load, delay }
        });
        stages.max_by(|a, b| a.rate().total_cmp(&b.rate()))
    }

    /// How much the load grows in a given time, as a logarithm.
    fn rate(&self) -> f32 {
        let input = self.buffer.timing.inputs[0].load;
        (self.load / input[0].max(input[1])).ln() / self.delay
    }
}
