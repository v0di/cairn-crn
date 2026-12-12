use std::net::SocketAddr;

use cairn::{Network, RunResult, address_connection, node::Peer};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Record {
    Address {
        endpoint: SocketAddr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fingerprint: Option<String>,
    },
    Legacy(String),
}

impl From<Peer> for Record {
    fn from(peer: Peer) -> Self {
        Self::Address {
            endpoint: peer.endpoint,
            fingerprint: (peer.id != [0; 64]).then(|| hex::encode(peer.id)),
        }
    }
}

impl Record {
    pub fn peer(&self, network: Network) -> RunResult<Peer> {
        match self {
            Self::Address {
                endpoint,
                fingerprint,
            } => {
                let mut peer = address_connection::target(network, &endpoint.to_string())?;
                if let Some(pin) = fingerprint {
                    hex::decode_to_slice(pin, &mut peer.id)?;
                    if peer.id == [0; 64] {
                        return Err("connection-trust-record".into());
                    }
                }
                Ok(peer)
            }
            Self::Legacy(value) => address_connection::target(network, value),
        }
    }
}

pub fn candidate(network: Network, address: &str, saved: &[Peer]) -> RunResult<Peer> {
    let mut peer = address_connection::target(network, address)?;
    if let Some(pinned) = saved.iter().find(|known| {
        known.network == network && known.endpoint == peer.endpoint && known.id != [0; 64]
    }) {
        if peer.id != [0; 64] && peer.id != pinned.id {
            return Err("connection-server-pin".into());
        }
        peer.id = pinned.id;
    }
    Ok(peer)
}
