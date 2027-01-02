//! Simulation on a device.

use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroU64;
use std::ops::Range;

use ferrite_sim::{BATCH_WORDS, LevelGraph, MAX_BATCHES, Signature, Simulator};
use wgpu::{BufferBindingType, BufferUsages};

use crate::device::{Adapter, Device, adapters, door};

/// The most workgroups in one direction of a dispatch.
const ROW: u32 = 65535;
/// Batches that may wait for the device. With a bound, the time limit applies to progress and not to
/// all work, and little is left to do after an error.
const MAX_QUEUED: usize = 4;
/// Invocations in a workgroup.
const GROUP: u32 = 64;
/// Bytes for the values of one place.
const PLACE_BYTES: u64 = BATCH_WORDS as u64 * 4;

/// Simulates on a WebGPU device.
pub struct GpuSimulator {
    /// Empty after an error.
    session: Option<Session>,
    name: String,
    max_nodes: u64,
}

/// An open device with its programs.
struct Session {
    device: Device,
    layout: wgpu::BindGroupLayout,
    make_patterns: wgpu::ComputePipeline,
    compute_gates: wgpu::ComputePipeline,
    add_sums: wgpu::ComputePipeline,
}

impl Drop for GpuSimulator {
    fn drop(&mut self) {
        let _door = door();
        self.session = None;
    }
}

impl fmt::Debug for GpuSimulator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GpuSimulator").field("name", &self.name).finish_non_exhaustive()
    }
}

impl GpuSimulator {
    /// Opens the device that is probably fastest. One that only imitates a GPU is taken if
    /// `software` allows it and there is no other.
    ///
    /// # Errors
    ///
    /// When there is no device, or it cannot be opened.
    pub fn open(software: bool) -> Result<Self, String> {
        let first = adapters().into_iter().find(|adapter| software || !adapter.software);
        Self::with_adapter(&first.ok_or("there is no GPU that can be used")?)
    }

    /// Opens a certain device.
    ///
    /// # Errors
    ///
    /// When it cannot be opened.
    pub fn with_adapter(adapter: &Adapter) -> Result<Self, String> {
        let _door = door();
        let session = Session::open(adapter)?;
        let limits = &session.device.limits;
        let max_bytes = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let (name, max_nodes) = (adapter.name.clone(), max_bytes / PLACE_BYTES);
        Ok(Self { session: Some(session), name, max_nodes })
    }

    /// Name of the device.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The most nodes that fit into the memory that one shader can reach.
    #[must_use]
    pub fn max_nodes(&self) -> u64 {
        self.max_nodes
    }
}

impl Session {
    fn open(adapter: &Adapter) -> Result<Self, String> {
        let device = Device::open(adapter)?;
        let layout = bind_group_layout(&device.device);
        let pipeline_layout =
            device.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let module = device.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("simulate"),
            source: wgpu::ShaderSource::Wgsl(include_str!("simulate.wgsl").into()),
        });
        let pipeline = |entry| {
            device.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let (make_patterns, compute_gates, add_sums) =
            (pipeline("make_patterns"), pipeline("compute_gates"), pipeline("add_sums"));
        device.check()?;
        Ok(Self { device, layout, make_patterns, compute_gates, add_sums })
    }

    fn buffer(&self, bytes: u64, usage: BufferUsages) -> wgpu::Buffer {
        self.device.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes,
            usage,
            mapped_at_creation: false,
        })
    }

    fn encode_batch(
        &self,
        group: &wgpu::BindGroup,
        steps: &[Range<u32>],
        stride: u32,
    ) -> wgpu::CommandEncoder {
        let mut encoder = self.device.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_compute_pass(&Default::default());
        for (number, step) in steps.iter().enumerate().filter(|(_, step)| !step.is_empty()) {
            let count = step.len() as u32;
            let (pipeline, [x, y, z]) = if number + 1 == steps.len() {
                let groups = count.div_ceil(GROUP);
                (&self.add_sums, [groups.min(ROW), groups.div_ceil(ROW), 1])
            } else if number == 0 {
                (&self.make_patterns, [1, count.min(ROW), count.div_ceil(ROW)])
            } else {
                (&self.compute_gates, [1, count.min(ROW), count.div_ceil(ROW)])
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[number as u32 * stride]);
            pass.dispatch_workgroups(x, y, z);
        }
        drop(pass);
        encoder
    }

    /// The signature of each place.
    fn run(&self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String> {
        let nodes = graph.len() as u64;
        // The patterns, then each level, then the sums of all places.
        let patterns = std::iter::once(1..graph.inputs() + 1);
        let sums = std::iter::once(0..graph.len() as u32);
        let steps: Vec<_> = patterns.chain(graph.levels().iter().cloned()).chain(sums).collect();
        let stride = self.device.limits.min_uniform_buffer_offset_alignment.max(8);
        let mut ranges = vec![0u32; steps.len() * stride as usize / 4];
        for (range, step) in ranges.chunks_mut(stride as usize / 4).zip(&steps) {
            range[..2].copy_from_slice(&[step.start, step.len() as u32]);
        }
        let storage = BufferUsages::STORAGE;
        let fanins = self.buffer(nodes * 8, storage | BufferUsages::COPY_DST);
        let values = self.buffer(nodes * PLACE_BYTES, storage);
        let sums = self.buffer(nodes * 16, storage | BufferUsages::COPY_SRC);
        let uniform = BufferUsages::UNIFORM | BufferUsages::COPY_DST;
        let levels = self.buffer(ranges.len() as u64 * 4, uniform);
        let batch = self.buffer(16, uniform);
        let result = self.buffer(nodes * 16, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
        let queue = &self.device.queue;
        queue.write_buffer(&fanins, 0, bytemuck::cast_slice(graph.fanins()));
        queue.write_buffer(&levels, 0, bytemuck::cast_slice(&ranges));
        let level = wgpu::BufferBinding { buffer: &levels, offset: 0, size: NonZeroU64::new(8) };
        let resources = [
            fanins.as_entire_binding(),
            values.as_entire_binding(),
            sums.as_entire_binding(),
            wgpu::BindingResource::Buffer(level),
            batch.as_entire_binding(),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let group = self.device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &entries,
        });
        self.device.check()?;
        let batches = batches.clamp(1, MAX_BATCHES);
        let mut queued = VecDeque::new();
        for number in 0..batches {
            queue.write_buffer(&batch, 0, bytemuck::cast_slice(&[number * BATCH_WORDS, 0, 0, 0]));
            let mut encoder = self.encode_batch(&group, &steps, stride);
            if number + 1 == batches {
                encoder.copy_buffer_to_buffer(&sums, 0, &result, 0, nodes * 16);
            }
            queued.push_back(queue.submit([encoder.finish()]));
            if queued.len() > MAX_QUEUED
                && let Some(oldest) = queued.pop_front()
            {
                self.device.wait(oldest)?;
            }
        }
        let sums = self.device.read(&result)?;
        let signatures = sums.into_iter().map(|[low, high, mask, _]| Signature {
            sum: u64::from(high) << 32 | u64::from(low),
            inverted: mask != 0,
        });
        Ok(signatures.collect())
    }
}

impl Simulator for GpuSimulator {
    fn signatures(&mut self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String> {
        if graph.len() as u64 > self.max_nodes {
            return Err(format!("{} nodes are too many for {}", graph.len(), self.name));
        }
        let session = self.session.take().ok_or("the device failed before")?;
        match session.run(graph, batches) {
            Ok(signatures) => {
                self.session = Some(session);
                Ok(graph.in_node_order(&signatures))
            }
            Err(message) => {
                // Closing a device waits for its work without a limit, which may never end.
                std::mem::forget(session);
                Err(message)
            }
        }
    }
}

fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let kinds = [
        (BufferBindingType::Storage { read_only: true }, false),
        (BufferBindingType::Storage { read_only: false }, false),
        (BufferBindingType::Storage { read_only: false }, false),
        (BufferBindingType::Uniform, true),
        (BufferBindingType::Uniform, false),
    ];
    let entries: Vec<_> = (0..)
        .zip(kinds)
        .map(|(binding, (ty, has_dynamic_offset))| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset, min_binding_size: None },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use ferrite_aig::Aig;

    use super::*;

    /// A device that fails reports it, and is not used again.
    #[test]
    fn lost_devices_are_errors() {
        let mut aig = Aig::default();
        let (a, b) = (aig.add_input(), aig.add_input());
        aig.and(a, b);
        let graph = LevelGraph::new(&aig);
        for adapter in adapters() {
            let Ok(mut simulator) = GpuSimulator::with_adapter(&adapter) else { continue };
            assert!(simulator.signatures(&graph, 9).is_ok());
            if let Some(session) = &simulator.session {
                session.device.device.destroy();
            }
            assert!(simulator.signatures(&graph, 9).is_err(), "{}", adapter.name);
            assert!(simulator.signatures(&graph, 9).is_err(), "{}", adapter.name);
        }
    }
}
