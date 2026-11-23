use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use cairn_rust::{
    RunResult,
    codec::{HEADER_BYTES, Header, MAX_BLOCK},
    consensus::{MAX_HASHES, Network, block_id, scan},
    now,
    rpc::Endpoint,
    wire,
};
use serde_json::json;

const BATCH: u32 = 16_384;
const GROUP: u32 = 64;
const DOMAIN: &[u8; 14] = b"CAIRN/1/block\0";
const WORK_WORDS: usize = 43;
pub(super) const MAX_BLOCKS: u32 = 100;
const _: () = assert!(DOMAIN.len() + HEADER_BYTES == 136);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Engine {
    #[default]
    Cpu,
    Gpu,
}

impl Engine {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
        }
    }
}

#[derive(Default)]
pub(super) struct Job {
    stopped: AtomicBool,
    completed: AtomicU32,
    attempts: AtomicU64,
}

impl Job {
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub(super) fn stopping(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    pub(super) fn completed(&self) -> u32 {
        self.completed.load(Ordering::Relaxed)
    }

    pub(super) fn attempts(&self) -> u64 {
        self.attempts.load(Ordering::Relaxed)
    }

    pub(super) fn run(
        &self,
        endpoint: &Endpoint,
        net: Network,
        address: &str,
        count: u32,
        engine: Engine,
    ) -> RunResult<()> {
        if !(1..=MAX_BLOCKS).contains(&count) {
            return Err("Mining accepts between 1 and 100 blocks per job.".into());
        }
        if self.stopping() {
            return Ok(());
        }
        let gpu = match engine {
            Engine::Cpu => None,
            Engine::Gpu => Some(GpuScanner::new()?),
        };
        while self.completed() < count && !self.stopping() {
            let template = endpoint.call("template", json!({"address":address}))?;
            let mut raw = wire::from_hex(&template, "raw", MAX_BLOCK)?;
            let mut header = Header::decode(raw.get(..HEADER_BYTES).ok_or("template-header")?)?;
            if header.network != net.id || header.time > now().saturating_add(120) {
                return Err("The node returned a template for a different network or time.".into());
            }
            if !self.solve(&mut header, gpu.as_ref())? || self.stopping() {
                continue;
            }
            raw[..HEADER_BYTES].copy_from_slice(&header.encode());
            let reply = endpoint.call("submit-block", json!({"raw":hex::encode(raw)}))?;
            if reply["selected"] != true {
                // A peer can advance the tip while this job hashes a candidate.
                continue;
            }
            debug_assert!(self.attempts() > 0);
            self.completed.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    fn solve(&self, header: &mut Header, gpu: Option<&GpuScanner>) -> RunResult<bool> {
        let mut remaining = MAX_HASHES;
        while remaining > 0 {
            if self.stopping() {
                return Ok(false);
            }
            let count = batch_size(header.nonce, remaining);
            let nonce = match gpu {
                Some(gpu) => {
                    let nonce = gpu.find(header, count)?;
                    self.attempts.fetch_add(u64::from(count), Ordering::Relaxed);
                    nonce
                }
                None => {
                    let result = scan(header, count)?;
                    self.attempts
                        .fetch_add(u64::from(result.attempts), Ordering::Relaxed);
                    result.solution.map(|(nonce, _)| nonce)
                }
            };
            if let Some(nonce) = nonce {
                header.nonce = nonce;
                return Ok(true);
            }
            remaining -= count;
            let Some(next) = header.nonce.checked_add(u64::from(count)) else {
                break;
            };
            header.nonce = next;
        }
        // Request a fresh template with a fresh coinbase commitment.
        Ok(false)
    }
}

fn batch_size(nonce: u64, remaining: u32) -> u32 {
    (u64::MAX - nonce)
        .saturating_add(1)
        .min(u64::from(BATCH.min(remaining))) as u32
}

struct GpuScanner {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    binding: wgpu::BindGroup,
    input: wgpu::Buffer,
    output: wgpu::Buffer,
    readback: wgpu::Buffer,
    failed: Arc<AtomicBool>,
    #[cfg(test)]
    name: String,
}

impl GpuScanner {
    fn new() -> RunResult<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
        adapters.sort_by_key(|adapter| match adapter.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            _ => 3,
        });
        for adapter in adapters {
            if matches!(
                adapter.get_info().device_type,
                wgpu::DeviceType::DiscreteGpu
                    | wgpu::DeviceType::IntegratedGpu
                    | wgpu::DeviceType::VirtualGpu
            ) && adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
                && let Ok(scanner) = Self::open(&adapter)
            {
                let vector = Network::named("mainnet")?.genesis();
                if scanner
                    .find(&vector, 1)
                    .is_ok_and(|nonce| nonce == Some(vector.nonce))
                {
                    return Ok(scanner);
                }
            }
        }
        Err("No GPU passed Cairn’s compute check. Select CPU or install a compatible graphics driver.".into())
    }

    fn open(adapter: &wgpu::Adapter) -> RunResult<Self> {
        use wgpu::BufferUsages as Usage;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_defaults(),
                ..Default::default()
            }))?;
        let failed = Arc::new(AtomicBool::new(false));
        let driver_error = failed.clone();
        device.on_uncaptured_error(Arc::new(move |_| {
            driver_error.store(true, Ordering::Relaxed);
        }));
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Cairn SHA-256"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sha256.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Cairn nonce search"),
            layout: None,
            module: &module,
            entry_point: Some("mine"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(validation.pop()) {
            return Err(error.into());
        }
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer(
            "Header prefix",
            (WORK_WORDS * 4) as u64,
            Usage::STORAGE | Usage::COPY_DST,
        );
        let output = buffer(
            "Winning offset",
            4,
            Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC,
        );
        let readback = buffer("Offset readback", 4, Usage::MAP_READ | Usage::COPY_DST);
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        Ok(Self {
            device,
            queue,
            pipeline,
            binding,
            input,
            output,
            readback,
            failed,
            #[cfg(test)]
            name: adapter.get_info().name,
        })
    }

    fn find(&self, header: &Header, count: u32) -> RunResult<Option<u64>> {
        if count == 0
            || count != batch_size(header.nonce, count)
            || self.failed.load(Ordering::Relaxed)
        {
            return Err("GPU mining is unavailable for this batch.".into());
        }
        let input = work_bytes(header, count);
        self.queue.write_buffer(&self.input, 0, &input);
        self.queue
            .write_buffer(&self.output, 0, &u32::MAX.to_le_bytes());
        let mut cmd = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = cmd.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binding, &[]);
            pass.dispatch_workgroups(count.div_ceil(GROUP), 1, 1);
        }
        cmd.copy_buffer_to_buffer(&self.output, 0, &self.readback, 0, 4);
        let queued = self.queue.submit([cmd.finish()]);
        let bytes = self.readback.slice(..);
        let (sender, receiver) = mpsc::sync_channel(1);
        bytes.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(queued),
            timeout: Some(Duration::from_secs(8)),
        })?;
        receiver.try_recv()??;
        let offset = {
            let result = bytes.get_mapped_range()?;
            u32::from_le_bytes(result[..].try_into()?)
        };
        self.readback.unmap();
        checked_nonce(header, count, offset)
    }
}

fn work_bytes(header: &Header, count: u32) -> [u8; WORK_WORDS * 4] {
    let mut bytes = [0; WORK_WORDS * 4];
    let raw = header.encode();
    bytes[..DOMAIN.len()].copy_from_slice(DOMAIN);
    bytes[DOMAIN.len()..128].copy_from_slice(&raw[..HEADER_BYTES - 8]);
    bytes[128..160].copy_from_slice(&header.target);
    bytes[160..168].copy_from_slice(&header.nonce.to_be_bytes());
    bytes[168..].copy_from_slice(&count.to_be_bytes());
    // GPU buffers hold little-endian u32 values. SHA-256 interprets each
    // four-byte word of the network encoding as a big-endian integer.
    for word in bytes.as_chunks_mut::<4>().0 {
        word.reverse();
    }
    bytes
}

fn checked_nonce(header: &Header, count: u32, offset: u32) -> RunResult<Option<u64>> {
    if offset == u32::MAX {
        return Ok(None);
    }
    let nonce = header
        .nonce
        .checked_add(u64::from(offset))
        .filter(|_| offset < count);
    if let Some(nonce) = nonce {
        let mut proposed = header.clone();
        proposed.nonce = nonce;
        if block_id(&proposed) <= header.target {
            return Ok(Some(nonce));
        }
    }
    Err("The graphics device returned an invalid mining result.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn gpu_shader_passes_static_validation() {
        let shader = wgpu::naga::front::wgsl::parse_str(include_str!("sha256.wgsl")).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::default(),
        )
        .validate(&shader)
        .unwrap();
    }

    #[test]
    fn bounded_batches_serialize_nonce_and_target_without_wrapping() -> RunResult<()> {
        let mut header = Network::named("mainnet")?.genesis();
        assert_eq!(checked_nonce(&header, 1, 0)?, Some(header.nonce));
        assert!(checked_nonce(&header, 1, 1).is_err());
        assert_eq!(checked_nonce(&header, 1, u32::MAX)?, None);
        header.nonce = u64::MAX - 1;
        assert_eq!(batch_size(header.nonce, BATCH), 2);
        assert!(checked_nonce(&header, 3, 2).is_err());
        let input = work_bytes(&header, 2);
        assert_eq!(&input[160..168], &[255, 255, 255, 255, 254, 255, 255, 255]);
        assert_eq!(&input[168..], &2u32.to_le_bytes());
        let job = Job::default();
        job.stop();
        assert!(!job.solve(&mut header, None)?);
        Ok(())
    }

    #[test]
    #[ignore = "requires a physical graphics device with compute support"]
    fn gpu_matches_cpu_across_networks_and_nonce_boundaries() -> RunResult<()> {
        let gpu = GpuScanner::new()?;
        for name in ["mainnet", "testnet", "regtest"] {
            let mut header = Network::named(name)?.genesis();
            for start in [
                0,
                header.nonce.saturating_sub(50),
                u64::from(u32::MAX) - 1,
                u64::MAX - 4,
            ] {
                header.nonce = start;
                let count = batch_size(start, 129);
                assert_eq!(
                    gpu.find(&header, count)?,
                    scan(&header, count)?.solution.map(|(nonce, _)| nonce)
                );
            }
        }
        let mut header = Network::named("mainnet")?.genesis();
        header.target = [0; 32];
        header.target[31] = 1;
        let samples = 32;
        let measurement =
            |scan_batch: &dyn Fn(&Header) -> RunResult<Option<u64>>| -> RunResult<u128> {
                let start = Instant::now();
                for index in 0..samples {
                    let mut next = header.clone();
                    next.nonce = u64::from(index * BATCH);
                    assert_eq!(scan_batch(&next)?, None);
                }
                Ok(start.elapsed().as_micros())
            };
        let cpu = measurement(&|header| Ok(scan(header, BATCH)?.solution.map(|(nonce, _)| nonce)))?;
        let accelerated = measurement(&|header| gpu.find(header, BATCH))?;
        println!(
            "adapter={} hashes={} cpu_us={cpu} gpu_us={accelerated}",
            gpu.name,
            samples * BATCH
        );
        Ok(())
    }
}
