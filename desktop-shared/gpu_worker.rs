use std::{
    io::{self, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use cairn_rust::{RunResult, codec::Header, consensus::Network};
use serde_json::{Value, json};

use super::{GpuScanner, Job, batch_size, checked_nonce, local_adapters};

const FRAME_LIMIT: usize = 64 * 1024;
const START_LIMIT: Duration = Duration::from_secs(25);
const SCAN_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, PartialEq, Eq)]
pub(in super::super) struct Adapter {
    pub name: String,
    pub backend: String,
    index: u32,
    vendor: u32,
    device: u32,
}

impl Adapter {
    fn identify(index: usize, adapter: &wgpu::Adapter) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            backend: format!("{:?}", info.backend),
            index: index as u32,
            vendor: info.vendor,
            device: info.device,
        }
    }

    fn encode(&self) -> Value {
        json!([
            self.index,
            self.vendor,
            self.device,
            self.name,
            self.backend
        ])
    }

    fn decode(value: &Value) -> Option<Self> {
        let id = value.as_array().filter(|parts| parts.len() == 5)?;
        Some(Self {
            index: id[0].as_u64()?.try_into().ok()?,
            vendor: id[1].as_u64()?.try_into().ok()?,
            device: id[2].as_u64()?.try_into().ok()?,
            name: id[3].as_str()?.to_owned(),
            backend: id[4].as_str()?.to_owned(),
        })
    }
}

fn read_frame(input: &mut impl Read) -> RunResult<Value> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    if !(1..=FRAME_LIMIT).contains(&size) {
        return Err("mining-gpu-message".into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_frame(output: &mut impl Write, value: Value) -> RunResult<()> {
    let bytes = serde_json::to_vec(&value)?;
    if bytes.len() > FRAME_LIMIT {
        return Err("mining-gpu-message".into());
    }
    output.write_all(&(bytes.len() as u32).to_be_bytes())?;
    output.write_all(&bytes)?;
    output.flush()?;
    Ok(())
}

pub(super) struct Worker {
    child: Child,
    input: ChildStdin,
    replies: Receiver<Value>,
}

impl Worker {
    fn spawn() -> RunResult<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg("--cairn-gpu-worker");
        Self::start(command)
    }

    fn start(mut command: Command) -> RunResult<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "mining-gpu-worker")?;
        let input = child.stdin.take().expect("piped input");
        let mut output = child.stdout.take().expect("piped output");
        let (send, replies) = mpsc::sync_channel(1);
        let worker = Self {
            child,
            input,
            replies,
        };
        thread::Builder::new()
            .name("cairn-gpu-replies".to_owned())
            .spawn(move || {
                while let Ok(value) = read_frame(&mut output) {
                    if send.send(value).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| "mining-gpu-worker")?;
        Ok(worker)
    }

    fn send_request(&mut self, request: Value) -> RunResult<()> {
        // There is one request in flight, and each request is smaller than a pipe buffer.
        write_frame(&mut self.input, request).map_err(|_| "mining-gpu-worker".into())
    }

    pub(super) fn open(selected: Option<&Adapter>, job: &Job) -> RunResult<Self> {
        let mut worker = Self::spawn()?;
        worker.send_request(json!({"open": selected.map(Adapter::encode)}))?;
        if receive_reply(&worker.replies, job, START_LIMIT)? != true {
            return Err("mining-gpu-unavailable".into());
        }
        Ok(worker)
    }

    pub(super) fn find(
        &mut self,
        header: &Header,
        count: u32,
        job: &Job,
    ) -> RunResult<Option<u64>> {
        self.send_request(json!({"header": hex::encode(header.encode()), "count": count}))?;
        let result = receive_reply(&self.replies, job, SCAN_LIMIT)?;
        if let Some(error) = result.get("error") {
            return Err(match error.as_str() {
                Some("invalid-result") => "mining-gpu-result",
                _ => "mining-gpu-unavailable",
            }
            .into());
        }
        let offset = result
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .ok_or("mining-gpu-result")?;
        checked_nonce(header, count, offset).map_err(|_| "mining-gpu-result".into())
    }
}

fn receive_reply(replies: &Receiver<Value>, job: &Job, timeout: Duration) -> RunResult<Value> {
    let deadline = Instant::now() + timeout;
    loop {
        if job.stopping() {
            return Err("mining-stopped".into());
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("mining-gpu-timeout".into());
        }
        match replies.recv_timeout(left.min(Duration::from_millis(40))) {
            Ok(value) => return Ok(value),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("mining-gpu-worker".into()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[allow(dead_code)] // Compatibility clients use automatic adapter selection.
pub(in super::super) fn discover() -> RunResult<Vec<Adapter>> {
    let mut worker = Worker::spawn()?;
    worker.send_request(json!({"list":true}))?;
    let list = receive_reply(&worker.replies, &Job::default(), START_LIMIT)?;
    list.as_array()
        .ok_or_else(|| "mining-gpu-worker".into())
        .and_then(|list| {
            list.iter()
                .map(|row| Adapter::decode(row).ok_or_else(|| "mining-gpu-worker".into()))
                .collect()
        })
}

pub(in super::super) fn entry() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--cairn-gpu-worker")) {
        return false;
    }
    if serve(&mut io::stdin().lock(), &mut io::stdout().lock()).is_err() {
        std::process::exit(1);
    }
    true
}

fn serve(input: &mut impl Read, output: &mut impl Write) -> RunResult<()> {
    let first = read_frame(input)?;
    if first["list"] == true {
        let list: Vec<_> = local_adapters()
            .iter()
            .enumerate()
            .map(|(index, adapter)| Adapter::identify(index, adapter).encode())
            .collect();
        return write_frame(output, json!(list));
    }
    let selected = first.get("open").ok_or("mining-gpu-message")?;
    let vectors = if selected.is_null() {
        local_adapters()
    } else {
        let selected = Adapter::decode(selected).ok_or("mining-gpu-message")?;
        local_adapters()
            .into_iter()
            .enumerate()
            .filter_map(|(index, adapter)| {
                (Adapter::identify(index, &adapter) == selected).then_some(adapter)
            })
            .collect()
    };
    let expected = Network::named("mainnet")?.genesis();
    let scanner = vectors.iter().find_map(|adapter| {
        let scanner = GpuScanner::open(adapter).ok()?;
        (scanner.find(&expected, 1).ok()? == Some(expected.nonce)).then_some(scanner)
    });
    write_frame(output, json!(scanner.is_some()))?;
    let Some(scanner) = scanner else {
        return Ok(());
    };
    while let Ok(request) = read_frame(input) {
        let header = Header::decode(&hex::decode(
            request["header"].as_str().ok_or("mining-gpu-message")?,
        )?)?;
        let limit = request["count"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&count| count > 0 && count == batch_size(header.nonce, count))
            .ok_or("mining-gpu-message")?;
        let result = match scanner.find(&header, limit) {
            Ok(nonce) => json!(nonce.map_or(u32::MAX, |nonce| (nonce - header.nonce) as u32)),
            Err(error) if error.to_string() == "mining-gpu-result" => {
                json!({"error":"invalid-result"})
            }
            Err(_) => json!({"error":"scan"}),
        };
        write_frame(output, result)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_handles_exit_timeout_and_stop() -> RunResult<()> {
        let job = Job::default();
        let (send, replies) = mpsc::sync_channel(1);
        send.send(json!(true))?;
        assert_eq!(receive_reply(&replies, &job, START_LIMIT)?, true);
        assert_eq!(
            receive_reply(&replies, &job, Duration::from_millis(70))
                .unwrap_err()
                .to_string(),
            "mining-gpu-timeout"
        );
        drop(send);
        assert_eq!(
            receive_reply(&replies, &job, START_LIMIT)
                .unwrap_err()
                .to_string(),
            "mining-gpu-worker"
        );
        job.stop();
        assert_eq!(
            receive_reply(&replies, &job, START_LIMIT)
                .unwrap_err()
                .to_string(),
            "mining-stopped"
        );
        Ok(())
    }

    #[test]
    fn child_exit_closes_reply_pipe() -> RunResult<()> {
        #[cfg(windows)]
        let command = {
            let mut command = Command::new("cmd.exe");
            command.args(["/d", "/c", "exit 9"]);
            command
        };
        #[cfg(not(windows))]
        let command = {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "exit 9"]);
            command
        };
        let worker = Worker::start(command)?;
        assert_eq!(
            receive_reply(&worker.replies, &Job::default(), START_LIMIT)
                .unwrap_err()
                .to_string(),
            "mining-gpu-worker"
        );
        Ok(())
    }
}
