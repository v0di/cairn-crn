//! Signed capability advertisements. Authentication conveys no consensus authority.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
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
pub const DEFAULT_DISCOVERY: bool = true;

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
    Resolver::new(network, service).resolve(configured, configured, discover, stop, None)
}

/// Session-local signed referrals let clients continue after a bootstrap drops.
/// They never become first-contact pins or cross the selected chain or service.
pub(crate) struct Resolver {
    network: Network,
    service: Service,
    offers: BTreeMap<Peer, ServiceRecord>,
    remembered: BTreeSet<Peer>,
    next_fallback: usize,
}

impl Resolver {
    pub(crate) fn new(network: Network, service: Service) -> Self {
        Self {
            network,
            service,
            offers: BTreeMap::new(),
            remembered: BTreeSet::new(),
            next_fallback: 0,
        }
    }

    pub(crate) fn restore_mining(&mut self, peers: BTreeSet<Peer>) {
        self.remembered = peers;
        self.next_fallback = 0;
    }

    pub(crate) fn retained(&self) -> &BTreeSet<Peer> {
        &self.remembered
    }

    fn queue_fallbacks(&mut self, pending: &mut VecDeque<(Peer, bool)>) {
        let count = self.remembered.len();
        if count == 0 {
            return;
        }
        let offset = self.next_fallback % count;
        pending.extend(
            self.remembered
                .iter()
                .cycle()
                .skip(offset)
                .take(count)
                .map(|peer| (*peer, true)),
        );
        // Even with four configured nodes, the next round reaches a fresh group.
        self.next_fallback = (offset + 12 - MAX_CONNECTIONS) % count;
    }

    pub(crate) fn retain_mining(&mut self, peer: Peer, pins: &[Peer]) -> bool {
        self.service == Service::Mining
            && self.allowed(peer, pins)
            && !pins.contains(&peer)
            && self.offers.contains_key(&peer)
            && self.remembered.len() < usize::from(MAX_RECORDS)
            && !self
                .remembered
                .iter()
                .any(|p| p.endpoint == peer.endpoint || p.id == peer.id)
            && self.remembered.insert(peer)
    }

    pub(crate) fn resolve(
        &mut self,
        configured: &[Peer],
        pins: &[Peer],
        discover: bool,
        stop: &AtomicBool,
        traffic: Option<&Traffic>,
    ) -> RunResult<Vec<(Peer, Client)>> {
        let mut sessions = Vec::new();
        self.extend(&mut sessions, configured, pins, discover, stop, traffic)?;
        Ok(sessions)
    }

    pub(crate) fn extend(
        &mut self,
        sessions: &mut Vec<(Peer, Client)>,
        configured: &[Peer],
        pins: &[Peer],
        discover: bool,
        stop: &AtomicBool,
        traffic: Option<&Traffic>,
    ) -> RunResult<()> {
        if configured.is_empty()
            || configured.len() > MAX_CONNECTIONS
            || configured.iter().any(|peer| peer.network != self.network)
        {
            return Err("service-seed-count-or-network".into());
        }
        let now = crate::now();
        self.offers.retain(|_, offer| offer.expires > now);
        if discover {
            for (_, client) in sessions.iter_mut() {
                if stop.load(Ordering::Relaxed) {
                    return Err("connection-cancelled".into());
                }
                if let Ok(records) = client.discovered_services(crate::now()) {
                    for record in records {
                        self.remember(record, pins);
                    }
                }
            }
        }
        let mut pending: VecDeque<_> = configured.iter().map(|peer| (*peer, false)).collect();
        if discover {
            self.queue_fallbacks(&mut pending);
            pending.extend(self.offers.keys().map(|peer| (*peer, true)));
        }
        let mut attempted = BTreeSet::new();
        let mut groups: BTreeSet<_> = sessions
            .iter()
            .map(|(peer, _)| discovery::address_group(peer.endpoint.ip()))
            .collect();
        let mut failure = None;
        let mut attempts = 0;
        while let Some((peer, learned)) = pending.pop_front() {
            if stop.load(Ordering::Relaxed) {
                return Err("connection-cancelled".into());
            }
            if attempts == 12 || sessions.len() == MAX_CONNECTIONS {
                break;
            }
            let group = discovery::address_group(peer.endpoint.ip());
            if !attempted.insert(peer)
                || sessions
                    .iter()
                    .any(|(active, _)| active.id == peer.id || active.endpoint == peer.endpoint)
                || (learned
                    && (!self.allowed(peer, pins)
                        || (!self.remembered.contains(&peer)
                            && self
                                .offers
                                .get(&peer)
                                .is_none_or(|offer| offer.expires <= crate::now()))
                        || self
                            .remembered
                            .iter()
                            .any(|saved| saved.endpoint == peer.endpoint && saved.id != peer.id)
                        || (discovery::scope(self.network, peer.endpoint)
                            == Some(discovery::Scope::Global)
                            && groups.contains(&group))
                        || !discovery::reachable_scope(self.network, peer.endpoint)))
            {
                continue;
            }
            attempts += 1;
            match Client::connect_public_metered(peer, self.service, traffic) {
                Ok(mut client) => {
                    if discover && let Ok(records) = client.discovered_services(crate::now()) {
                        for record in records {
                            if self.remember(record, pins) {
                                pending.push_back((record.peer, true));
                            }
                        }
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
        Ok(())
    }

    fn allowed(&self, peer: Peer, pins: &[Peer]) -> bool {
        peer.network == self.network
            && !pins
                .iter()
                .any(|pin| pin.endpoint == peer.endpoint && pin.id != peer.id)
    }

    fn remember(&mut self, record: ServiceRecord, pins: &[Peer]) -> bool {
        let offered = match self.service {
            Service::WalletSync => record.services.wallet_sync,
            Service::Mining => record.services.mining,
            _ => false,
        };
        if !offered
            || !self.allowed(record.peer, pins)
            || record.expires <= crate::now()
            || self
                .remembered
                .iter()
                .any(|saved| saved.endpoint == record.peer.endpoint && saved.id != record.peer.id)
        {
            return false;
        }
        if let Some(stored) = self.offers.get_mut(&record.peer) {
            if record.issued > stored.issued {
                *stored = record;
            }
        } else if self.offers.len() < usize::from(MAX_RECORDS) {
            self.offers.insert(record.peer, record);
        } else {
            return false;
        }
        true
    }
}
pub(crate) fn advertise(
    identity: &Identity,
    endpoint: SocketAddr,
    services: PublicServices,
    clock: u64,
) -> RunResult<Vec<u8>> {
    let flags = u8::from(services.wallet_sync) | (u8::from(services.mining) << 1);
    let network = identity.network();
    if flags == 0 || discovery::scope(network, endpoint).is_none() {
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
        || discovery::scope(network, endpoint).is_none()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembered_endpoints_beyond_the_first_attempt_budget_get_a_turn() {
        let network = Network::Regtest;
        let mut resolver = Resolver::new(network, Service::Mining);
        resolver.restore_mining(
            (1..=32)
                .map(|i| Peer {
                    network,
                    endpoint: std::net::SocketAddr::from(([127, 0, 0, 1], 40000 + u16::from(i))),
                    id: [i; 64],
                })
                .collect(),
        );
        let mut attempted = BTreeSet::new();
        for _ in 0..4 {
            let mut pending = VecDeque::new();
            resolver.queue_fallbacks(&mut pending);
            attempted.extend(pending.into_iter().take(8).map(|(peer, _)| peer));
        }
        assert_eq!(attempted, resolver.remembered);
    }

    #[test]
    fn learned_offers_cannot_override_pins_or_survive_expiry() {
        let clock = crate::now();
        let chain = Network::Testnet;
        let key = Identity::generate(chain).unwrap();
        let endpoint = "192.168.10.2:41000".parse().unwrap();
        let raw = advertise(
            &key,
            endpoint,
            PublicServices {
                wallet_sync: false,
                mining: true,
            },
            clock,
        )
        .unwrap();
        let record = verify(chain, &raw, clock).unwrap();
        assert!(verify(Network::Mainnet, &raw, clock).is_err());
        assert!(verify(chain, &raw, clock + VALIDITY).is_err());
        let mut miner = Resolver::new(chain, Service::Mining);
        let mut wallet = Resolver::new(chain, Service::WalletSync);
        let pinned = Peer {
            id: [3; 64],
            ..record.peer
        };
        assert!(!miner.remember(record, &[pinned]));
        assert!(!wallet.remember(record, &[]));
        assert!(!miner.remember(
            ServiceRecord {
                expires: clock,
                ..record
            },
            &[]
        ));
        assert!(miner.remember(record, &[record.peer]));
        assert_eq!(miner.offers.len(), 1);
        assert!(!miner.retain_mining(record.peer, &[pinned]));
        assert!(miner.retain_mining(record.peer, &[]));
        assert!(!miner.remember(
            ServiceRecord {
                peer: pinned,
                ..record
            },
            &[]
        ));
        assert!(!miner.retain_mining(record.peer, &[]));
    }
}
