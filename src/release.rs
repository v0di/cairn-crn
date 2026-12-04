use std::io::Read;

use sha3::{Digest as _, Sha3_512};
use slh_dsa::{Shake256s, Signature, SigningKey, VerifyingKey};
use zeroize::Zeroizing;

use crate::{Digest, Reader, Result, require};

const MAGIC: &[u8; 8] = b"CPQREL01";
const CONTEXT: &[u8] = b"CAIRN/PQ/1/release";
const SIGNATURE_BYTES: usize = 29_792;
const MAX_LIFETIME: u64 = 366 * 86_400;
const MAX_ARTIFACT: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    WindowsX86_64 = 1,
    LinuxX86_64 = 2,
    LinuxArm64 = 3,
    AndroidArm64 = 4,
    IosArm64 = 5,
    MacArm64 = 6,
}

impl Platform {
    pub(crate) fn decode(input: u8) -> Result<Self> {
        match input {
            1 => Ok(Self::WindowsX86_64),
            2 => Ok(Self::LinuxX86_64),
            3 => Ok(Self::LinuxArm64),
            4 => Ok(Self::AndroidArm64),
            5 => Ok(Self::IosArm64),
            6 => Ok(Self::MacArm64),
            _ => Err("release-platform"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub root_version: u32,
    pub sequence: u64,
    pub issued: u64,
    pub expires: u64,
    pub platform: Platform,
    pub version: String,
    pub filename: String,
    pub length: u64,
    pub digest: Digest,
}

impl Manifest {
    fn validate(&self) -> Result<()> {
        require(
            self.root_version > 0 && self.sequence > 0,
            "release-version",
        )?;
        require(
            self.expires
                .checked_sub(self.issued)
                .is_some_and(|lifetime| (1..=MAX_LIFETIME).contains(&lifetime)),
            "release-lifetime",
        )?;
        require(
            valid_label(&self.version, 32) && valid_label(&self.filename, 120),
            "release-name",
        )?;
        require(
            (1..=MAX_ARTIFACT).contains(&self.length),
            "release-artifact-length",
        )
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&self.root_version.to_be_bytes());
        bytes.extend_from_slice(&self.sequence.to_be_bytes());
        bytes.extend_from_slice(&self.issued.to_be_bytes());
        bytes.extend_from_slice(&self.expires.to_be_bytes());
        bytes.push(self.platform as u8);
        bytes.push(self.version.len() as u8);
        bytes.extend_from_slice(self.version.as_bytes());
        bytes.push(self.filename.len() as u8);
        bytes.extend_from_slice(self.filename.as_bytes());
        bytes.extend_from_slice(&self.length.to_be_bytes());
        bytes.extend_from_slice(&self.digest);
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= 263, "release-manifest-length")?;
        let mut bytes = Reader(bytes);
        require(&bytes.fixed::<8>()? == MAGIC, "release-magic")?;
        let root_version = u32::from_be_bytes(bytes.fixed()?);
        let sequence = u64::from_be_bytes(bytes.fixed()?);
        let issued = u64::from_be_bytes(bytes.fixed()?);
        let expires = u64::from_be_bytes(bytes.fixed()?);
        let [platform] = bytes.fixed()?;
        let version = read_label(&mut bytes, 32)?;
        let filename = read_label(&mut bytes, 120)?;
        let length = u64::from_be_bytes(bytes.fixed()?);
        let digest = bytes.fixed()?;
        bytes.end()?;
        let manifest = Self {
            root_version,
            sequence,
            issued,
            expires,
            platform: Platform::decode(platform)?,
            version,
            filename,
            length,
            digest,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn verify_artifact(&self, actual_filename: &str, artifact: impl Read) -> Result<()> {
        self.validate()?;
        require(self.filename == actual_filename, "release-artifact-name")?;
        require(
            artifact_digest(artifact, self.length)? == self.digest,
            "release-artifact-digest",
        )
    }
}

fn valid_label(value: &str, limit: usize) -> bool {
    (1..=limit).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn read_label(bytes: &mut Reader<'_>, limit: usize) -> Result<String> {
    let [length] = bytes.fixed()?;
    let length = usize::from(length);
    require((1..=limit).contains(&length), "release-text-length")?;
    Ok(std::str::from_utf8(bytes.take(length)?)
        .map_err(|_| "release-text")?
        .to_owned())
}

pub fn artifact_digest(mut artifact: impl Read, length: u64) -> Result<Digest> {
    require(
        (1..=MAX_ARTIFACT).contains(&length),
        "release-artifact-length",
    )?;
    let mut digest = Sha3_512::new();
    let mut buffer = [0; 16_384];
    let mut remaining = length;
    while remaining != 0 {
        let size = remaining.min(buffer.len() as u64) as usize;
        artifact
            .read_exact(&mut buffer[..size])
            .map_err(|_| "release-artifact-read")?;
        digest.update(&buffer[..size]);
        remaining -= size as u64;
    }
    require(
        artifact
            .read(&mut buffer[..1])
            .map_err(|_| "release-artifact-read")?
            == 0,
        "release-artifact-length",
    )?;
    Ok(digest.finalize().into())
}

pub struct OfflineSigner(SigningKey<Shake256s>);

impl OfflineSigner {
    pub fn from_entropy(entropy: Zeroizing<[u8; 96]>) -> Self {
        Self(SigningKey::slh_keygen_internal(
            &entropy[..32],
            &entropy[32..64],
            &entropy[64..],
        ))
    }

    pub fn public_key(&self) -> [u8; 64] {
        use slh_dsa::signature::Keypair;
        self.0.verifying_key().to_bytes().into()
    }

    pub fn sign(&self, manifest: &Manifest) -> Result<Vec<u8>> {
        let bytes = manifest.encode()?;
        let signature = self
            .0
            .try_sign_with_context(&bytes, CONTEXT, None)
            .map_err(|_| "release-signing")?;
        Ok(signature.to_bytes().as_slice().to_vec())
    }
}

#[derive(Clone, Copy)]
pub struct TrustedRoot {
    pub public_key: [u8; 64],
    pub version: u32,
    pub minimum_sequence: u64,
}

impl TrustedRoot {
    pub fn verify(
        &self,
        bytes: &[u8],
        signature: &[u8],
        platform: Platform,
        now: u64,
    ) -> Result<Manifest> {
        let manifest = Manifest::decode(bytes)?;
        require(
            manifest.root_version == self.version,
            "release-root-version",
        )?;
        require(
            manifest.sequence >= self.minimum_sequence,
            "release-rollback",
        )?;
        require(
            manifest.issued <= now && now < manifest.expires,
            "release-expired-or-future",
        )?;
        require(manifest.platform == platform, "release-wrong-platform")?;
        require(
            signature.len() == SIGNATURE_BYTES,
            "release-signature-length",
        )?;
        let public = VerifyingKey::<Shake256s>::try_from(self.public_key.as_slice())
            .map_err(|_| "release-public-key")?;
        let signature =
            Signature::<Shake256s>::try_from(signature).map_err(|_| "release-signature-format")?;
        public
            .try_verify_with_context(bytes, CONTEXT, &signature)
            .map_err(|_| "release-signature-invalid")?;
        Ok(manifest)
    }
}
