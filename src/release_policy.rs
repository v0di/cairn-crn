use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use crate::{
    Digest, Reader, RunResult, crypto,
    release::{Manifest, Platform, TrustedRoot},
    wallet_file,
};

const MAGIC: &[u8; 8] = b"CRNREL01";
const POLICY_BYTES: u64 = 8 + 64 + 4 + 8 + 1 + 8 + 64;

pub struct ReleasePolicy {
    root: TrustedRoot,
    platform: Platform,
    highest: u64,
    manifest: Digest,
}

impl ReleasePolicy {
    pub fn initialize(path: &Path, root: TrustedRoot, platform: Platform) -> RunResult<()> {
        if root.version == 0 || root.public_key == [0; 64] {
            return Err("release-policy-root".into());
        }
        let policy = Self {
            root,
            platform,
            highest: 0,
            manifest: [0; 64],
        };
        wallet_file::publish(path, &policy.encode())?;
        Ok(())
    }

    /// Authenticate the exact file before advancing the rollback floor.
    /// Re-verifying the same manifest permits retry after an interrupted installation.
    pub fn accept(
        path: &Path,
        manifest: &[u8],
        signature: &[u8],
        artifact: &Path,
        platform: Platform,
        now: u64,
    ) -> RunResult<Manifest> {
        let _lease = wallet_file::mutation_lock(path)?;
        let mut policy = Self::read(path)?;
        if policy.platform != platform {
            return Err("release-wrong-platform".into());
        }
        let root = TrustedRoot {
            minimum_sequence: policy.highest.max(policy.root.minimum_sequence),
            ..policy.root
        };
        let record = root.verify(manifest, signature, platform, now)?;
        let digest = crypto::hash(19, &[manifest]);
        if record.sequence == policy.highest && digest != policy.manifest {
            return Err("release-sequence-conflict".into());
        }
        let filename = artifact
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("release-artifact-name")?;
        record.verify_artifact(filename, File::open(artifact)?)?;
        if record.sequence > policy.highest {
            policy.highest = record.sequence;
            policy.manifest = digest;
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let staged = wallet_file::stage(parent, |file| file.write_all(&policy.encode()))?;
            fs::rename(&staged.0, path)?;
            wallet_file::sync_directory(parent)?;
        }
        Ok(record)
    }

    fn read(path: &Path) -> RunResult<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() != POLICY_BYTES {
            return Err("release-policy-format".into());
        }
        let mut raw = Vec::with_capacity(POLICY_BYTES as usize);
        File::open(path)?
            .take(POLICY_BYTES + 1)
            .read_to_end(&mut raw)?;
        let mut bytes = Reader(&raw);
        if &bytes.fixed::<8>()? != MAGIC {
            return Err("release-policy-format".into());
        }
        let root = TrustedRoot {
            public_key: bytes.fixed()?,
            version: u32::from_be_bytes(bytes.fixed()?),
            minimum_sequence: u64::from_be_bytes(bytes.fixed()?),
        };
        let platform = Platform::decode(bytes.fixed::<1>()?[0])?;
        let highest = u64::from_be_bytes(bytes.fixed()?);
        let manifest = bytes.fixed()?;
        bytes.end()?;
        if root.version == 0 || root.public_key == [0; 64] || (highest == 0 && manifest != [0; 64])
        {
            return Err("release-policy-format".into());
        }
        Ok(Self {
            root,
            platform,
            highest,
            manifest,
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(POLICY_BYTES as usize);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.root.public_key);
        bytes.extend_from_slice(&self.root.version.to_be_bytes());
        bytes.extend_from_slice(&self.root.minimum_sequence.to_be_bytes());
        bytes.push(self.platform as u8);
        bytes.extend_from_slice(&self.highest.to_be_bytes());
        bytes.extend_from_slice(&self.manifest);
        bytes
    }
}
