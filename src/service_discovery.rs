//! Signed capability advertisements. Authentication conveys no consensus authority.

use std::{
    collections::{BTreeSet, VecDeque},
    net::SocketAddr,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    Network, Reader, RunResult, crypto, discovery,
    node::{Client, Peer, PublicServices},
    traffic::Traffic,
    transport::{Identity, Service, identity_id},
};

const CONTEXT: &[u8] = b"CAIRN/service-discovery/1";
const VERSION: u8 = 1;
const PREFIX: usize = 1 + 4 + 1 + 8 + 8 + 19 + 2592;
const VALIDITY: u64 = 30 * 60;
pub(crate) const RECORD_BYTES: usize = PREFIX + 4627;
pub(crate) const MAX_RECORDS: u8 = 32;
pub const MAX_CONNECTIONS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct ServiceRecord {
    pub peer: Peer,
    pub services: PublicServices,
    pub issued: u64,
    pub expires: u64,
}

/// Explore bounded signed offers from configured trust anchors. With discovery
/// disabled the resolver contacts only the explicitly configured endpoints.
pub fn connect(
    network: Network,
    configured: &[Peer],
    service: Service,
    discover: bool,
    stop: &AtomicBool,
) -> RunResult<Vec<(Peer, Client)>> {
    connect_metered(network, configured, service, discover, stop, None)
}

pub(crate) fn connect_metered(
    network: Network,
    configured: &[Peer],
    service: Service,
    discover: bool,
    stop: &AtomicBool,
    traffic: Option<&Traffic>,
) -> RunResult<Vec<(Peer, Client)>> {
    connect_pinned(
        network, configured, configured, service, discover, stop, traffic,
    )
}

pub(crate) fn connect_pinned(
    network: Network,
    configured: &[Peer],
    pins: &[Peer],
    service: Service,
    discover: bool,
    stop: &AtomicBool,
    traffic: Option<&Traffic>,
) -> RunResult<Vec<(Peer, Client)>> {
    if configured.is_empty()
        || configured.len() > MAX_CONNECTIONS
        || configured.iter().any(|peer| peer.network != network)
    {
        return Err("service-seed-count-or-network".into());
    }
    let mut pending: VecDeque<_> = configured.iter().map(|peer| (*peer, false)).collect();
    let mut seen = BTreeSet::new();
    let mut groups = BTreeSet::new();
    let mut sessions = Vec::new();
    let mut failure = None;
    for _ in 0..12 {
        if stop.load(Ordering::Relaxed) {
            return Err("connection-cancelled".into());
        }
        let Some((peer, learned)) = pending.pop_front() else {
            break;
        };
        let group = discovery::address_group(peer.endpoint.ip());
        if !seen.insert(peer.id)
            || (learned && network != Network::Regtest && groups.contains(&group))
        {
            continue;
        }
        match Client::connect_public_metered(peer, service, traffic) {
            Ok(mut client) => {
                if discover && let Ok(records) = client.discovered_services(crate::now()) {
                    pending.extend(records.into_iter().filter_map(|record| {
                        let offered = match service {
                            Service::WalletSync => record.services.wallet_sync,
                            Service::Mining => record.services.mining,
                            _ => false,
                        };
                        (offered
                            && !pins.iter().any(|pin| {
                                pin.endpoint == record.peer.endpoint && pin.id != record.peer.id
                            }))
                        .then_some((record.peer, true))
                    }));
                }
                groups.insert(group);
                sessions.push((peer, client));
                if sessions.len() == MAX_CONNECTIONS {
                    break;
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    if sessions.is_empty() {
        return Err(failure.unwrap_or_else(|| "no-service-available".into()));
    }
    Ok(sessions)
}

pub(crate) fn advertise(
    identity: &Identity,
    endpoint: SocketAddr,
    services: PublicServices,
    clock: u64,
) -> RunResult<Vec<u8>> {
    let flags = u8::from(services.wallet_sync) | (u8::from(services.mining) << 1);
    let network = identity.network();
    if flags == 0 || !discovery::permitted(network, endpoint) {
        return Err("service-advertisement-endpoint".into());
    }
    let expiry = clock.checked_add(VALIDITY).ok_or("advertisement-clock")?;
    let mut bytes = Vec::with_capacity(RECORD_BYTES);
    bytes.push(VERSION);
    bytes.extend_from_slice(&network.id().to_be_bytes());
    bytes.push(flags);
    bytes.extend_from_slice(&clock.to_be_bytes());
    bytes.extend_from_slice(&expiry.to_be_bytes());
    discovery::encode_endpoint(endpoint, &mut bytes);
    bytes.extend_from_slice(&identity.key());
    let digest = crypto::hash(28, &[&bytes]);
    bytes.extend_from_slice(&identity.sign(CONTEXT, &digest)?);
    Ok(bytes)
}

pub(crate) fn verify(network: Network, bytes: &[u8], clock: u64) -> RunResult<ServiceRecord> {
    let (record, key, signature) = fields(network, bytes, clock)?;
    let digest = crypto::hash(28, &[&bytes[..PREFIX]]);
    if !crypto::verify_in_context(CONTEXT, &key, &digest, &signature) {
        return Err("service-advertisement-signature".into());
    }
    Ok(record)
}

pub(crate) fn fields(
    network: Network,
    bytes: &[u8],
    clock: u64,
) -> RunResult<(ServiceRecord, crypto::PublicKey, crypto::SignatureBytes)> {
    if bytes.len() != RECORD_BYTES {
        return Err("service-advertisement-length".into());
    }
    let mut reader = Reader(bytes);
    if reader.fixed::<1>()? != [VERSION] || u32::from_be_bytes(reader.fixed()?) != network.id() {
        return Err("service-advertisement-version-or-network".into());
    }
    let [flags] = reader.fixed()?;
    let issued = u64::from_be_bytes(reader.fixed()?);
    let expires = u64::from_be_bytes(reader.fixed()?);
    let endpoint = discovery::decode_endpoint(&mut reader)?;
    if !matches!(flags, 1..=3)
        || issued > clock.saturating_add(120)
        || expires <= clock
        || issued.checked_add(VALIDITY) != Some(expires)
        || !discovery::permitted(network, endpoint)
    {
        return Err("service-advertisement-fields".into());
    }
    let key = reader.fixed()?;
    let signature = reader.fixed()?;
    reader.end()?;
    let peer = Peer {
        network,
        endpoint,
        id: identity_id(network, &key),
    };
    let services = PublicServices {
        wallet_sync: flags & 1 != 0,
        mining: flags & 2 != 0,
    };
    Ok((
        ServiceRecord {
            peer,
            services,
            issued,
            expires,
        },
        key,
        signature,
    ))
}
