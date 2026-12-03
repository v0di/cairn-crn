use std::{
    collections::{BTreeSet, VecDeque},
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::{RunResult, hex_array};

pub const PEER_MAGIC: &[u8; 4] = b"CRN1";
pub const ADMIN_MAGIC: &[u8; 4] = b"CRNA";
pub const LIMIT: usize = 2_100_000;
const WINDOW: Duration = Duration::from_secs(10);
const MAX_FRAMES: usize = 128;
const MAX_BYTES: usize = 4 * 1024 * 1024;

pub struct Budget {
    events: VecDeque<(Instant, usize)>,
    bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            events: VecDeque::with_capacity(MAX_FRAMES),
            bytes: 0,
        }
    }
}

impl Budget {
    pub fn admit(&mut self, size: usize, at: Instant) -> bool {
        self.admit_with_reserve(size, at, 0, 0)
    }

    pub(crate) fn admit_bulk(&mut self, size: usize, at: Instant) -> bool {
        // Keep room for locator, inventory, and discovery frames during body transfers.
        self.admit_with_reserve(size, at, 16, 16 * 1024)
    }

    fn admit_with_reserve(
        &mut self,
        size: usize,
        at: Instant,
        frames: usize,
        bytes: usize,
    ) -> bool {
        while self
            .events
            .front()
            .is_some_and(|(time, _)| at.duration_since(*time) >= WINDOW)
        {
            if let Some((_, size)) = self.events.pop_front() {
                self.bytes -= size;
            }
        }
        if self.events.len() >= MAX_FRAMES - frames
            || self.bytes.saturating_add(size) > MAX_BYTES - bytes
        {
            return false;
        }
        self.bytes += size;
        self.events.push_back((at, size));
        true
    }
}

fn timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn complete(stream: &mut impl Read, mut out: &mut [u8], deadline: Instant) -> RunResult<()> {
    while !out.is_empty() {
        if Instant::now() >= deadline {
            return Err("frame-timeout".into());
        }
        match stream.read(out) {
            Ok(0) => return Err("peer-closed".into()),
            Ok(read) => out = &mut out[read..],
            Err(error) if timeout(&error) || error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn canonical(value: &Value, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    match value {
        Value::Array(values) => values.iter().all(|child| canonical(child, depth + 1)),
        Value::Object(values) => values.values().all(|child| canonical(child, depth + 1)),
        Value::Number(number) => number
            .as_i64()
            .is_some_and(|value| value.unsigned_abs() <= 9_007_199_254_740_991),
        _ => true,
    }
}

struct CanonicalBytes<'a>(&'a [u8]);

impl Write for CanonicalBytes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .strip_prefix(bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn decode(raw: &[u8]) -> RunResult<Value> {
    if raw.is_empty() || raw.len() > LIMIT {
        return Err("frame-size".into());
    }
    // Preflight structural depth and collection size before allocating the JSON tree.
    let mut depth = 0u8;
    let mut separators = 0u16;
    let mut quoted = false;
    let mut escaped = false;
    for &byte in raw {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > 9 {
                    return Err("json-depth".into());
                }
            }
            b']' | b'}' => depth = depth.checked_sub(1).ok_or("json-depth")?,
            b',' => {
                separators += 1;
                if separators > 4096 {
                    return Err("json-collection-size".into());
                }
            }
            _ => {}
        }
    }
    let value: Value = serde_json::from_slice(raw)?;
    let mut matched = CanonicalBytes(raw);
    if !canonical(&value, 0)
        || serde_json::to_writer(&mut matched, &value).is_err()
        || !matched.0.is_empty()
    {
        return Err("noncanonical-json".into());
    }
    Ok(value)
}

pub fn read(
    stream: &mut impl Read,
    magic: &[u8; 4],
    limit: usize,
    budget: &mut Budget,
) -> RunResult<Option<Value>> {
    let mut header = [0; 8];
    match stream.read(&mut header[..1]) {
        Ok(0) => return Err("peer-closed".into()),
        Ok(_) => {}
        Err(error) if timeout(&error) || error.kind() == io::ErrorKind::Interrupted => {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    complete(stream, &mut header[1..], deadline)?;
    if &header[..4] != magic {
        return Err("frame-magic".into());
    }
    let size = u32::from_be_bytes(header[4..].try_into()?) as usize;
    if size == 0 || size > limit.min(LIMIT) || !budget.admit(size, Instant::now()) {
        return Err("frame-limit".into());
    }
    let mut raw = vec![0; size];
    complete(stream, &mut raw, deadline)?;
    Ok(Some(decode(&raw)?))
}

pub fn write(stream: &mut impl Write, magic: &[u8; 4], value: &Value) -> RunResult<()> {
    let raw = serde_json::to_vec(value)?;
    write_encoded(stream, magic, &raw)
}

pub(crate) fn write_encoded(stream: &mut impl Write, magic: &[u8; 4], raw: &[u8]) -> RunResult<()> {
    if raw.is_empty() || raw.len() > LIMIT {
        return Err("outbound-frame-limit".into());
    }
    stream.write_all(magic)?;
    stream.write_all(&(raw.len() as u32).to_be_bytes())?;
    stream.write_all(raw)?;
    Ok(())
}

pub fn fields(value: &Value, names: &[&str]) -> RunResult<()> {
    let object = value.as_object().ok_or("message-object")?;
    if object.len() != names.len() || !names.iter().all(|key| object.contains_key(*key)) {
        return Err("message-fields".into());
    }
    Ok(())
}

pub fn text<'a>(value: &'a Value, key: &str) -> RunResult<&'a str> {
    Ok(value[key].as_str().ok_or("message-string")?)
}

pub fn hashes(value: &Value, limit: usize) -> RunResult<Vec<[u8; 32]>> {
    let items = value.as_array().ok_or("message-array")?;
    if items.len() > limit {
        return Err("inventory-limit".into());
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let id = hex_array(item.as_str().ok_or("inventory-id")?)?;
        if !seen.insert(id) {
            return Err("inventory-duplicate".into());
        }
        result.push(id);
    }
    Ok(result)
}

pub fn from_hex(value: &Value, key: &str, limit: usize) -> RunResult<Vec<u8>> {
    let value = text(value, key)?;
    if value.len() > limit * 2
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("object-size-or-format".into());
    }
    Ok(hex::decode(value)?)
}

pub fn configure(stream: &TcpStream) -> RunResult<()> {
    // Winsock can inherit nonblocking mode from the listener. These workers
    // rely on blocking reads with deadlines to sleep while the socket is idle.
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    Ok(())
}

pub fn connect(address: SocketAddr) -> RunResult<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    configure(&stream)?;
    Ok(stream)
}

#[cfg(test)]
mod socket_tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn configured_stream_waits_for_its_read_timeout() -> RunResult<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let _idle_sender = TcpStream::connect(listener.local_addr()?)?;
        let (mut stream, _) = listener.accept()?;
        configure(&stream)?;
        let start = Instant::now();
        assert!(read(&mut stream, PEER_MAGIC, 512, &mut Budget::default())?.is_none());
        assert!(start.elapsed() >= Duration::from_millis(100));
        Ok(())
    }
}
#[test]
fn bulk_limit_leaves_control_capacity_without_increasing_ingress_allowance() {
    let at = Instant::now();
    let mut rate = Budget::default();
    for _ in 0..(MAX_FRAMES - 16) {
        assert!(rate.admit_bulk(1, at));
    }
    assert!(!rate.admit_bulk(1, at));
    for _ in 0..16 {
        assert!(rate.admit(1, at));
    }
    assert!(!rate.admit(1, at));
    assert!(rate.admit_bulk(MAX_BYTES - 16 * 1024, at + WINDOW));
    assert!(!rate.admit_bulk(1, at + WINDOW));
    assert!(rate.admit(16 * 1024, at + WINDOW));
    assert!(!rate.admit(1, at + WINDOW));
}
