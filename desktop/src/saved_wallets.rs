use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use cairn_rust::{RunResult, store, wallet};

const INDEX: &str = "saved-wallets-v1.json";
const MAX_ENTRIES: usize = 24;
const MAX_PATH_BYTES: usize = 65_534;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

pub(super) fn load(directory: &Path) -> RunResult<Vec<PathBuf>> {
    let file = directory.join(INDEX);
    match file.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err("saved-wallets-file".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("saved-wallets-size".into());
    }
    let entries: Vec<String> = serde_json::from_slice(&bytes)?;
    if entries.len() > MAX_ENTRIES {
        return Err("saved-wallets-count".into());
    }
    entries.iter().map(|entry| decode_path(entry)).collect()
}

pub(super) fn remember(directory: &Path, path: &Path) -> RunResult<Vec<PathBuf>> {
    let path = std::path::absolute(path)?;
    change(directory, |paths| {
        paths.retain(|entry| *entry != path);
        paths.insert(0, path);
        paths.truncate(MAX_ENTRIES);
    })
}

pub(super) fn forget(directory: &Path, path: &Path) -> RunResult<Vec<PathBuf>> {
    change(directory, |paths| paths.retain(|entry| entry != path))
}

fn change(directory: &Path, edit: impl FnOnce(&mut Vec<PathBuf>)) -> RunResult<Vec<PathBuf>> {
    store::private_directory(directory)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("saved-wallets.lock"))?;
    lock.try_lock()?;
    let mut paths = load(directory)?;
    edit(&mut paths);
    let entries: Vec<_> = paths.iter().map(|path| encode_path(path)).collect();
    let bytes = serde_json::to_vec(&entries)?;
    if entries.iter().any(|path| path.len() > 2 * MAX_PATH_BYTES)
        || bytes.len() as u64 > MAX_FILE_BYTES
    {
        return Err("saved-wallets-size".into());
    }
    let temporary = directory.join(format!(
        ".saved-wallets-{}.tmp",
        hex::encode(wallet::random::<16>()?)
    ));
    store::write_new(&temporary, &bytes)?;
    if let Err(error) = fs::rename(&temporary, directory.join(INDEX)) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    #[cfg(unix)]
    fs::File::open(directory)?.sync_all()?;
    Ok(paths)
}

fn decode_path(encoded: &str) -> RunResult<PathBuf> {
    if encoded.len() > 2 * MAX_PATH_BYTES {
        return Err("saved-wallet-path-size".into());
    }
    let path = native_path(hex::decode(encoded)?)?;
    if !path.is_absolute() {
        return Err("saved-wallet-path".into());
    }
    Ok(path)
}

#[cfg(windows)]
fn encode_path(path: &Path) -> String {
    use std::os::windows::ffi::OsStrExt;
    hex::encode(
        path.as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

#[cfg(windows)]
fn native_path(bytes: Vec<u8>) -> RunResult<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let (units, extra) = bytes.as_chunks::<2>();
    let wide: Vec<_> = units.iter().copied().map(u16::from_le_bytes).collect();
    if !extra.is_empty() || wide.contains(&0) {
        return Err("saved-wallet-path".into());
    }
    Ok(OsString::from_wide(&wide).into())
}

#[cfg(unix)]
fn encode_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    hex::encode(path.as_os_str().as_bytes())
}

#[cfg(unix)]
fn native_path(bytes: Vec<u8>) -> RunResult<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    if bytes.contains(&0) {
        return Err("saved-wallet-path".into());
    }
    Ok(OsString::from_vec(bytes).into())
}
