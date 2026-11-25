//! Scoped phone wallet transport. Its credentials cannot authorize local administration.
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rcgen::{CertificateParams, KeyPair};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    client::Resumption,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    RunResult,
    codec::{Id, MAX_TX},
    consensus::{Network, hash},
    hex_array,
    node::Engine,
    rpc,
    wallet::random,
    wire::{self, Budget},
};

const MAGIC: &[u8; 4] = b"CRNW";
const PREFIX: &str = "cairn-wallet:1:";
const INVITE_SECONDS: u64 = 300;
const SESSION_SECONDS: u64 = 7 * 86_400;
const MAX_INVITE: usize = 2300;
const MAX_CONNECTIONS: usize = 8;
const CALL_SECONDS: u64 = 8;
const MAX_REQUEST: usize = 2 * MAX_TX + 1024;

#[derive(Clone)]
struct Host {
    name: ServerName<'static>,
    host: String,
    port: u16,
}

impl Host {
    fn parse(text: &str, pending_port: bool) -> RunResult<Self> {
        if text.len() > 262 || !text.is_ascii() {
            return Err("phone-endpoint".into());
        }
        let (host, tail) = text.rsplit_once(':').ok_or("phone-endpoint-port")?;
        let port: u16 = tail.parse()?;
        if tail != port.to_string() || (port == 0 && !pending_port) {
            return Err("phone-endpoint-port".into());
        }
        let name = if let Some(inner) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let ip: std::net::Ipv6Addr = inner.parse()?;
            if ip.is_unspecified() || ip.is_multicast() {
                return Err("phone-endpoint-ip".into());
            }
            ip.to_string()
        } else if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
            if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
                return Err("phone-endpoint-ip".into());
            }
            ip.to_string()
        } else {
            if host.is_empty()
                || host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                        })
                })
            {
                return Err("phone-endpoint-hostname".into());
            }
            host.to_owned()
        };
        Ok(Self {
            host: name.clone(),
            name: ServerName::try_from(name)?,
            port,
        })
    }

    fn display(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn connect(&self) -> RunResult<TcpStream> {
        let addresses = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|_| "phone-resolve")?;
        // When DNS returns several routes, prefer the outcome that got furthest.
        let mut failure = (0, "phone-resolve");
        for address in addresses.take(4) {
            match wire::connect(address) {
                Ok(stream) => return Ok(stream),
                Err(error) => {
                    let result = match error.downcast_ref::<io::Error>().map(io::Error::kind) {
                        Some(io::ErrorKind::ConnectionRefused) => (4, "phone-port-refused"),
                        Some(io::ErrorKind::TimedOut) => (3, "phone-connect-timeout"),
                        Some(
                            io::ErrorKind::HostUnreachable
                            | io::ErrorKind::NetworkUnreachable
                            | io::ErrorKind::NetworkDown,
                        ) => (2, "phone-route-unreachable"),
                        _ => (1, "phone-connect"),
                    };
                    failure = failure.max(result);
                }
            }
        }
        Err(failure.1.into())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Invitation {
    address: String,
    certificate: String,
    code: String,
    expires: u64,
    network: String,
}

impl Drop for Invitation {
    fn drop(&mut self) {
        self.code.zeroize();
    }
}

pub struct InvitePreview {
    pub address: String,
    pub network: String,
    pub expires: u64,
    pub fingerprint: String,
}

fn decode_invitation(encoded: &str, net: Network) -> RunResult<(Invitation, Host, Vec<u8>)> {
    let encoded = encoded
        .strip_prefix(PREFIX)
        .ok_or("phone-invitation-version")?;
    if encoded.len() > MAX_INVITE {
        return Err("phone-invitation-size".into());
    }
    let raw = Zeroizing::new(URL_SAFE_NO_PAD.decode(encoded)?);
    let invitation: Invitation = serde_json::from_slice(&raw)?;
    if invitation.network != net.storage_name() {
        return Err("phone-invitation-network".into());
    }
    let now = crate::now();
    if invitation.expires <= now || invitation.expires.saturating_sub(now) > INVITE_SECONDS + 30 {
        return Err("phone-invitation-expired-or-clock".into());
    }
    hex_array::<16>(&invitation.code)?;
    let endpoint = Host::parse(&invitation.address, false)?;
    let certificate = URL_SAFE_NO_PAD.decode(invitation.certificate.as_bytes())?;
    if certificate.is_empty() || certificate.len() > 1024 {
        return Err("phone-certificate-size".into());
    }
    Ok((invitation, endpoint, certificate))
}

/// Discover the network for a review screen without making a network request.
pub fn inspect_any(encoded: &str) -> RunResult<InvitePreview> {
    for name in ["mainnet", "testnet", "regtest"] {
        match inspect(encoded, Network::named(name)?) {
            Err(error) if error.to_string() == "phone-invitation-network" => {}
            result => return result,
        }
    }
    Err("phone-invitation-unsupported-network".into())
}

pub fn inspect(encoded: &str, net: Network) -> RunResult<InvitePreview> {
    let (invite, host, certificate) = decode_invitation(encoded, net)?;
    Ok(InvitePreview {
        address: host.display(),
        network: net.name().to_owned(),
        expires: invite.expires,
        fingerprint: hex::encode(hash(b"phone-cert", &[&certificate])),
    })
}

struct Pending {
    digest: Id,
    expires: Instant,
}

struct Session {
    id: [u8; 8],
    deadline: Instant,
    expires: u64,
}

#[derive(Default)]
struct Credentials {
    pending: Option<Pending>,
    sessions: BTreeMap<Id, Session>,
}

pub struct Pairing {
    host: Host,
    cert: CertificateDer<'static>,
    net: Network,
    credentials: Mutex<Credentials>,
}

impl Pairing {
    pub fn issue(&self) -> RunResult<String> {
        let code = Zeroizing::new(random::<16>()?);
        let mut credentials = self.credentials.lock().map_err(|_| "phone-state")?;
        credentials.pending = Some(Pending {
            digest: hash(b"phone-invite", &[code.as_slice()]),
            expires: Instant::now() + Duration::from_secs(INVITE_SECONDS),
        });
        let raw = Zeroizing::new(serde_json::to_vec(&Invitation {
            address: self.host.display(),
            certificate: URL_SAFE_NO_PAD.encode(self.cert.as_ref()),
            code: hex::encode(*code),
            expires: crate::now().saturating_add(INVITE_SECONDS),
            network: self.net.storage_name().to_owned(),
        })?);
        Ok(format!(
            "{PREFIX}{}",
            URL_SAFE_NO_PAD.encode(raw.as_slice())
        ))
    }

    pub fn devices(&self) -> RunResult<Value> {
        let mut credentials = self.credentials.lock().map_err(|_| "phone-state")?;
        credentials
            .sessions
            .retain(|_, item| item.deadline > Instant::now());
        let devices = credentials
            .sessions
            .values()
            .map(|item| {
                json!({
                    "id":hex::encode(item.id),"expires":item.expires
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"devices":devices}))
    }

    pub fn revoke(&self, id: [u8; 8]) -> RunResult<bool> {
        let mut credentials = self.credentials.lock().map_err(|_| "phone-state")?;
        let before = credentials.sessions.len();
        credentials.sessions.retain(|_, item| item.id != id);
        Ok(credentials.sessions.len() != before)
    }

    fn enroll(&self, provided: [u8; 16]) -> RunResult<Value> {
        let digest = hash(b"phone-invite", &[&provided]);
        let mut credentials = self.credentials.lock().map_err(|_| "phone-state")?;
        if credentials.pending.as_ref().is_none_or(|item| {
            item.expires <= Instant::now() || !bool::from(digest.ct_eq(&item.digest))
        }) {
            return Err("phone-invitation-invalid".into());
        }
        credentials
            .sessions
            .retain(|_, item| item.deadline > Instant::now());
        if credentials.sessions.len() >= 32 {
            return Err("phone-device-capacity".into());
        }
        let mut id = random::<8>()?;
        while credentials.sessions.values().any(|item| item.id == id) {
            id = random()?;
        }
        let token = Zeroizing::new(random::<32>()?);
        let deadline = Instant::now() + Duration::from_secs(SESSION_SECONDS);
        let expires = crate::now().saturating_add(SESSION_SECONDS);
        credentials.sessions.insert(
            hash(b"phone-token", &[token.as_slice()]),
            Session {
                id,
                deadline,
                expires,
            },
        );
        credentials.pending = None;
        Ok(json!({"token":hex::encode(*token),"expires":expires,"id":hex::encode(id)}))
    }

    fn authorized(&self, provided: &[u8; 32]) -> RunResult<bool> {
        let credentials = self.credentials.lock().map_err(|_| "phone-state")?;
        let digest = hash(b"phone-token", &[provided]);
        // Bounded linear scan avoids a secret-dependent early lookup exit.
        let mut matched = subtle::Choice::from(0);
        let now = Instant::now();
        for (expected, session) in &credentials.sessions {
            matched |=
                expected.ct_eq(&digest) & subtle::Choice::from(u8::from(session.deadline > now));
        }
        Ok(bool::from(matched))
    }
}

pub struct Gateway {
    listener: TcpListener,
    config: Arc<ServerConfig>,
    pairing: Arc<Pairing>,
}

impl Gateway {
    pub fn bind(bind: SocketAddr, advertise: &str, net: Network) -> RunResult<Self> {
        let mut host = Host::parse(advertise, true)?;
        let listener = TcpListener::bind(bind)?;
        if host.port == 0 {
            host.port = listener.local_addr()?.port();
        }
        listener.set_nonblocking(true)?;
        let key = KeyPair::generate()?;
        let cert = CertificateParams::new(vec![host.host.clone()])?.self_signed(&key)?;
        let cert = cert.der().clone();
        let mut tls = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )?;
        tls.send_tls13_tickets = 0;
        Ok(Self {
            listener,
            config: Arc::new(tls),
            pairing: Arc::new(Pairing {
                host,
                cert,
                net,
                credentials: Mutex::default(),
            }),
        })
    }

    pub fn pairing(&self) -> Arc<Pairing> {
        self.pairing.clone()
    }
    pub fn address(&self) -> RunResult<SocketAddr> {
        Ok(self.listener.local_addr()?)
    }

    pub fn serve(self, engine: Arc<Engine>) -> RunResult<()> {
        let mut workers: Vec<(IpAddr, JoinHandle<()>)> = Vec::new();
        while engine.running() {
            for i in (0..workers.len()).rev() {
                if workers[i].1.is_finished() {
                    let _ = workers.swap_remove(i).1.join();
                }
            }
            if let Ok((stream, peer)) = self.listener.accept()
                && workers.len() < MAX_CONNECTIONS
                && workers.iter().filter(|item| item.0 == peer.ip()).count() < 3
            {
                let (config, pairing, engine) =
                    (self.config.clone(), self.pairing.clone(), engine.clone());
                workers.push((
                    peer.ip(),
                    thread::Builder::new()
                        .name("cairn-phone".into())
                        .stack_size(512 * 1024)
                        .spawn(move || {
                            let _ = serve_one(stream, config, &pairing, &engine);
                        })?,
                ));
            }
            thread::sleep(Duration::from_millis(15));
        }
        for (_, worker) in workers {
            let _ = worker.join();
        }
        Ok(())
    }
}

struct DeadlineSocket {
    tcp: TcpStream,
    deadline: Instant,
}
impl DeadlineSocket {
    fn new(tcp: TcpStream) -> Self {
        Self {
            tcp,
            deadline: Instant::now() + Duration::from_secs(CALL_SECONDS),
        }
    }
    fn check(&self) -> io::Result<()> {
        if Instant::now() >= self.deadline {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        Ok(())
    }
}
impl Read for DeadlineSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.tcp.read(bytes)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.tcp.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.check()?;
        self.tcp.flush()
    }
}

fn read_call(stream: &mut impl Read, limit: usize) -> RunResult<Value> {
    let end = Instant::now() + Duration::from_secs(CALL_SECONDS);
    let mut budget = Budget::default();
    while Instant::now() < end {
        if let Some(value) = wire::read(stream, MAGIC, limit, &mut budget)? {
            return Ok(value);
        }
    }
    Err("phone-timeout".into())
}

fn serve_one(
    tcp: TcpStream,
    config: Arc<ServerConfig>,
    pairing: &Pairing,
    engine: &Engine,
) -> RunResult<()> {
    wire::configure(&tcp)?;
    let socket = DeadlineSocket::new(tcp);
    let mut stream = StreamOwned::new(ServerConnection::new(config)?, socket);
    let request = read_call(&mut stream, MAX_REQUEST)?;
    let result = cross_device_request(engine, pairing, &request);
    let response = match result {
        Ok(data) => json!({"result":data}),
        Err(error) => {
            let detail = error.to_string();
            let public = match detail.as_str() {
                "phone-invitation-invalid"
                | "phone-device-capacity"
                | "phone-authentication"
                | "phone-network"
                | "phone-method"
                | "tip-changed-retry"
                | "missing-input"
                | "mempool-conflict"
                | "mempool-fee"
                | "mempool-capacity"
                | "duplicate-tx" => detail.as_str(),
                _ => "phone-request-rejected",
            };
            json!({"error":public})
        }
    };
    wire::write(&mut stream, MAGIC, &response)?;
    stream.flush()?;
    Ok(())
}

fn cross_device_request(engine: &Engine, pairing: &Pairing, request: &Value) -> RunResult<Value> {
    wire::fields(
        request,
        &["version", "network", "token", "method", "params"],
    )?;
    if request["version"] != 1 || request["network"] != pairing.net.id {
        return Err("phone-network".into());
    }
    let token = wire::text(request, "token")?;
    let method = wire::text(request, "method")?;
    let params = &request["params"];
    if method == "pair" {
        wire::fields(params, &[])?;
        return pairing.enroll(hex_array(token)?);
    }
    if !pairing.authorized(&Zeroizing::new(hex_array(token)?))? {
        return Err("phone-authentication".into());
    }
    match method {
        "status" => {
            wire::fields(params, &[])?;
            let (id, header) = engine.store.tip()?;
            Ok(json!({"network":pairing.net.name(),"tip":hex::encode(id),"height":header.height}))
        }
        "utxos" | "wallet-view" | "history" | "transaction" | "submit-tx" => {
            rpc::dispatch(engine, method, params)
        }
        _ => Err("phone-method".into()),
    }
}

pub struct PhoneClient {
    host: Host,
    config: Arc<ClientConfig>,
    certificate: Vec<u8>,
    net: Network,
    token: Zeroizing<[u8; 32]>,
    pub expires: u64,
}

fn exchange(
    config: Arc<ClientConfig>,
    host: &Host,
    net: Network,
    token: &str,
    method: &str,
    params: Value,
) -> RunResult<Value> {
    let tcp = host.connect()?;
    let server = ClientConnection::new(config, host.name.clone())?;
    let mut stream = StreamOwned::new(server, DeadlineSocket::new(tcp));
    // Complete TLS before the first application write. The socket's short read
    // timeout polls for progress and must not abort a handshake that can continue.
    while stream.conn.is_handshaking() {
        stream.sock.check().map_err(|_| "phone-timeout")?;
        match stream.conn.complete_io(&mut stream.sock) {
            Ok((0, 0)) if stream.conn.is_handshaking() => return Err("peer-closed".into()),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => {
                stream.sock.check().map_err(|_| "phone-timeout")?;
                return Err(error.into());
            }
        }
    }
    wire::write(
        &mut stream,
        MAGIC,
        &json!({
            "version":1,"network":net.id,"method":method,"token":token,"params":params,
        }),
    )?;
    stream.flush()?;
    let mut response = read_call(&mut stream, wire::LIMIT)?;
    if let Some(error) = response["error"].as_str() {
        return Err(error.to_owned().into());
    }
    response
        .as_object_mut()
        .and_then(|object| object.remove("result"))
        .ok_or_else(|| "phone-response".into())
}

impl PhoneClient {
    pub fn pair(encoded: &str, net: Network) -> RunResult<Self> {
        let (invite, host, cert) = decode_invitation(encoded, net)?;
        let config = client_config(&cert)?;
        let response = exchange(config.clone(), &host, net, &invite.code, "pair", json!({}))?;
        let token = Zeroizing::new(hex_array(wire::text(&response, "token")?)?);
        let expires = response["expires"].as_u64().ok_or("phone-session-expiry")?;
        if expires <= crate::now() || expires.saturating_sub(crate::now()) > SESSION_SECONDS + 30 {
            return Err("phone-session-expiry".into());
        }
        Ok(Self {
            host,
            config,
            certificate: cert,
            net,
            token,
            expires,
        })
    }

    pub fn network(&self) -> Network {
        self.net
    }
    pub fn address(&self) -> String {
        self.host.display()
    }

    pub(crate) fn save(&self, path: &std::path::Path) -> RunResult<()> {
        let token = Zeroizing::new(hex::encode(*self.token));
        let bytes = Zeroizing::new(serde_json::to_vec(&SavedConnection {
            address: self.address(),
            certificate: URL_SAFE_NO_PAD.encode(&self.certificate),
            expires: self.expires,
            network: self.net.storage_name().to_owned(),
            token: token.to_string(),
        })?);
        crate::store::replace_private(path, &bytes)
    }

    pub(crate) fn open(path: &std::path::Path, net: Network) -> RunResult<Self> {
        let bytes = Zeroizing::new(rpc::bounded(path, 4096)?);
        let saved: SavedConnection = serde_json::from_slice(&bytes)?;
        if saved.network != net.storage_name()
            || saved.expires <= crate::now()
            || saved.expires.saturating_sub(crate::now()) > SESSION_SECONDS + 30
        {
            return Err("phone-session-expired-or-network".into());
        }
        let host = Host::parse(&saved.address, false)?;
        let cert = URL_SAFE_NO_PAD.decode(saved.certificate.as_bytes())?;
        let config = client_config(&cert)?;
        Ok(Self {
            host,
            config,
            certificate: cert,
            net,
            token: Zeroizing::new(hex_array(&saved.token)?),
            expires: saved.expires,
        })
    }

    pub fn call(&self, method: &str, params: Value) -> RunResult<Value> {
        if crate::now() >= self.expires {
            return Err("phone-session-expired".into());
        }
        exchange(
            self.config.clone(),
            &self.host,
            self.net,
            &Zeroizing::new(hex::encode(*self.token)),
            method,
            params,
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedConnection {
    address: String,
    certificate: String,
    expires: u64,
    network: String,
    token: String,
}

impl Drop for SavedConnection {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

fn client_config(cert: &[u8]) -> RunResult<Arc<ClientConfig>> {
    if cert.is_empty() || cert.len() > 1024 {
        return Err("phone-certificate-size".into());
    }
    let mut trust = RootCertStore::empty();
    trust.add(CertificateDer::from(cert))?;
    let mut tls = ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
        .with_root_certificates(trust)
        .with_no_client_auth();
    tls.resumption = Resumption::disabled();
    Ok(Arc::new(tls))
}
