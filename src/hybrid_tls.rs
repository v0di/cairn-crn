//! RFC 10024 key share layout for the Rustls provider interface.
//!
//! Ring performs P-384 ECDHE, RustCrypto performs FIPS 203 ML-KEM, and
//! Rustls owns negotiation, alerts, HKDF, the transcript, and key confirmation.

use ml_kem::{
    Decapsulate, KeyExport, KeyInit, TryKeyInit,
    ml_kem_1024::{DecapsulationKey, EncapsulationKey},
};
use rustls::{
    Error, NamedGroup, PeerMisbehaved, ProtocolVersion,
    crypto::{ActiveKeyExchange, CompletedKeyExchange, SharedSecret, SupportedKxGroup},
    ffdhe_groups::FfdheGroup,
};
use zeroize::Zeroizing;

pub(crate) const GROUP: u16 = 0x11ed;
pub(crate) static SEC_P384_ML_KEM_1024: &dyn SupportedKxGroup = &Hybrid;
const P384_SHARE: usize = 97;
const KEM_SHARE: usize = 1568;
const SHARE: usize = P384_SHARE + KEM_SHARE;
const P384_SECRET: usize = 48;
const KEM_SECRET: usize = 32;

#[derive(Debug)]
struct Hybrid;

struct Pending {
    ecdhe: Box<dyn ActiveKeyExchange>,
    kem: DecapsulationKey,
    share: [u8; SHARE],
}

impl SupportedKxGroup for Hybrid {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let ecdhe = rustls::crypto::ring::kx_group::SECP384R1.start()?;
        let mut seed = Zeroizing::new(ml_kem::Seed::default());
        getrandom::getrandom(seed.as_mut_slice()).map_err(|_| Error::FailedToGetRandomBytes)?;
        let kem = DecapsulationKey::new(&seed);
        let share = key_share(
            ecdhe.pub_key(),
            kem.encapsulation_key().to_bytes().as_slice(),
        )?;
        Ok(Box::new(Pending { ecdhe, kem, share }))
    }

    fn start_and_complete(&self, peer: &[u8]) -> Result<CompletedKeyExchange, Error> {
        let (point, public_key) = split_share(peer)?;
        let kem = EncapsulationKey::new_from_slice(public_key).map_err(|_| invalid_share())?;
        let ecdhe = rustls::crypto::ring::kx_group::SECP384R1.start()?;
        let point_response: [u8; P384_SHARE] = ecdhe
            .pub_key()
            .try_into()
            .map_err(|_| Error::General("unexpected provider key share size".into()))?;
        let ecdhe_secret = ecdhe.complete(point)?;
        let mut entropy = Zeroizing::new(ml_kem::B32::default());
        getrandom::getrandom(entropy.as_mut_slice()).map_err(|_| Error::FailedToGetRandomBytes)?;
        let (ciphertext, shared) = kem.encapsulate_deterministic(&entropy);
        let shared = Zeroizing::new(shared);
        Ok(CompletedKeyExchange {
            group: self.name(),
            pub_key: key_share(&point_response, ciphertext.as_slice())?.to_vec(),
            secret: shared_secret(&ecdhe_secret, shared.as_slice())?,
        })
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::from(GROUP)
    }

    fn ffdhe_group(&self) -> Option<FfdheGroup<'static>> {
        None
    }

    fn usable_for_version(&self, version: ProtocolVersion) -> bool {
        version == ProtocolVersion::TLSv1_3
    }
}

impl ActiveKeyExchange for Pending {
    fn complete(self: Box<Self>, peer: &[u8]) -> Result<SharedSecret, Error> {
        let (point, ciphertext) = split_share(peer)?;
        let ecdhe_secret = self.ecdhe.complete(point)?;
        let kem_secret = Zeroizing::new(
            self.kem
                .decapsulate_slice(ciphertext)
                .map_err(|_| invalid_share())?,
        );
        shared_secret(&ecdhe_secret, kem_secret.as_slice())
    }

    fn pub_key(&self) -> &[u8] {
        &self.share
    }

    fn group(&self) -> NamedGroup {
        Hybrid.name()
    }
}

fn invalid_share() -> Error {
    PeerMisbehaved::InvalidKeyShare.into()
}

fn split_share(share: &[u8]) -> Result<(&[u8], &[u8]), Error> {
    if share.len() != SHARE || share[0] != 4 {
        return Err(invalid_share());
    }
    Ok(share.split_at(P384_SHARE))
}

fn key_share(point: &[u8], kem: &[u8]) -> Result<[u8; SHARE], Error> {
    if point.len() != P384_SHARE || kem.len() != KEM_SHARE {
        return Err(Error::General("unexpected provider key share size".into()));
    }
    let mut share = [0; SHARE];
    share[..P384_SHARE].copy_from_slice(point);
    share[P384_SHARE..].copy_from_slice(kem);
    Ok(share)
}

fn shared_secret(ecdhe: &SharedSecret, kem: &[u8]) -> Result<SharedSecret, Error> {
    let point = ecdhe.secret_bytes();
    if point.len() != P384_SECRET || kem.len() != KEM_SECRET {
        return Err(Error::General(
            "unexpected provider shared secret size".into(),
        ));
    }
    let mut bytes = Zeroizing::new([0; P384_SECRET + KEM_SECRET]);
    bytes[..P384_SECRET].copy_from_slice(point);
    bytes[P384_SECRET..].copy_from_slice(kem);
    Ok(SharedSecret::from(bytes.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_group_shares_and_shared_secret() {
        let client = Hybrid.start().unwrap();
        assert_eq!(u16::from(client.group()), 0x11ed);
        assert_eq!(client.pub_key().len(), 1665);
        let server = Hybrid.start_and_complete(client.pub_key()).unwrap();
        assert_eq!(server.pub_key.len(), 1665);
        let derived = client.complete(&server.pub_key).unwrap();
        assert_eq!(derived.secret_bytes().len(), 80);
        assert_eq!(derived.secret_bytes(), server.secret.secret_bytes());
    }

    #[test]
    fn invalid_lengths_points_and_noncanonical_encapsulation_fail() {
        let client = Hybrid.start().unwrap();
        let mut share = client.pub_key().to_vec();
        assert!(Hybrid.start_and_complete(&share[..1664]).is_err());
        assert!(Hybrid.start_and_complete(&share[..97]).is_err());
        share[97..].fill(0xff);
        assert!(Hybrid.start_and_complete(&share).is_err());
        share.copy_from_slice(client.pub_key());
        share[1..97].fill(0);
        assert!(Hybrid.start_and_complete(&share).is_err());
        assert!(client.complete(&share[..1664]).is_err());
    }
}
