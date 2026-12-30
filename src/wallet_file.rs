use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use crate::{
    Digest, Network,
    transport::Identity,
    wallet::{ENVELOPE_BYTES, Recovery},
};

pub fn check_new_password(password: &[u8]) -> io::Result<()> {
    if !(12..=1024).contains(&password.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "password-length-12-to-1024",
        ));
    }
    Ok(())
}

pub fn create_identity(network: Network, path: &Path, password: &[u8]) -> io::Result<Digest> {
    check_new_password(password)?;
    let recovery = Recovery::generate(network).map_err(io::Error::other)?;
    let envelope = recovery.seal_identity(password).map_err(io::Error::other)?;
    let id = recovery.identity_key().map_err(io::Error::other)?.id();
    publish(path, &envelope)?;
    Ok(id)
}

pub fn load_identity(network: Network, path: &Path, password: &[u8]) -> io::Result<Identity> {
    let envelope = read(path)?;
    Recovery::open_identity(network, &envelope, password)
        .and_then(|recovery| recovery.identity_key())
        .map_err(io::Error::other)
}

pub fn load(network: Network, path: &Path, password: &[u8]) -> io::Result<Recovery> {
    let envelope = read(path)?;
    Recovery::open(network, &envelope, password).map_err(io::Error::other)
}

pub fn create(path: &Path, wallet: &Recovery, password: &[u8]) -> io::Result<()> {
    check_new_password(password)?;
    let envelope = wallet.seal(password).map_err(io::Error::other)?;
    publish(path, &envelope)
}

pub fn copy_verified(network: Network, from: &Path, to: &Path, password: &[u8]) -> io::Result<()> {
    let envelope = read(from)?;
    drop(Recovery::open(network, &envelope, password).map_err(io::Error::other)?);
    publish(to, &envelope)
}

pub fn change_password(
    network: Network,
    path: &Path,
    current: &[u8],
    replacement: &[u8],
) -> io::Result<()> {
    check_new_password(replacement)?;
    let parent = parent_dir(path)?;
    require_directory(parent)?;
    let _lock = mutation_lock(path)?;
    let original = read(path)?;
    let recovery = Recovery::open(network, &original, current).map_err(io::Error::other)?;
    let envelope = recovery.seal(replacement).map_err(io::Error::other)?;
    let staged = write_temporary(parent, &envelope)?;
    if read(path)? != original {
        return Err(io::Error::other("wallet changed during password update"));
    }
    fs::rename(&staged.0, path)?;
    sync_directory(parent)
}

pub(crate) fn mutation_lock(path: &Path) -> io::Result<File> {
    let parent = parent_dir(path)?;
    require_directory(parent)?;
    let mut name = path
        .file_name()
        .ok_or_else(|| io::Error::other("wallet filename"))?
        .to_os_string();
    name.push(".lock");
    let lock = open_mutation_lock(&parent.join(name))?;
    lock.try_lock().map_err(io::Error::from)?;
    Ok(lock)
}

fn open_mutation_lock(path: &Path) -> io::Result<File> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other("wallet lock must be a regular file"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options.open(path)?;
    if !lock.metadata()?.is_file() {
        return Err(io::Error::other("wallet lock must be a regular file"));
    }
    Ok(lock)
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    let parent = parent_dir(path)?;
    require_directory(parent)?;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() != ENVELOPE_BYTES as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "wallet must be a regular file of the specified size",
        ));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "wallet reparse point",
            ));
        }
    }
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "wallet must be a regular file",
        ));
    }
    let mut bytes = Vec::with_capacity(ENVELOPE_BYTES + 1);
    file.take((ENVELOPE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn parent_dir(path: &Path) -> io::Result<&Path> {
    if path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "wallet filename required",
        ));
    }
    Ok(path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new(".")))
}

fn require_directory(parent: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(parent)?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "wallet directory must be a regular directory",
        ));
    }
    Ok(())
}

pub(crate) struct Temp(pub(crate) PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

// Android app storage disallows hard links. Never replace a file that
// appeared at the destination during publication or deletion rollback.
pub(crate) fn move_without_replacing(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(target_os = "android")]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE)?;
    }
    #[cfg(not(target_os = "android"))]
    {
        fs::hard_link(source, destination)?;
        fs::remove_file(source)?;
    }
    Ok(())
}

pub(crate) fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = parent_dir(path)?;
    require_directory(parent)?;
    let temp = write_temporary(parent, bytes)?;

    move_without_replacing(&temp.0, path)?;
    drop(temp);
    sync_directory(parent)
}

fn write_temporary(parent: &Path, bytes: &[u8]) -> io::Result<Temp> {
    stage(parent, |file| file.write_all(bytes))
}

pub(crate) fn stage(
    parent: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<Temp> {
    require_directory(parent)?;
    let mut suffix = [0; 16];
    getrandom::getrandom(&mut suffix).map_err(|_| io::Error::other("os-entropy"))?;
    let candidate = parent.join(format!(".cairn-{}.tmp", hex::encode(suffix)));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut temp = options.open(&candidate)?;
    let cleanup = Temp(candidate);
    write(&mut temp)?;
    temp.sync_all()?;
    drop(temp);
    Ok(cleanup)
}

pub(crate) fn sync_directory(_parent: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(_parent)?.sync_all()?;
    Ok(())
}
