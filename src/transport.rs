use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use ml_dsa::{Keypair, MlDsa87, SigningKey};
use rustls::{
    ClientConfig, ClientConnection, Connection, DigitallySignedStruct, ServerConfig,
    ServerConnection, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use zeroize::Zeroizing;

use crate::{
    Digest, Network,
    crypto::{self, PublicKey, SignatureBytes},
    hybrid_tls::{GROUP, SEC_P384_ML_KEM_1024},
    traffic::Meter,
};

const ALPN: &[u8] = b"cairn/1";
const ADDRESS_ALPN: &[u8] = b"cairn/2";
const NAME: &str = "cairn.invalid";
const EXPORTER: &[u8] = b"EXPORTER-Cairn-PQ-Authentication-v1";
const INITIATE: &[u8] = b"CAIRN/PQ/1/initiate";
const RESPOND: &[u8] = b"CAIRN/PQ/1/respond";
const KEY_BYTES: usize = 2592;
const NONCE_BYTES: usize = 32;
const INTRO_BYTES: usize = 5 + KEY_BYTES + NONCE_BYTES + 64;
const ADDRESS_INTRO_BYTES: usize = INTRO_BYTES + 64;
const HELLO_BYTES: usize = KEY_BYTES + NONCE_BYTES;
const HANDSHAKE_BYTES: usize = 32 * 1024;
const HANDSHAKE_TIME: Duration = Duration::from_secs(6);
const FRAME_TIME: Duration = Duration::from_secs(8);
const REQUEST_IDLE: Duration = Duration::from_secs(30);
const BLOCK_RESULT_START: Duration = Duration::from_secs(30);
const IDLE_CANCEL_POLL: Duration = Duration::from_millis(500);
pub const MAX_FRAME: usize = crate::transaction::MAX_BYTES + 1;
const FRAME_WIRE_BYTES: usize = MAX_FRAME + 64 * 1024;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Peer = 1,
    Wallet = 2,
    WalletSync = 3,
    Mining = 4,
}

impl Service {
    fn decode(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::Peer),
            2 => Ok(Self::Wallet),
            3 => Ok(Self::WalletSync),
            4 => Ok(Self::Mining),
            _ => Err("unknown-connection-service".into()),
        }
    }
}

pub struct Identity {
    network: Network,
    signing: SigningKey<MlDsa87>,
}

impl Identity {
    pub fn generate(network: Network) -> Result<Self> {
        let mut seed = Zeroizing::new(ml_dsa::Seed::default());
        getrandom::getrandom(seed.as_mut_slice()).map_err(|_| "os-entropy")?;
        Ok(Self::from_seed(network, &seed))
    }

    pub(crate) fn from_seed(network: Network, seed: &Zeroizing<ml_dsa::Seed>) -> Self {
        Self {
            network,
            signing: SigningKey::from_seed(seed),
        }
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn id(&self) -> Digest {
        identity_id(self.network, &self.key())
    }

    pub(crate) fn key(&self) -> PublicKey {
        self.signing.verifying_key().encode().into()
    }

    pub(crate) fn sign(&self, context: &[u8], digest: &Digest) -> Result<SignatureBytes> {
        Ok(crypto::sign(&self.signing, context, digest)?)
    }
}

pub(crate) fn identity_id(network: Network, key: &PublicKey) -> Digest {
    crypto::hash(12, &[&network.id().to_be_bytes(), key])
}

fn provider() -> Arc<CryptoProvider> {
    #[expect(
        deprecated,
        reason = "the classical default group list is replaced below"
    )]
    let mut provider = rustls::crypto::ring::default_provider();
    provider.kx_groups = vec![SEC_P384_ML_KEM_1024];
    provider.cipher_suites = vec![rustls::crypto::ring::cipher_suite::TLS13_AES_256_GCM_SHA384];
    Arc::new(provider)
}

#[derive(Debug)]
struct ProvisionalCertificate(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for ProvisionalCertificate {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        // Only the subsequent exporter-bound ML-DSA proof establishes trust.
        if !chain.is_empty() || leaf.len() > 8192 {
            return Err(rustls::Error::General(
                "provisional certificate size".into(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 required".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        if signature.scheme != SignatureScheme::ECDSA_NISTP256_SHA256 {
            return Err(rustls::Error::General(
                "invalid provisional signature scheme".into(),
            ));
        }
        verify_tls13_signature(message, certificate, signature, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

fn tls_client() -> Result<ClientConfig> {
    let provider = provider();
    let verify = Arc::new(ProvisionalCertificate(
        provider.signature_verification_algorithms,
    ));
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verify)
        .with_no_client_auth();
    config.resumption = Resumption::disabled();
    config.enable_early_data = false;
    config.alpn_protocols = vec![ADDRESS_ALPN.to_vec(), ALPN.to_vec()];
    Ok(config)
}

pub struct Listener(Arc<ServerConfig>);

impl Listener {
    pub fn new() -> Result<Self> {
        let certificate = rcgen::generate_simple_self_signed(vec![NAME.to_owned()])?;
        let key =
            rustls::pki_types::PrivatePkcs8KeyDer::from(certificate.signing_key.serialize_der());
        let mut config = ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![certificate.cert.der().clone()], key.into())?;
        config.send_tls13_tickets = 0;
        config.max_early_data_size = 0;
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        config.alpn_protocols = vec![ADDRESS_ALPN.to_vec(), ALPN.to_vec()];
        Ok(Self(Arc::new(config)))
    }

    pub fn accept(
        &self,
        socket: TcpStream,
        identity: &Identity,
        authorize: impl FnOnce(Service, &Digest) -> bool,
    ) -> Result<Channel> {
        self.accept_metered(socket, identity, authorize, None)
    }

    pub(crate) fn accept_metered(
        &self,
        socket: TcpStream,
        identity: &Identity,
        authorize: impl FnOnce(Service, &Digest) -> bool,
        meter: Option<Meter>,
    ) -> Result<Channel> {
        let mut tls = Tls::establish(
            socket,
            ServerConnection::new(Arc::clone(&self.0))?.into(),
            meter,
            None,
        )?;
        let exporter = tls.exporter()?;
        let address_mode = tls.conn.alpn_protocol() == Some(ADDRESS_ALPN);
        let mut intro = [0; ADDRESS_INTRO_BYTES];
        let intro = &mut intro[..if address_mode {
            ADDRESS_INTRO_BYTES
        } else {
            INTRO_BYTES
        }];
        tls.read_exact(intro)?;
        let (network, body) = intro.split_at(4);
        if network != identity.network.id().to_be_bytes() {
            if address_mode {
                tls.write_all(&[1])?;
            }
            return Err("connection-network".into());
        }
        if address_mode && intro[INTRO_BYTES..] != genesis(identity.network) {
            tls.write_all(&[2])?;
            return Err("connection-genesis".into());
        }
        let service = Service::decode(body[0])?;
        let key: &PublicKey = body[1..1 + KEY_BYTES].try_into()?;
        let peer = identity_id(identity.network, key);
        let pin = &intro[INTRO_BYTES - 64..INTRO_BYTES];
        let first_contact = address_mode && pin == [0; 64];
        if (!first_contact && pin != identity.id()) || (first_contact && service == Service::Wallet)
        {
            if address_mode {
                tls.write_all(&[3])?;
            }
            return Err("connection-server-pin".into());
        }
        if !authorize(service, &peer) {
            if address_mode {
                tls.write_all(&[4])?;
            }
            return Err("connection-authorization".into());
        }
        if address_mode {
            tls.write_all(&[0])?;
        }
        let mut reply = [0; HELLO_BYTES];
        reply[..KEY_BYTES].copy_from_slice(&identity.key());
        fill_nonce(&mut reply[KEY_BYTES..])?;
        let digest = crypto::hash(13, &[exporter.as_ref(), intro, &reply]);
        let signature = identity.sign(RESPOND, &digest)?;
        tls.write_all(&reply)?;
        tls.write_all(&signature)?;
        let mut signature = [0; 4627];
        tls.read_exact(&mut signature)?;
        if !crypto::verify_in_context(INITIATE, key, &digest, &signature) {
            return Err("connection-client-proof".into());
        }
        tls.write_all(&[0x71])?;
        Ok(Channel { tls, service, peer })
    }
}

pub struct Connector(Arc<ClientConfig>);

impl Connector {
    pub fn new() -> Result<Self> {
        Ok(Self(Arc::new(tls_client()?)))
    }

    pub fn connect(
        &self,
        socket: TcpStream,
        service: Service,
        identity: &Identity,
        expected_peer: Digest,
    ) -> Result<Channel> {
        self.connect_metered(socket, service, identity, expected_peer, None)
    }

    pub(crate) fn connect_metered(
        &self,
        socket: TcpStream,
        service: Service,
        identity: &Identity,
        expected_peer: Digest,
        meter: Option<Meter>,
    ) -> Result<Channel> {
        self.connect_expected(socket, service, identity, Some(expected_peer), meter)
    }

    pub(crate) fn connect_expected(
        &self,
        socket: TcpStream,
        service: Service,
        identity: &Identity,
        expected_peer: Option<Digest>,
        meter: Option<Meter>,
    ) -> Result<Channel> {
        self.connect_cancellable(socket, service, identity, expected_peer, meter, None)
    }

    pub(crate) fn connect_cancellable(
        &self,
        socket: TcpStream,
        service: Service,
        identity: &Identity,
        expected_peer: Option<Digest>,
        meter: Option<Meter>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Channel> {
        if expected_peer.is_none() && service == Service::Wallet {
            return Err("connection-authorization".into());
        }
        let name = ServerName::try_from(NAME)?;
        let mut tls = Tls::establish(
            socket,
            ClientConnection::new(Arc::clone(&self.0), name)?.into(),
            meter,
            cancel,
        )?;
        let exporter = tls.exporter()?;
        let address_mode = tls.conn.alpn_protocol() == Some(ADDRESS_ALPN);
        if !address_mode && expected_peer.is_none() {
            return Err("connection-address-version".into());
        }
        let mut intro = [0; ADDRESS_INTRO_BYTES];
        intro[..4].copy_from_slice(&identity.network.id().to_be_bytes());
        intro[4] = service as u8;
        intro[5..5 + KEY_BYTES].copy_from_slice(&identity.key());
        fill_nonce(&mut intro[5 + KEY_BYTES..INTRO_BYTES - 64])?;
        intro[INTRO_BYTES - 64..INTRO_BYTES].copy_from_slice(&expected_peer.unwrap_or([0; 64]));
        let intro = if address_mode {
            intro[INTRO_BYTES..].copy_from_slice(&genesis(identity.network));
            &intro[..]
        } else {
            &intro[..INTRO_BYTES]
        };
        tls.write_all(intro)?;
        if address_mode {
            let mut status = [0];
            tls.read_exact(&mut status)?;
            match status[0] {
                0 => {}
                1 => return Err("connection-network".into()),
                2 => return Err("connection-genesis".into()),
                3 => return Err("connection-server-pin".into()),
                4 => return Err("connection-service-unavailable".into()),
                _ => return Err("connection-protocol-status".into()),
            }
        }
        let mut reply = [0; HELLO_BYTES];
        tls.read_exact(&mut reply)?;
        let key: &PublicKey = reply[..KEY_BYTES].try_into()?;
        let peer = identity_id(identity.network, key);
        if expected_peer.is_some_and(|expected| peer != expected) {
            return Err("connection-server-pin".into());
        }
        let digest = crypto::hash(13, &[exporter.as_ref(), intro, &reply]);
        let mut signature = [0; 4627];
        tls.read_exact(&mut signature)?;
        if !crypto::verify_in_context(RESPOND, key, &digest, &signature) {
            return Err("connection-server-proof".into());
        }
        tls.write_all(&identity.sign(INITIATE, &digest)?)?;
        let mut accepted = [0; 1];
        tls.read_exact(&mut accepted)?;
        if accepted != [0x71] {
            return Err("connection-client-authorization".into());
        }
        Ok(Channel { tls, service, peer })
    }
}

fn genesis(network: Network) -> Digest {
    crate::ledger::Block::genesis(network).header.id()
}

fn fill_nonce(out: &mut [u8]) -> Result<()> {
    getrandom::getrandom(out).map_err(|_| "os-entropy".into())
}

pub struct Channel {
    tls: Tls,
    service: Service,
    peer: Digest,
}

impl Channel {
    pub fn service(&self) -> Service {
        self.service
    }
    pub fn peer(&self) -> &Digest {
        &self.peer
    }

    pub(crate) fn peer_path(&self) -> io::Result<crate::discovery::Path> {
        let stream = &self.tls.socket.stream;
        Ok(crate::discovery::Path {
            local: stream.local_addr()?.ip().to_canonical(),
            remote: stream.peer_addr()?.ip().to_canonical(),
        })
    }

    pub fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.transfer(|tls| {
            checked_frame_length(bytes.len())?;
            tls.write_all(&(bytes.len() as u32).to_be_bytes())?;
            tls.write_all(bytes)
        })
    }

    pub fn receive(&mut self) -> io::Result<Vec<u8>> {
        self.transfer(|tls| tls.read_frame(Duration::ZERO, None))
    }

    pub(crate) fn receive_block_result(&mut self) -> io::Result<Vec<u8>> {
        self.transfer(|tls| tls.read_frame(BLOCK_RESULT_START, None))
    }

    pub(crate) fn receive_request(&mut self, stop: &AtomicBool) -> io::Result<Vec<u8>> {
        self.transfer(|tls| tls.read_frame(REQUEST_IDLE, Some(stop)))
    }

    fn transfer<T>(&mut self, action: impl FnOnce(&mut Tls) -> io::Result<T>) -> io::Result<T> {
        self.tls.socket.reset(FRAME_TIME, FRAME_WIRE_BYTES);
        action(&mut self.tls).inspect_err(|_| {
            let _ = self.tls.socket.stream.shutdown(Shutdown::Both);
        })
    }
}

fn checked_frame_length(length: usize) -> io::Result<()> {
    if (1..=MAX_FRAME).contains(&length) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "connection-frame-length",
        ))
    }
}

struct Tls {
    conn: Connection,
    socket: BudgetSocket,
}

impl Tls {
    fn establish(
        stream: TcpStream,
        mut conn: Connection,
        meter: Option<Meter>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let mut socket = BudgetSocket::new(stream, meter);
        socket.cancel = cancel;
        conn.set_buffer_limit(Some(64 * 1024));
        while conn.is_handshaking() {
            conn.complete_io(&mut socket)?;
        }
        if conn.protocol_version() != Some(rustls::ProtocolVersion::TLSv1_3)
            || !matches!(conn.alpn_protocol(), Some(ALPN | ADDRESS_ALPN))
            || conn
                .negotiated_key_exchange_group()
                .map(|kind| u16::from(kind.name()))
                != Some(GROUP)
            || conn.negotiated_cipher_suite().map(|suite| suite.suite())
                != Some(rustls::CipherSuite::TLS13_AES_256_GCM_SHA384)
            || conn.handshake_kind() == Some(rustls::HandshakeKind::Resumed)
        {
            return Err("connection-tls-policy".into());
        }
        Ok(Self { conn, socket })
    }

    fn exporter(&self) -> Result<Zeroizing<Digest>> {
        let mut out = Zeroizing::new([0; 64]);
        self.conn.export_keying_material(
            out.as_mut_slice(),
            EXPORTER,
            self.conn
                .alpn_protocol()
                .filter(|version| *version == ADDRESS_ALPN)
                .or(Some(&[])),
        )?;
        Ok(out)
    }

    fn read_frame(
        &mut self,
        start_wait: Duration,
        stop: Option<&AtomicBool>,
    ) -> io::Result<Vec<u8>> {
        let mut length = [0; 4];
        if !start_wait.is_zero() {
            match self.conn.reader().read(&mut length[..1]) {
                Ok(1) => self.read_exact(&mut length[1..])?,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    // Service processing and idle time precede the wire budget.
                    self.socket.wait_for_frame(start_wait, stop)?;
                    self.socket.reset(FRAME_TIME, FRAME_WIRE_BYTES);
                    self.read_exact(&mut length)?;
                }
                Ok(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Err(error) => return Err(error),
            }
        } else {
            self.read_exact(&mut length)?;
        }
        let length = u32::from_be_bytes(length) as usize;
        checked_frame_length(length)?;
        let mut bytes = vec![0; length];
        self.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl Read for Tls {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.conn.reader().read(buffer) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if self.conn.complete_io(&mut self.socket)? == (0, 0) {
                        return Ok(0);
                    }
                }
                result => return result,
            }
        }
    }
}

impl Write for Tls {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let written = self.conn.writer().write(buffer)?;
        self.flush()?;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        while self.conn.wants_write() {
            if self.conn.write_tls(&mut self.socket)? == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        self.socket.flush()
    }
}

struct BudgetSocket {
    stream: TcpStream,
    deadline: Instant,
    read: usize,
    write: usize,
    meter: Option<Meter>,
    cancel: Option<Arc<AtomicBool>>,
}

impl BudgetSocket {
    fn new(stream: TcpStream, meter: Option<Meter>) -> Self {
        Self {
            stream,
            deadline: Instant::now() + HANDSHAKE_TIME,
            read: HANDSHAKE_BYTES,
            write: HANDSHAKE_BYTES,
            meter,
            cancel: None,
        }
    }

    fn reset(&mut self, duration: Duration, limit: usize) {
        self.deadline = Instant::now() + duration;
        self.read = limit;
        self.write = limit;
    }

    fn timeout(&self, remaining: usize) -> io::Result<Duration> {
        if remaining == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "connection-wire-budget",
            ));
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "connection-deadline"))
    }

    fn wait_for_frame(&self, start_wait: Duration, stop: Option<&AtomicBool>) -> io::Result<()> {
        let deadline = Instant::now() + start_wait;
        let mut pending = [0];
        while !stop.is_some_and(|stop| stop.load(Ordering::Relaxed))
            && !self
                .cancel
                .as_ref()
                .is_some_and(|stop| stop.load(Ordering::Relaxed))
        {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream
                .set_read_timeout(Some(remaining.min(IDLE_CANCEL_POLL)))?;
            match self.stream.peek(&mut pending) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => return Ok(()),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::ConnectionAborted.into())
    }

    fn poll_io(
        &self,
        remaining: usize,
        mut io: impl FnMut(&TcpStream, Duration) -> io::Result<usize>,
    ) -> io::Result<usize> {
        loop {
            if self
                .cancel
                .as_ref()
                .is_some_and(|stop| stop.load(Ordering::Relaxed))
            {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let timeout = self.timeout(remaining)?;
            let timeout = if self.cancel.is_some() {
                timeout.min(IDLE_CANCEL_POLL)
            } else {
                timeout
            };
            match io(&self.stream, timeout) {
                Err(error)
                    if self.cancel.is_some()
                        && matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                {
                    continue;
                }
                outcome => return outcome,
            }
        }
    }
}

impl Read for BudgetSocket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = buffer.len().min(self.read);
        let got = self.poll_io(self.read, |mut stream, timeout| {
            stream.set_read_timeout(Some(timeout))?;
            stream.read(&mut buffer[..length])
        })?;
        self.read -= got;
        if let Some(meter) = &self.meter {
            meter.read(got);
        }
        Ok(got)
    }
}

impl Write for BudgetSocket {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let length = buffer.len().min(self.write);
        let written = self.poll_io(self.write, |mut stream, timeout| {
            stream.set_write_timeout(Some(timeout))?;
            stream.write(&buffer[..length])
        })?;
        self.write -= written;
        if let Some(meter) = &self.meter {
            meter.write(written);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

#[cfg(test)]
mod accounting_tests {
    use super::*;
    use crate::traffic::{Bytes, Sampler, Traffic};
    use std::net::TcpListener;

    #[test]
    fn legacy_listener_still_requires_an_expected_identity() {
        for pinned in [true, false] {
            let socket = TcpListener::bind("[::1]:0").unwrap();
            let address = socket.local_addr().unwrap();
            let identity = Identity::generate(Network::Regtest).unwrap();
            let client = Identity::generate(Network::Regtest).unwrap();
            let expected = pinned.then(|| identity.id());
            std::thread::scope(|scope| {
                let server = scope.spawn(move || {
                    let mut listener = Listener::new().unwrap();
                    Arc::get_mut(&mut listener.0).unwrap().alpn_protocols = vec![ALPN.to_vec()];
                    listener.accept(socket.accept().unwrap().0, &identity, |role, _| {
                        role == Service::Peer
                    })
                });
                let result = Connector::new().unwrap().connect_expected(
                    TcpStream::connect(address).unwrap(),
                    Service::Peer,
                    &client,
                    expected,
                    None,
                );
                if pinned {
                    assert_eq!(result.unwrap().peer(), &expected.unwrap());
                    assert!(server.join().unwrap().is_ok());
                } else {
                    assert_eq!(
                        result.err().unwrap().to_string(),
                        "connection-address-version"
                    );
                    assert!(server.join().unwrap().is_err());
                }
            });
        }
    }

    #[test]
    fn wire_meter_counts_partial_io_at_the_socket_boundary() -> io::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = listener.local_addr()?;
        let mut remote = TcpStream::connect(endpoint)?;
        remote.set_read_timeout(Some(Duration::from_secs(2)))?;
        let traffic = Traffic::default();
        let mut socket =
            BudgetSocket::new(listener.accept()?.0, Some(traffic.meter(Some(endpoint))));
        socket.reset(Duration::from_secs(2), 4);
        remote.write_all(b"seventh")?;
        let mut incoming = [0; 4];
        socket.read_exact(&mut incoming)?;
        assert_eq!(&incoming, b"seve");
        assert!(socket.read(&mut incoming).is_err());
        assert_eq!(socket.write(b"partial")?, 4);
        assert!(socket.write(b"failed").is_err());
        let mut seen = [0; 4];
        remote.read_exact(&mut seen)?;
        assert_eq!(&seen, b"part");
        assert_eq!(
            Sampler::default().sample(&traffic).aggregate.total,
            Bytes {
                downloaded: 4,
                uploaded: 4
            }
        );
        socket.reset(Duration::from_secs(2), 3);
        let mut rest = [0; 3];
        socket.read_exact(&mut rest)?;
        assert_eq!(&rest, b"nth");
        assert_eq!(
            Sampler::default().sample(&traffic).aggregate.total,
            Bytes {
                downloaded: 7,
                uploaded: 4
            }
        );
        Ok(())
    }
}
