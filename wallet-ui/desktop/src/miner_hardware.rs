//! Read-only process and hardware telemetry. Never substitute a configured
//! workload, a nominal clock or a motherboard sensor for a measured value.
use std::time::Instant;

#[derive(Clone, Copy, Default)]
pub(super) struct Reading {
    pub cpu_percent: Option<f64>,
    pub resident: Option<u64>,
    pub clock_mhz: Option<u32>,
    pub temperature: Option<f64>,
    pub ac: Option<bool>,
    pub battery: Option<u8>,
}

#[derive(Default)]
pub(super) struct Monitor {
    previous: Option<(Instant, u64)>,
}

impl Monitor {
    pub fn sample(&mut self) -> Reading {
        let mut reading = Reading::default();
        let ticks = platform::read(&mut reading);
        let now = Instant::now();
        if let (Some((then, old)), Some(current)) = (self.previous, ticks)
            && let Some(delta) = current.checked_sub(old)
            && let Some(cores) = std::thread::available_parallelism().ok()
        {
            let seconds = now.duration_since(then).as_secs_f64();
            if seconds > 0. {
                reading.cpu_percent =
                    Some((delta as f64 / 1e7 / seconds / cores.get() as f64 * 100.).min(100.));
            }
        }
        self.previous = ticks.map(|ticks| (now, ticks));
        reading
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {
    use super::Reading;
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            Power::{
                CallNtPowerInformation, GetSystemPowerStatus, PROCESSOR_POWER_INFORMATION,
                ProcessorInformation, SYSTEM_POWER_STATUS,
            },
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{
                ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetCurrentProcess, GetProcessTimes,
            },
        },
    };

    fn ticks(time: FILETIME) -> u64 {
        u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
    }

    pub(super) fn read(out: &mut Reading) -> Option<u64> {
        let mut power = SYSTEM_POWER_STATUS::default();
        let mut memory = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: these synchronous calls only write to separate initialized,
        // exclusively borrowed structs of the documented size. The current
        // process pseudo-handle is borrowed and must not be closed.
        unsafe {
            if GetSystemPowerStatus(&mut power) != 0 {
                out.ac = match power.ACLineStatus {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                };
                out.battery = (power.BatteryLifePercent <= 100).then_some(power.BatteryLifePercent);
            }
            let process = GetCurrentProcess();
            if K32GetProcessMemoryInfo(process, &mut memory, memory.cb) != 0 {
                out.resident = Some(memory.WorkingSetSize as u64);
            }
            let count = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) as usize;
            if (1..=4096).contains(&count) {
                let mut clocks = vec![PROCESSOR_POWER_INFORMATION::default(); count];
                // The allocation is bounded above and its byte count fits a DWORD.
                let bytes = std::mem::size_of_val(clocks.as_slice()) as u32;
                if CallNtPowerInformation(
                    ProcessorInformation,
                    std::ptr::null(),
                    0,
                    clocks.as_mut_ptr().cast(),
                    bytes,
                ) == 0
                {
                    out.clock_mhz = clocks
                        .iter()
                        .map(|p| p.CurrentMhz)
                        .filter(|hz| (1..=20_000).contains(hz))
                        .max();
                }
            }
            if GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
                return ticks(kernel).checked_add(ticks(user));
            }
        }
        None
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Reading;
    use std::{fs, path::Path};

    fn value(path: impl AsRef<Path>) -> Option<u64> {
        fs::read_to_string(path).ok()?.trim().parse().ok()
    }

    pub(super) fn read(out: &mut Reading) -> Option<u64> {
        out.resident = fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("VmRSS:"))?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()?
                    .checked_mul(1024)
            });
        out.clock_mhz = value("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
            .and_then(|v| u32::try_from(v / 1000).ok())
            .filter(|v| (1..=20_000).contains(v));
        if let Ok(devices) = fs::read_dir("/sys/class/hwmon") {
            for device in devices.flatten().take(64) {
                let path = device.path();
                let name = fs::read_to_string(path.join("name")).unwrap_or_default();
                if !matches!(name.trim(), "coretemp" | "k10temp" | "zenpower") {
                    continue;
                }
                for i in 1..=16 {
                    let label =
                        fs::read_to_string(path.join(format!("temp{i}_label"))).unwrap_or_default();
                    if !matches!(label.trim(), "Tdie" | "Tctl") && !label.starts_with("Package id ")
                    {
                        continue;
                    }
                    if let Some(value) = value(path.join(format!("temp{i}_input")))
                        .filter(|x| (1..=150_000).contains(x))
                    {
                        let celsius = value as f64 / 1000.;
                        out.temperature = Some(out.temperature.unwrap_or(0.).max(celsius));
                    }
                }
            }
        }
        if let Ok(devices) = fs::read_dir("/sys/class/power_supply") {
            for device in devices.flatten().take(32) {
                let path = device.path();
                let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
                if kind.trim() == "Mains"
                    && let Some(v) = value(path.join("online")).filter(|v| *v <= 1)
                {
                    out.ac = Some(out.ac.unwrap_or(false) || v == 1);
                }
                if kind.trim() == "Battery" {
                    out.battery = value(path.join("capacity"))
                        .filter(|v| *v <= 100)
                        .map(|v| v as u8);
                }
            }
        }
        // Sum CPU runtime across the miner's threads using the process-wide
        // user and kernel counters, in Linux USER_HZ units.
        let stat = fs::read_to_string("/proc/self/stat").ok()?;
        let fields: Vec<_> = stat.rsplit_once(") ")?.1.split_whitespace().collect();
        let user = fields.get(11)?.parse::<u64>().ok()?;
        let kernel = fields.get(12)?.parse::<u64>().ok()?;
        user.checked_add(kernel)?.checked_mul(100_000)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub(super) fn read(_: &mut super::Reading) -> Option<u64> {
        None
    }
}
