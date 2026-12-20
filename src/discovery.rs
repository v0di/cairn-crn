use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

use crate::{
    Network, Reader,
    crypto::{self, PublicKey, SignatureBytes},
    node::Peer,
    transport::{Identity, Result, identity_id},
};

const CONTEXT: &[u8] = b"CAIRN/PQ/1/announcement";
const LIFETIME: u64 = 3600;
const PREFIX: usize = 4 + 8 + 1 + 16 + 2;
pub(crate) const RECORD_BYTES: usize = PREFIX + 2592 + 4627;
pub(crate) const MAX_RECORDS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scope {
    Global,
    Loopback,
    PrivateV4([u8; 3]),
    SharedV4,
    PrivateV6([u8; 8]),
}

#[derive(Clone, Copy)]
pub(crate) struct Path {
    pub local: IpAddr,
    pub remote: IpAddr,
}

impl Path {
    pub(crate) fn carries(self, network: Network, endpoint: SocketAddr) -> bool {
        match scope(network, endpoint) {
            Some(Scope::Global) => true,
            Some(local) => {
                ip_scope(network, self.local) == Some(local)
                    && ip_scope(network, self.remote) == Some(local)
            }
            None => false,
        }
    }
}

pub(crate) struct Announcement {
    pub peer: Peer,
    pub expires: u64,
}

pub(crate) fn announce(identity: &Identity, address: SocketAddr, now: u64) -> Result<Vec<u8>> {
    let network = identity.network();
    if scope(network, address).is_none() {
        return Err("peer-announcement-address".into());
    }
    let expires = now.checked_add(LIFETIME).ok_or("peer-announcement-time")?;
    let mut message = Vec::with_capacity(RECORD_BYTES);
    message.extend_from_slice(&network.id().to_be_bytes());
    message.extend_from_slice(&expires.to_be_bytes());
    encode_endpoint(address, &mut message);
    let key = identity.key();
    message.extend_from_slice(&key);
    let commitment = crypto::hash(15, &[&message]);
    message.extend_from_slice(&identity.sign(CONTEXT, &commitment)?);
    Ok(message)
}

pub(crate) fn verify(network: Network, bytes: &[u8], now: u64) -> Result<Announcement> {
    let (announcement, key, signature) = decode(network, bytes, now)?;
    let commitment = crypto::hash(15, &[&bytes[..PREFIX + 2592]]);
    if !crypto::verify_in_context(CONTEXT, &key, &commitment, &signature) {
        return Err("peer-announcement-proof".into());
    }
    Ok(announcement)
}

pub(crate) fn fields(network: Network, bytes: &[u8], now: u64) -> Result<Announcement> {
    Ok(decode(network, bytes, now)?.0)
}

fn decode(
    network: Network,
    bytes: &[u8],
    now: u64,
) -> Result<(Announcement, PublicKey, SignatureBytes)> {
    if bytes.len() != RECORD_BYTES {
        return Err("peer-announcement-length".into());
    }
    let mut reader = Reader(bytes);
    if u32::from_be_bytes(reader.fixed()?) != network.id() {
        return Err("peer-announcement-network".into());
    }
    let expires = u64::from_be_bytes(reader.fixed()?);
    if expires <= now || expires > now.saturating_add(LIFETIME + 120) {
        return Err("peer-announcement-expired".into());
    }
    let endpoint = decode_endpoint(&mut reader)?;
    if scope(network, endpoint).is_none() {
        return Err("peer-announcement-address".into());
    }
    let key = reader.fixed()?;
    let signature = reader.fixed()?;
    reader.end()?;
    let peer = Peer {
        network,
        endpoint,
        id: identity_id(network, &key),
    };
    Ok((Announcement { peer, expires }, key, signature))
}

pub(crate) fn encode_endpoint(address: SocketAddr, out: &mut Vec<u8>) {
    match address.ip() {
        IpAddr::V4(ip) => {
            out.push(4);
            out.extend_from_slice(&ip.octets());
            out.extend_from_slice(&[0; 12]);
        }
        IpAddr::V6(ip) => {
            out.push(6);
            out.extend_from_slice(&ip.octets());
        }
    }
    out.extend_from_slice(&address.port().to_be_bytes());
}

pub(crate) fn decode_endpoint(reader: &mut Reader<'_>) -> Result<SocketAddr> {
    let [family] = reader.fixed()?;
    let address: [u8; 16] = reader.fixed()?;
    let ip = match family {
        4 if address[4..] == [0; 12] => IpAddr::V4(Ipv4Addr::new(
            address[0], address[1], address[2], address[3],
        )),
        6 => IpAddr::V6(Ipv6Addr::from(address)),
        _ => return Err("peer-announcement-ip-encoding".into()),
    };
    Ok(SocketAddr::new(ip, u16::from_be_bytes(reader.fixed()?)))
}

pub(crate) fn permitted(network: Network, address: SocketAddr) -> bool {
    // Wallet and miner service offers retain their public-only address policy.
    scope(network, address)
        == Some(if network == Network::Regtest {
            Scope::Loopback
        } else {
            Scope::Global
        })
}

pub(crate) fn scope(network: Network, address: SocketAddr) -> Option<Scope> {
    if address.port() == 0
        || matches!(address, SocketAddr::V6(v6) if v6.scope_id() != 0 || v6.flowinfo() != 0 || v6.ip().to_ipv4_mapped().is_some())
    {
        return None;
    }
    ip_scope(network, address.ip())
}

fn ip_scope(network: Network, ip: IpAddr) -> Option<Scope> {
    if ip.is_loopback() {
        return Some(Scope::Loopback);
    }
    if network == Network::Regtest {
        return None;
    }
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, third, last] = ip.octets();
            if ip.is_private() {
                return (!matches!(last, 0 | 255))
                    .then_some(Scope::PrivateV4([first, second, third]));
            }
            if first == 100 && (64..=127).contains(&second) {
                return Some(Scope::SharedV4);
            }
            (!(first == 0
                || first >= 224
                || ip.is_link_local()
                || ip.is_documentation()
                || (first == 198 && (18..=19).contains(&second))
                || (first == 192 && second == 0 && third == 0)))
                .then_some(Scope::Global)
        }
        IpAddr::V6(ip) => {
            if ip.is_unique_local() {
                return Some(Scope::PrivateV6(
                    ip.octets()[..8].try_into().expect("IPv6 prefix"),
                ));
            }
            let [first, second, ..] = ip.segments();
            (first & 0xe000 == 0x2000
                && first != 0x2002
                && (first != 0x2001 || (second > 0x01ff && second != 0x0db8)))
                .then_some(Scope::Global)
        }
    }
}

pub(crate) fn reachable_scope(network: Network, endpoint: SocketAddr) -> bool {
    match scope(network, endpoint) {
        Some(Scope::Global | Scope::Loopback) => true,
        Some(expected) => {
            // UDP connect selects a source address without sending a datagram.
            let bind = if endpoint.is_ipv4() {
                "0.0.0.0:0"
            } else {
                "[::]:0"
            };
            UdpSocket::bind(bind)
                .and_then(|socket| {
                    socket.connect(endpoint)?;
                    socket.local_addr()
                })
                .is_ok_and(|local| ip_scope(network, local.ip()) == Some(expected))
        }
        None => false,
    }
}

pub(crate) fn address_group(ip: IpAddr) -> [u8; 7] {
    let mut group = [0; 7];
    match ip {
        IpAddr::V4(ip) => {
            group[0] = 4;
            group[1..4].copy_from_slice(&ip.octets()[..3]);
        }
        IpAddr::V6(ip) => {
            group[0] = 6;
            group[1..].copy_from_slice(&ip.octets()[..6]);
        }
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_referrals_stay_on_the_authenticated_connection_scope() {
        let network = Network::Testnet;
        let accepts = |local: &str, remote: &str, address: &str| {
            Path {
                local: local.parse().unwrap(),
                remote: remote.parse().unwrap(),
            }
            .carries(network, address.parse().unwrap())
        };
        assert!(accepts("192.168.10.2", "192.168.10.3", "192.168.10.4:4000"));
        assert!(!accepts(
            "192.168.10.2",
            "192.168.10.3",
            "192.168.11.4:4000"
        ));
        assert!(!accepts("192.168.10.2", "192.0.2.1", "192.168.10.4:4000"));
        assert!(!accepts(
            "192.168.11.2",
            "192.168.10.3",
            "192.168.10.4:4000"
        ));
        assert!(accepts("100.80.10.2", "100.100.20.3", "100.90.32.4:4000"));
        assert!(!accepts("192.168.10.2", "100.100.20.3", "100.90.32.4:4000"));
        assert!(accepts(
            "fd00:1:2:3::1",
            "fd00:1:2:3::2",
            "[fd00:1:2:3::3]:4000"
        ));
        assert!(!accepts(
            "fd00:1:2:3::1",
            "fd00:1:2:4::2",
            "[fd00:1:2:3::3]:4000"
        ));
        assert!(accepts("127.0.0.1", "::1", "127.0.0.1:4000"));
        assert!(!accepts("127.0.0.1", "192.0.2.1", "127.0.0.1:4000"));
        for address in [
            "0.0.0.0:4000",
            "127.0.0.1:0",
            "169.254.1.1:4000",
            "[fe80::1]:4000",
        ] {
            assert_eq!(scope(network, address.parse().unwrap()), None);
        }
        let private = "192.168.10.4:4000".parse().unwrap();
        assert!(!permitted(network, private));
        assert_eq!(scope(Network::Regtest, private), None);
    }
}
