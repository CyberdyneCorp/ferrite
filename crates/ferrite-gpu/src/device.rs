//! Finding and opening devices.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// Longest time to wait for one batch. Drivers end work that hangs much earlier.
const MAX_WAIT: Duration = Duration::from_secs(20);

/// The backends that pass their tests. OpenGL is not one of them.
const BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY;

/// Lets one thread at a time find, open or close devices.
///
/// The Vulkan loader reads its lists of instances and devices without a lock in some calls, and
/// crashed when another thread closed one meanwhile.
pub(crate) fn door() -> MutexGuard<'static, ()> {
    static DOOR: Mutex<()> = Mutex::new(());
    DOOR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The connection to the drivers. It never closes, and gives no names to objects, as naming is one of
/// the calls that need the [`door`].
fn instance() -> &'static wgpu::Instance {
    static INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: BACKENDS,
            flags: wgpu::InstanceFlags::default() | wgpu::InstanceFlags::DISCARD_HAL_LABELS,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
    })
}

/// A device that could be opened.
#[derive(Debug)]
pub struct Adapter {
    adapter: wgpu::Adapter,
    /// Name, as the driver tells it.
    pub name: String,
    /// Whether it only imitates a GPU on the processor.
    pub software: bool,
    rank: u8,
}

/// All devices, the one that is probably fastest first.
#[must_use]
pub fn adapters() -> Vec<Adapter> {
    let _door = door();
    let found = pollster::block_on(instance().enumerate_adapters(BACKENDS));
    let mut list: Vec<Adapter> = found
        .into_iter()
        .map(|adapter| {
            let info = adapter.get_info();
            let rank = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 0,
                wgpu::DeviceType::IntegratedGpu => 1,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Other => 3,
                wgpu::DeviceType::Cpu => 4,
            };
            Adapter { adapter, name: info.name, software: rank == 4, rank }
        })
        .collect();
    list.sort_by_key(|adapter| adapter.rank);
    list
}

/// An open device, which keeps its first error.
pub(crate) struct Device {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) limits: wgpu::Limits,
    fault: Arc<Mutex<Option<String>>>,
}

impl Device {
    /// Opens a device. The caller holds the [`door`].
    pub(crate) fn open(adapter: &Adapter) -> Result<Self, String> {
        // The defaults allow much smaller buffers than most hardware.
        let limits = adapter.adapter.limits();
        let descriptor = wgpu::DeviceDescriptor {
            label: Some("ferrite"),
            required_limits: limits.clone(),
            ..Default::default()
        };
        let opened = pollster::block_on(adapter.adapter.request_device(&descriptor));
        let (device, queue) = opened.map_err(|error| format!("{}: {error}", adapter.name))?;
        let fault = Arc::new(Mutex::new(None));
        // Without these, wgpu ends the process on any error.
        let slot = Arc::clone(&fault);
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            keep_first(&slot, error.to_string());
        }));
        let slot = Arc::clone(&fault);
        device.set_device_lost_callback(move |_, message| {
            keep_first(&slot, format!("the device was lost: {message}"));
        });
        Ok(Self { device, queue, limits, fault })
    }

    /// Reports the first error since the last check.
    pub(crate) fn check(&self) -> Result<(), String> {
        let fault = self.fault.lock().unwrap_or_else(PoisonError::into_inner).take();
        fault.map_or(Ok(()), Err)
    }

    /// Waits for some work, or for all of it.
    pub(crate) fn wait(&self, work: Option<wgpu::SubmissionIndex>) -> Result<(), String> {
        let wait = wgpu::PollType::Wait { submission_index: work, timeout: Some(MAX_WAIT) };
        let outcome = without_panic(|| self.device.poll(wait));
        // The first error tells more than what follows from it.
        self.check()?;
        outcome
    }

    /// Reads a buffer that the work submitted last fills.
    pub(crate) fn read(&self, buffer: &wgpu::Buffer) -> Result<Vec<[u32; 4]>, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |outcome| {
            // If nobody waits any more, nobody misses the answer.
            drop(sender.send(outcome));
        });
        self.wait(None)?;
        match receiver.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(error.to_string()),
            Err(_) => return Err("the results never arrived".to_owned()),
        }
        let view = buffer.get_mapped_range(..).map_err(|error| error.to_string())?;
        Ok(bytemuck::cast_slice(&view).to_vec())
    }
}

/// Turns all ways to fail into errors. If the device is lost during a wait, wgpu panics.
fn without_panic<T, E: ToString>(wait: impl FnOnce() -> Result<T, E>) -> Result<(), String> {
    match catch_unwind(AssertUnwindSafe(wait)) {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("the device was lost".to_owned()),
    }
}

fn keep_first(fault: &Mutex<Option<String>>, message: String) {
    fault.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: the panic of wgpu ended the program, although the processor could have continued.
    #[test]
    #[allow(clippy::panic, reason = "the test imitates wgpu")]
    fn panics_while_waiting_are_errors() {
        let lost =
            || -> Result<(), String> { panic!("Error in Device::poll: Parent device is lost") };
        assert!(without_panic(lost).is_err());
        assert!(without_panic(|| Err::<(), _>("timeout")).is_err());
        assert!(without_panic(|| Ok::<_, String>(1)).is_ok());
    }
}
