#![deny(unsafe_op_in_unsafe_fn)]
//! Native transport adapters. Wallet logic and crypto are in cairn-rust.
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

use cairn_rust::{phone_wallet::MobileWallet, wallet, wallet_client::Workspace};
use serde_json::{Value, json};

enum Client {
    Single(Box<MobileWallet>),
    Workspace(Box<Workspace>),
}

type Clients = BTreeMap<i64, Arc<Mutex<Client>>>;
static CLIENTS: OnceLock<Mutex<Clients>> = OnceLock::new();

fn clients() -> &'static Mutex<Clients> {
    CLIENTS.get_or_init(Mutex::default)
}

fn open(path: &[u8], network: &[u8]) -> i64 {
    let result = (|| -> cairn_rust::RunResult<i64> {
        let path = Path::new(std::str::from_utf8(path)?);
        let network = std::str::from_utf8(network)?;
        let mut clients = clients().lock().map_err(|_| "mobile-state")?;
        if clients.len() >= 8 {
            return Err("mobile-capacity".into());
        }
        let wallet = if let Some(network) = network.strip_prefix("work:") {
            Client::Workspace(Box::new(Workspace::open(path, network, false)?))
        } else {
            Client::Single(Box::new(MobileWallet::open(path, network)?))
        };
        let mut id = i64::from_be_bytes(wallet::random()?) & i64::MAX;
        while id == 0 || clients.contains_key(&id) {
            id = i64::from_be_bytes(wallet::random()?) & i64::MAX;
        }
        clients.insert(id, Arc::new(Mutex::new(wallet)));
        Ok(id)
    })();
    result.unwrap_or(0)
}

fn close(id: i64) {
    if let Ok(mut clients) = clients().lock() {
        clients.remove(&id);
    }
}

fn request(id: i64, command: &[u8], secret: &[u8]) -> String {
    let result = (|| -> cairn_rust::RunResult<Value> {
        let wallet = clients()
            .lock()
            .map_err(|_| "mobile-state")?
            .get(&id)
            .cloned()
            .ok_or("mobile-closed")?;
        let mut wallet = wallet.lock().map_err(|_| "mobile-state")?;
        match &mut *wallet {
            Client::Single(wallet) => wallet.dispatch(command, secret),
            Client::Workspace(wallet) => wallet.execute(serde_json::from_slice(command)?, secret),
        }
    })();
    let response = match result {
        Ok(result) => json!({"result":result}),
        Err(error) => {
            let detail = error.to_string();
            // Display stable errors only. File paths and library diagnostics stay inside Rust.
            let public = if detail.len() <= 72
                && !detail.is_empty()
                && detail
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            {
                detail.as_str()
            } else {
                "wallet-operation-failed"
            };
            json!({"error":public})
        }
    };
    response.to_string()
}

#[cfg(target_os = "android")]
mod android {
    use jni::{
        JNIEnv,
        objects::{JByteArray, JClass},
        sys::{jlong, jstring},
    };
    use zeroize::Zeroizing;

    fn bytes(env: &JNIEnv<'_>, value: &JByteArray<'_>, limit: usize) -> Option<Vec<u8>> {
        let size = usize::try_from(env.get_array_length(value).ok()?).ok()?;
        if size > limit {
            return None;
        }
        env.convert_byte_array(value).ok()
    }

    // Export names match the single final, package-private RustBridge Java class.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_cairn_wallet_RustBridge_nativeOpen(
        env: JNIEnv<'_>,
        _: JClass<'_>,
        path: JByteArray<'_>,
        network: JByteArray<'_>,
    ) -> jlong {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Some(path) = bytes(&env, &path, 4096) else {
                return 0;
            };
            let Some(network) = bytes(&env, &network, 16) else {
                return 0;
            };
            super::open(&path, &network)
        }))
        .unwrap_or(0)
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_cairn_wallet_RustBridge_nativeClose(
        _: JNIEnv<'_>,
        _: JClass<'_>,
        id: jlong,
    ) {
        let _ = std::panic::catch_unwind(|| super::close(id));
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_org_cairn_wallet_RustBridge_nativeRequest(
        env: JNIEnv<'_>,
        _: JClass<'_>,
        id: jlong,
        command: JByteArray<'_>,
        password: JByteArray<'_>,
    ) -> jstring {
        let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let command = Zeroizing::new(bytes(&env, &command, 8192)?);
            let secret = Zeroizing::new(bytes(&env, &password, 1024)?);
            Some(super::request(id, &command, &secret))
        }))
        .ok()
        .flatten()
        .unwrap_or_else(|| r#"{"error":"invalid-native-request"}"#.into());
        env.new_string(response)
            .map_or(std::ptr::null_mut(), |value| value.into_raw())
    }
}

#[cfg(not(target_os = "android"))]
mod c_adapter {
    use std::ffi::{CString, c_char};
    use zeroize::Zeroizing;

    /// # Safety
    /// The native caller must keep each nonempty input range readable for this call.
    unsafe fn bytes<'a>(pointer: *const u8, length: usize, cap: usize) -> Option<&'a [u8]> {
        if length > cap || (length != 0 && pointer.is_null()) {
            return None;
        }
        if length == 0 {
            return Some(&[]);
        }
        // SAFETY: the C header requires the caller to provide a readable range; size is bounded above.
        Some(unsafe { std::slice::from_raw_parts(pointer, length) })
    }

    /// # Safety
    /// Each nonempty range must remain readable until the call returns.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn cairn_mobile_open(
        path: *const u8,
        path_len: usize,
        network: *const u8,
        network_len: usize,
    ) -> i64 {
        std::panic::catch_unwind(|| {
            // SAFETY: caller owns both input buffers throughout this synchronous call.
            unsafe {
                Some(super::open(
                    bytes(path, path_len, 4096)?,
                    bytes(network, network_len, 16)?,
                ))
            }
        })
        .ok()
        .flatten()
        .unwrap_or(0)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn cairn_mobile_close(handle: i64) {
        let _ = std::panic::catch_unwind(|| super::close(handle));
    }

    /// # Safety
    /// Each nonempty input range must remain readable until the call returns.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn cairn_mobile_request(
        handle: i64,
        command: *const u8,
        command_len: usize,
        secret: *const u8,
        secret_len: usize,
    ) -> *mut c_char {
        let response = std::panic::catch_unwind(|| {
            // SAFETY: input ownership contract is enforced by the native wrapper.
            unsafe {
                let command = bytes(command, command_len, 8192)?;
                let secret = Zeroizing::new(bytes(secret, secret_len, 1024)?.to_vec());
                Some(super::request(handle, command, &secret))
            }
        })
        .ok()
        .flatten()
        .unwrap_or_else(|| r#"{"error":"invalid-native-request"}"#.into());
        CString::new(response).map_or(std::ptr::null_mut(), CString::into_raw)
    }

    /// # Safety
    /// The pointer must be null or a live pointer from cairn_mobile_request, freed at most once.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn cairn_mobile_free(value: *mut c_char) {
        if !value.is_null() {
            // SAFETY: this releases exactly one allocation from CString::into_raw.
            drop(unsafe { CString::from_raw(value) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_bounded_and_close_invalidates_access() {
        let path = std::env::temp_dir().join(format!(
            "cairn-native-{}",
            u64::from_be_bytes(wallet::random().unwrap())
        ));
        let printable = path.to_str().unwrap();
        assert_eq!(open(printable.as_bytes(), b"bad"), 0);
        let id = open(printable.as_bytes(), b"regtest");
        assert_ne!(id, 0);
        let value: Value = serde_json::from_str(&request(id, br#"{"op":"wallet"}"#, &[])).unwrap();
        assert_eq!(value["result"]["network"], "regtest");
        close(id);
        assert!(request(id, br#"{"op":"wallet"}"#, &[]).contains("mobile-closed"));
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn workspace_bridge_starts_with_the_requested_network() {
        let path = std::env::temp_dir().join(format!(
            "cairn-native-workspace-{}",
            u64::from_be_bytes(wallet::random().unwrap())
        ));
        let handle = open(path.to_str().unwrap().as_bytes(), b"work:testnet");
        assert_ne!(handle, 0);
        let result: Value =
            serde_json::from_str(&request(handle, br#"{"op":"workspace"}"#, &[])).unwrap();
        assert_eq!(result["result"]["network"], "testnet");
        assert_eq!(result["result"]["locked"], true);
        close(handle);
        let _ = std::fs::remove_dir_all(path);
    }
}
