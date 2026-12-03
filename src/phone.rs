//! Scoped phone wallet transport. Its credentials cannot authorize local administration.
use std::{
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    path::Path,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rcgen::{CertificateParams, KeyPair};
use rustls::{
    CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, RootCertStore,
    ServerConfig, ServerConnection, SignatureScheme, StreamOwned,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{WebPkiSupportedAlgorithms, verify_tls13_signature},
    pki_types::pem::PemObject,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{
    RunResult,
    codec::MAX_TX,
    consensus::Network,
    hex_array,
    node::Engine,
    rpc,
    wire::{self, Budget},
};

const MAGIC: &[u8; 4] = b"CRNW";
const ALPN: &[u8] = b"cairn-wallet/2";
const VERSION: u64 = 2;
const IDENTITY_LIMIT: usize = 8192;
const MAX_CONNECTIONS: usize = 8;
const CALL_SECONDS: u64 = 8;
const MAX_REQUEST: usize = 2 * MAX_TX + 1024;
const CONNECTION_CODE_PREFIX: &str = "cairn-node:1:";
const CONNECTION_CODE_MAX: usize = 600;

/// Public wallet connection details. Parsing a code has no network or storage side effects.
#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionDetails {
    pub address: String,
    pub network: String,
    pub fingerprint: String,
}

impl ConnectionDetails {
    pub fn new(address: &str, network: Network, fingerprint: &str) -> RunResult<Self> {
        Ok(Self {
            address: Host::parse(address, false)?.display(),
            network: network.name().into(),
            fingerprint: parse_pin(fingerprint)?.map(hex::encode).unwrap_or_default(),
        })
    }

    pub fn encode(&self) -> RunResult<String> {
        let details = Self::new(
            &self.address,
            Network::named(&self.network)?,
            &self.fingerprint,
        )?;
        let code = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&details)?);
        Ok(format!("{CONNECTION_CODE_PREFIX}{code}"))
    }

    pub fn decode(code: &str) -> RunResult<Self> {
        if code.len() > CONNECTION_CODE_MAX {
            return Err("connection-code-size".into());
        }
        let body = code
            .strip_prefix(CONNECTION_CODE_PREFIX)
            .ok_or("connection-code-type")?;
        let bytes = URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| "connection-code-format")?;
        let details: Self = serde_json::from_slice(&bytes).map_err(|_| "connection-code-format")?;
        if details.encode().map_err(|_| "connection-code-details")? != code {
            return Err("connection-code-format".into());
        }
        Ok(details)
    }
}

#[derive(Clone)]
struct Host {
    name: ServerName<'static>,
    host: String,
    port: u16,
}

impl Host {
    fn parse(text: &str, pending_port: bool) -> RunResult<Self> {
        let text = text.trim();
        if text.len() > 262 || !text.is_ascii() {
            return Err("phone-endpoint".into());
        }
        let normalized = text.to_ascii_lowercase();
        let (host, tail) = normalized.rsplit_once(':').ok_or("phone-endpoint-port")?;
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
struct Identity {
    version: u64,
    certificate: String,
    key: Zeroizing<String>,
}

fn fingerprint(certificate: &[u8]) -> [u8; 32] {
    Sha256::digest(certificate).into()
}

fn self_signed(
    profile: &Path,
    host: &Host,
) -> RunResult<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let path = profile.join("wallet-listener-tls.json");
    let raw = match rpc::bounded(&path, IDENTITY_LIMIT) {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            let key = KeyPair::generate()?;
            let cert = CertificateParams::new(vec![host.host.clone()])?.self_signed(&key)?;
            let bytes = Zeroizing::new(serde_json::to_vec(&Identity {
                version: 1,
                certificate: URL_SAFE_NO_PAD.encode(cert.der()),
                key: Zeroizing::new(URL_SAFE_NO_PAD.encode(Zeroizing::new(key.serialize_der()))),
            })?);
            crate::store::write_new(&path, &bytes)?;
            bytes
        }
        Err(error) => return Err(error),
    };
    let identity: Identity = serde_json::from_slice(&raw)?;
    if identity.version != 1 {
        return Err("phone-identity-version".into());
    }
    Ok((
        vec![CertificateDer::from(
            URL_SAFE_NO_PAD.decode(identity.certificate)?,
        )],
        PrivatePkcs8KeyDer::from(URL_SAFE_NO_PAD.decode(identity.key.as_bytes())?).into(),
    ))
}

fn pem_identity(
    certificate: &Path,
    key: &Path,
) -> RunResult<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let bytes = rpc::bounded(certificate, 32 * 1024)?;
    let chain = CertificateDer::pem_slice_iter(&bytes).collect::<Result<Vec<_>, _>>()?;
    if chain.is_empty() || chain.len() > 8 {
        return Err("phone-certificate-chain".into());
    }
    let secret = Zeroizing::new(rpc::bounded(key, 8192)?);
    let key = PrivateKeyDer::from_pem_slice(&secret)?;
    Ok((chain, key))
}

pub struct Gateway {
    listener: TcpListener,
    config: Arc<ServerConfig>,
    net: Network,
    info: Value,
}

impl Gateway {
    pub fn bind(
        bind: SocketAddr,
        advertise: &str,
        net: Network,
        profile: &Path,
        pem: Option<(&Path, &Path)>,
    ) -> RunResult<Self> {
        let mut host = Host::parse(advertise, true)?;
        let listener = TcpListener::bind(bind)?;
        if host.port == 0 {
            host.port = listener.local_addr()?.port();
        }
        listener.set_nonblocking(true)?;
        let (chain, key) = match pem {
            Some((certificate, key)) => pem_identity(certificate, key)?,
            None => self_signed(profile, &host)?,
        };
        let digest = fingerprint(chain[0].as_ref());
        let mut tls = ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
            .with_no_client_auth()
            .with_single_cert(chain, key)?;
        tls.alpn_protocols = vec![ALPN.to_vec()];
        tls.send_tls13_tickets = 0;
        let info = json!({
            "address":host.display(),"network":net.name(),
            "fingerprint":hex::encode(digest),"configuredCertificate":pem.is_some()
        });
        Ok(Self {
            listener,
            config: Arc::new(tls),
            net,
            info,
        })
    }

    pub fn info(&self) -> Value {
        self.info.clone()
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
                let (config, net, engine) = (self.config.clone(), self.net, engine.clone());
                workers.push((
                    peer.ip(),
                    thread::Builder::new()
                        .name("cairn-phone".into())
                        .stack_size(512 * 1024)
                        .spawn(move || {
                            let _ = serve_one(stream, config, net, &engine);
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
    net: Network,
    engine: &Engine,
) -> RunResult<()> {
    wire::configure(&tcp)?;
    let socket = DeadlineSocket::new(tcp);
    let mut stream = StreamOwned::new(ServerConnection::new(config)?, socket);
    let request = read_call(&mut stream, MAX_REQUEST)?;
    if stream.conn.alpn_protocol() != Some(ALPN) {
        return Err("phone-protocol".into());
    }
    let result = cross_device_request(engine, net, &request);
    let response = match result {
        Ok(data) => json!({"result":data}),
        Err(error) => {
            let detail = error.to_string();
            let public = match detail.as_str() {
                "phone-network" | "phone-method" | "phone-protocol" | "tip-changed-retry"
                | "missing-input" | "mempool-conflict" | "mempool-fee" | "mempool-capacity"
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

fn cross_device_request(engine: &Engine, net: Network, request: &Value) -> RunResult<Value> {
    wire::fields(request, &["version", "network", "method", "params"])?;
    if request["version"] != VERSION {
        return Err("phone-protocol".into());
    }
    if request["network"] != net.id {
        return Err("phone-network".into());
    }
    let method = wire::text(request, "method")?;
    let params = &request["params"];
    match method {
        "status" => {
            wire::fields(params, &[])?;
            let (id, header) = engine.store.tip()?;
            Ok(
                json!({"network":net.name(),"tip":hex::encode(id),"height":header.height,
                "sync":engine.sync_status(id)?}),
            )
        }
        "utxos" | "wallet-view" | "wallet-change" | "history" | "transaction" | "submit-tx"
        | "fee-estimates" => rpc::dispatch(engine, method, params),
        _ => Err("phone-method".into()),
    }
}

pub struct PhoneClient {
    host: Host,
    config: Arc<ClientConfig>,
    pin: Option<[u8; 32]>,
    net: Network,
    traffic: Arc<crate::traffic::Traffic>,
}

fn exchange(
    config: Arc<ClientConfig>,
    host: &Host,
    net: Network,
    method: &str,
    params: Value,
    traffic: &crate::traffic::Traffic,
) -> RunResult<Value> {
    let tcp = host.connect()?;
    let server = ClientConnection::new(config, host.name.clone())?;
    let mut stream = StreamOwned::new(
        server,
        crate::traffic::Metered(DeadlineSocket::new(tcp), traffic),
    );
    // Complete TLS before the first application write. The socket's short read
    // timeout polls for progress and must not abort a handshake that can continue.
    while stream.conn.is_handshaking() {
        stream.sock.0.check().map_err(|_| "phone-timeout")?;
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
                stream.sock.0.check().map_err(|_| "phone-timeout")?;
                if matches!(
                    error
                        .get_ref()
                        .and_then(|cause| cause.downcast_ref::<rustls::Error>()),
                    Some(rustls::Error::InvalidCertificate(_))
                ) {
                    return Err("phone-identity".into());
                }
                return Err(error.into());
            }
        }
    }
    if stream.conn.alpn_protocol() != Some(ALPN) {
        return Err("phone-protocol".into());
    }
    wire::write(
        &mut stream,
        MAGIC,
        &json!({
            "version":VERSION,"network":net.id,"method":method,"params":params,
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

pub fn validate_address(address: &str, pin: &str) -> RunResult<()> {
    Host::parse(address, false)?;
    parse_pin(pin)?;
    Ok(())
}

fn parse_pin(pin: &str) -> RunResult<Option<[u8; 32]>> {
    let pin = pin.trim();
    if pin.is_empty() {
        return Ok(None);
    }
    if pin.len() != 64 {
        return Err("phone-fingerprint".into());
    }
    Ok(Some(
        hex_array(&pin.to_ascii_lowercase()).map_err(|_| "phone-fingerprint")?,
    ))
}

impl PhoneClient {
    pub fn connect(address: &str, pin: &str, net: Network) -> RunResult<Self> {
        let details = ConnectionDetails::new(address, net, pin)?;
        let client = Self::from_saved(&details.address, &details.trust()?, net)?;
        client.verify()?;
        Ok(client)
    }

    pub(crate) fn verify(&self) -> RunResult<Value> {
        self.call("status", json!({}))
    }

    pub(crate) fn from_saved(address: &str, trust: &SavedTrust, net: Network) -> RunResult<Self> {
        Ok(Self::new(
            Host::parse(address, false)?,
            trust.pin()?,
            net,
            public_roots(),
        ))
    }

    pub(crate) fn trust(&self) -> SavedTrust {
        SavedTrust::from_pin(self.pin)
    }

    fn new(host: Host, pin: Option<[u8; 32]>, net: Network, roots: RootCertStore) -> Self {
        Self {
            host,
            pin,
            net,
            config: client_config(pin, roots),
            traffic: Arc::default(),
        }
    }

    pub fn network(&self) -> Network {
        self.net
    }

    pub fn address(&self) -> String {
        self.host.display()
    }

    pub(crate) fn save(&self, path: &Path) -> RunResult<()> {
        crate::store::replace_private(
            path,
            &serde_json::to_vec(&SavedConnection {
                version: VERSION,
                address: self.address(),
                trust: self.trust(),
                network: self.net.storage_name().to_owned(),
            })?,
        )
    }

    pub(crate) fn open(path: &Path, net: Network) -> RunResult<Self> {
        let bytes = Zeroizing::new(rpc::bounded(path, 4096)?);
        let saved: SavedConnection =
            serde_json::from_slice(&bytes).map_err(|_| "phone-connection-upgrade")?;
        if saved.version != VERSION || saved.network != net.storage_name() {
            return Err("phone-connection-upgrade".into());
        }
        Self::from_saved(&saved.address, &saved.trust, net)
    }

    pub fn call(&self, method: &str, params: Value) -> RunResult<Value> {
        let response = exchange(
            self.config.clone(),
            &self.host,
            self.net,
            method,
            params,
            &self.traffic,
        )?;
        if method == "status" {
            if response["network"] != self.net.name() {
                return Err("phone-network".into());
            }
            if !response["height"].is_u64()
                || response["tip"]
                    .as_str()
                    .and_then(|tip| hex_array::<32>(tip).ok())
                    .is_none()
            {
                return Err("phone-response".into());
            }
        }
        Ok(response)
    }

    pub(crate) fn measured(mut self, root: &Path, id: &str) -> Self {
        self.traffic = crate::traffic::Traffic::wallet(root, id);
        self
    }

    pub(crate) fn traffic(&self) -> Option<crate::traffic::Sample> {
        self.traffic.sample()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedConnection {
    version: u64,
    address: String,
    network: String,
    trust: SavedTrust,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SavedTrust {
    PublicCa,
    Fingerprint(String),
}

impl SavedTrust {
    pub(crate) fn from_pin(pin: Option<[u8; 32]>) -> Self {
        pin.map_or(Self::PublicCa, |pin| Self::Fingerprint(hex::encode(pin)))
    }

    pub(crate) fn pin(&self) -> RunResult<Option<[u8; 32]>> {
        match self {
            Self::PublicCa => Ok(None),
            Self::Fingerprint(pin) => Ok(Some(parse_pin(pin)?.ok_or("phone-fingerprint")?)),
        }
    }
}

impl ConnectionDetails {
    pub(crate) fn trust(&self) -> RunResult<SavedTrust> {
        Ok(SavedTrust::from_pin(parse_pin(&self.fingerprint)?))
    }
}

fn public_roots() -> RootCertStore {
    RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    }
}

#[derive(Debug)]
struct PinnedCertificate {
    pin: [u8; 32],
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedCertificate {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if bool::from(fingerprint(certificate.as_ref()).ct_eq(&self.pin)) {
            return Ok(ServerCertVerified::assertion());
        }
        Err(rustls::Error::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure,
        ))
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("Cairn requires TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn client_config(pin: Option<[u8; 32]>, roots: RootCertStore) -> Arc<ClientConfig> {
    let builder = ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13]);
    let mut tls = match pin {
        Some(pin) => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedCertificate {
                pin,
                algorithms: rustls::crypto::ring::default_provider()
                    .signature_verification_algorithms,
            }))
            .with_no_client_auth(),
        None => builder.with_root_certificates(roots).with_no_client_auth(),
    };
    tls.alpn_protocols = vec![ALPN.to_vec()];
    tls.resumption = Resumption::disabled();
    Arc::new(tls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_qr_is_bounded_canonical_and_type_specific() -> RunResult<()> {
        let net = Network::named("testnet")?;
        let pin = "8A".repeat(32);
        for address in [
            "NODE.EXAMPLE:39491",
            "100.64.12.21:56758",
            "[2001:db8::1]:1234",
        ] {
            for certificate in [pin.as_str(), ""] {
                let details = ConnectionDetails::new(address, net, certificate)?;
                let encoded = details.encode()?;
                assert_eq!(ConnectionDetails::decode(&encoded)?, details);
                assert!(ConnectionDetails::decode(&(encoded + "=")).is_err());
            }
        }
        for raw in [
            r#"{"address":"host:1","network":"testnet","fingerprint":"","password":"unexpected"}"#,
            r#"{"address":"host:1","address":"other:2","network":"testnet","fingerprint":""}"#,
            r#"{"address":"host:1","network":"unknown","fingerprint":""}"#,
            r#"{"address":"https://host:1","network":"testnet","fingerprint":""}"#,
            r#"{"address":"host:1","network":"testnet","fingerprint":"bad"}"#,
            r#"{"address":"host:1","network":"testnet"}"#,
            r#"{"network":"testnet","address":"host:1","fingerprint":""}"#,
        ] {
            let encoded = format!("{CONNECTION_CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(raw));
            assert!(ConnectionDetails::decode(&encoded).is_err(), "{raw}");
        }
        assert!(ConnectionDetails::decode(&"x".repeat(601)).is_err());
        assert!(ConnectionDetails::decode("cairn-node:2:a").is_err());
        assert!(ConnectionDetails::decode(&crate::wallet::address(net, [42; 32])?).is_err());
        Ok(())
    }

    #[test]
    fn hostname_validation_and_alpn_with_configured_pem() -> RunResult<()> {
        let directory = std::env::temp_dir().join(format!(
            "cairn-phone-pki-{}",
            hex::encode(crate::wallet::random::<16>()?)
        ));
        std::fs::create_dir(&directory)?;
        let checked = (|| -> RunResult<()> {
            let key = KeyPair::generate()?;
            let certificate =
                CertificateParams::new(vec!["localhost".into()])?.self_signed(&key)?;
            let cert_path = directory.join("test-certificate.pem");
            let key_path = directory.join("test-key.pem");
            let pem = |label: &str, bytes: &[u8]| {
                format!(
                    "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                )
            };
            crate::store::write_new(&cert_path, pem("CERTIFICATE", certificate.der()).as_bytes())?;
            let pem_key = Zeroizing::new(pem("PRIVATE KEY", &Zeroizing::new(key.serialize_der())));
            crate::store::write_new(&key_path, pem_key.as_bytes())?;
            let net = Network::named("regtest")?;
            let store =
                crate::store::Store::open(&directory, net, None, crate::store::DEFAULT_DISK)?;
            let gateway = Gateway::bind(
                "127.0.0.1:0".parse()?,
                "localhost:0",
                net,
                &directory,
                Some((&cert_path, &key_path)),
            )?;
            let endpoint = Host::parse(wire::text(&gateway.info(), "address")?, false)?;
            let engine = Arc::new(Engine::new(store));
            let server = engine.clone();
            let worker = thread::spawn(move || gateway.serve(server));
            let checks = (|| -> RunResult<()> {
                let mut roots = RootCertStore::empty();
                roots.add(certificate.der().clone())?;
                let client = PhoneClient::new(endpoint.clone(), None, net, roots.clone());
                assert_eq!(client.call("status", json!({}))?["network"], "regtest");
                let wrong_host = Host::parse(&format!("127.0.0.1:{}", endpoint.port), false)?;
                let mismatched = PhoneClient::new(wrong_host, None, net, roots.clone());
                assert_eq!(
                    mismatched
                        .call("status", json!({}))
                        .unwrap_err()
                        .to_string(),
                    "phone-identity"
                );
                let mut wrong_protocol = client_config(None, roots);
                Arc::get_mut(&mut wrong_protocol)
                    .ok_or("TLS config shared")?
                    .alpn_protocols
                    .clear();
                assert_eq!(
                    exchange(
                        wrong_protocol,
                        &endpoint,
                        net,
                        "status",
                        json!({}),
                        &crate::traffic::Traffic::default()
                    )
                    .unwrap_err()
                    .to_string(),
                    "phone-protocol"
                );
                Ok(())
            })();
            engine
                .stop
                .store(true, std::sync::atomic::Ordering::Release);
            worker.join().map_err(|_| "test server")??;
            checks
        })();
        std::fs::remove_dir_all(directory)?;
        checked
    }
}
