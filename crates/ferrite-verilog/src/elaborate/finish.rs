//! Joins all drivers into the module and checks them.

use ferrite_ir::{Array, Direction, Driver, Port, Value, Wire, WireId, remove_clock_gates};

use super::types::Type;
use super::{Drive, Elaborator, Entity, ScopeId, Variable, VariableId};
use crate::syntax::tree::{ModuleTree, PortDirection};

impl Variable {
    /// The type of one element.
    fn element(&self) -> &Type {
        let mut element = &self.data_type;
        while let Some((_, _, inner)) = element.unpacked() {
            element = inner;
        }
        element
    }

    /// The name of a bit in the source, as `memory[3][7]`.
    pub(super) fn bit_name(&self, bit: u32) -> String {
        let mut name = self.name.clone();
        let mut element = i64::from(bit / self.width);
        let mut indices = Vec::new();
        for &(first, second) in self.dimensions.iter().rev() {
            let count = first.abs_diff(second) as i64 + 1;
            indices.push(first.min(second) + element % count);
            element /= count;
        }
        for index in indices.iter().rev() {
            name.push_str(&format!("[{index}]"));
        }
        if self.width > 1 {
            let at = i64::from(bit % self.width);
            let (left, right) = self.element().bit_range();
            let index = if left >= right { right + at } else { right - at };
            name.push_str(&format!("[{index}]"));
        }
        name
    }
}

impl Elaborator<'_> {
    pub(super) fn finish(&mut self, top: &ModuleTree, scope: ScopeId) {
        self.add_ports(top, scope);
        for (register, &(variable, lo)) in self.out.registers.iter_mut().zip(&self.register_places)
        {
            let initial = self.variables[variable].initial.as_ref();
            register.initial = initial.map(|bits| bits.slice(lo, register.width()));
        }
        for array in &mut self.out.arrays {
            array.initial = self.variables[array.wire.0 as usize].initial.clone();
        }
        for id in 0..self.variables.len() {
            let drives = self.checked_drives(id);
            let variable = &self.variables[id];
            self.out.wires.push(Wire {
                name: variable.name.clone(),
                width: variable.total,
                drivers: drives.iter().map(|d| Driver { lo: d.lo, value: d.value }).collect(),
            });
        }
        let parts = std::mem::take(&mut self.parts);
        self.out.join(&parts);
        self.check_latches();
        self.check_starts();
    }

    /// Reports initial values that are not constant, except for variables that nothing reads.
    fn check_starts(&mut self) {
        for variable in self.variables.iter().filter(|variable| variable.read) {
            if let Some(span) = variable.unknown_start {
                let message = format!("the initial value of `{}` is not constant", variable.name);
                self.problems.error(span, message);
            }
        }
    }

    fn add_ports(&mut self, top: &ModuleTree, scope: ScopeId) {
        for (number, (name, span)) in top.ports.iter().enumerate() {
            let Some(&Entity::Variable(id)) = self.scopes[scope].names.get(name) else { continue };
            let width = self.variables[id].total;
            let input = self.variables[id].direction == Some(PortDirection::Input);
            let value = if input {
                let value = self.out.graph.input(number as u32, width);
                let value = self.reorder(value, &self.variables[id].data_type.clone());
                self.drive_all(id, value, *span);
                None
            } else {
                self.variables[id].read = true;
                let value = self.wire(id);
                Some(self.reorder(value, &self.variables[id].data_type.clone()))
            };
            let (left, right) = self.variables[id].data_type.bit_range();
            self.out.ports.push(Port {
                name: self.names.name(*name).to_owned(),
                direction: if input { Direction::Input } else { Direction::Output },
                width,
                offset: left.min(right),
                ascending: left < right,
                value,
            });
        }
    }

    /// Turns the elements of an array at a port around, whose first one is the highest part of the
    /// port, as in a bit-stream. Inside, the one with the lowest index has the lowest bits.
    fn reorder(&mut self, value: Value, data_type: &Type) -> Value {
        let Some((left, right, element)) = data_type.unpacked() else { return value };
        let mut parts = Vec::new();
        for at in 0..=left.abs_diff(right) as u32 {
            let part = self.out.graph.slice(value, at * element.width, element.width);
            parts.push(self.reorder(part, element));
        }
        if left < right {
            parts.reverse();
        }
        self.out.graph.concat(&parts)
    }

    /// Reports bits that a combinational procedure would have to remember, except in clock gates.
    fn check_latches(&mut self) {
        let latches = self.variables.iter().enumerate();
        let latches: Vec<WireId> = latches
            .filter(|(_, variable)| variable.read && !variable.latches.is_empty())
            .map(|(id, _)| WireId(id as u32))
            .collect();
        let gates = remove_clock_gates(&mut self.out, &latches);
        for latch in latches.iter().filter(|latch| !gates.contains(latch)) {
            let variable = &self.variables[latch.0 as usize];
            for (_, span) in &variable.latches {
                let message = format!(
                    "`{}` is not assigned on every path, which would need a latch",
                    variable.name
                );
                self.problems.error(*span, message);
            }
        }
    }

    /// The drivers of a variable, if no two of them drive one bit.
    fn checked_drives(&mut self, id: VariableId) -> Vec<Drive> {
        let mut drives = std::mem::take(&mut self.variables[id].drives);
        drives.sort_by_key(|drive| drive.lo);
        let variable = &self.variables[id];
        if let Some(pair) = drives.windows(2).find(|pair| pair[0].lo + pair[0].width > pair[1].lo) {
            // Loop counters are often shared by procedures, and nothing reads them afterwards.
            if !variable.read {
                return Vec::new();
            }
            let name = variable.bit_name(pair[1].lo);
            let span = if pair[0].span.lo > pair[1].span.lo { pair[0].span } else { pair[1].span };
            self.problems.error(span, format!("`{name}` has more than one driver"));
            return Vec::new();
        }
        let mut gaps = Vec::new();
        let mut end = 0;
        for drive in &drives {
            if drive.lo > end {
                gaps.push((end, drive.lo - end));
            }
            end = drive.lo + drive.width;
        }
        if end < variable.total {
            gaps.push((end, variable.total - end));
        }
        self.fill_gaps(id, &gaps, &mut drives);
        drives
    }

    /// Bits that nothing drives keep their initial value, if they have one.
    fn fill_gaps(&mut self, id: VariableId, gaps: &[(u32, u32)], drives: &mut Vec<Drive>) {
        let variable = &self.variables[id];
        let Some(&(first, _)) = gaps.first() else { return };
        if let Some(initial) = &variable.initial {
            if drives.is_empty() && !variable.dimensions.is_empty() {
                self.out.arrays.push(Array {
                    wire: WireId(id as u32),
                    width: variable.width,
                    write: None,
                    initial: Some(initial.clone()),
                    any_on_collision: false,
                });
            }
            for &(lo, width) in gaps {
                let value = self.out.graph.constant(initial.slice(lo, width));
                drives.push(Drive { lo, width, value, span: variable.span });
            }
        } else if variable.read && !variable.temporary {
            let what =
                if drives.is_empty() { variable.name.clone() } else { variable.bit_name(first) };
            let message = format!("`{what}` is used but nothing drives it");
            self.problems.warn(variable.span, message);
        }
    }
}
