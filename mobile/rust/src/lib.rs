#![deny(unsafe_op_in_unsafe_fn)]
//! Native adapters for the shared Cairn wallet.
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use cairn::{
    RunResult,
    wallet_client::{Workspace, public_error},
};
use serde_json::{Value, json};

struct Session {
    closed: AtomicBool,
    workspace: Mutex<Option<Workspace>>,
}

type Clients = BTreeMap<i64, Arc<Session>>;
static CLIENTS: OnceLock<Mutex<Clients>> = OnceLock::new();

fn clients() -> &'static Mutex<Clients> {
    CLIENTS.get_or_init(Mutex::default)
}

fn open(path: &[u8], network: &[u8]) -> i64 {
    let result = (|| -> RunResult<i64> {
        let path = Path::new(std::str::from_utf8(path)?);
        let network = std::str::from_utf8(network)?;
        let wallet = Workspace::open(path, network)?;
        let mut clients = clients().lock().map_err(|_| "mobile-state")?;
        if clients.len() >= 8 {
            return Err("mobile-capacity".into());
        }
        let mut id = random_handle()?;
        while id == 0 || clients.contains_key(&id) {
            id = random_handle()?;
        }
        clients.insert(
            id,
            Arc::new(Session {
                closed: AtomicBool::new(false),
                workspace: Mutex::new(Some(wallet)),
            }),
        );
        Ok(id)
    })();
    result.unwrap_or(0)
}

fn random_handle() -> RunResult<i64> {
    let mut bytes = [0; 8];
    getrandom::getrandom(&mut bytes).map_err(|_| "os-entropy")?;
    Ok(i64::from_be_bytes(bytes) & i64::MAX)
}

fn close(id: i64) {
    let session = clients().lock().ok().and_then(|mut clients| {
        let session = clients.remove(&id)?;
        session.closed.store(true, Ordering::Release);
        Some(session)
    });
    if let Some(session) = session {
        // A request that started before close may finish. Any queued request observes closed.
        let mut workspace = session
            .workspace
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        workspace.take();
    }
}

fn request(id: i64, command: &[u8], secret: &[u8]) -> String {
    let result = (|| -> RunResult<Value> {
        let session = clients()
            .lock()
            .map_err(|_| "mobile-state")?
            .get(&id)
            .cloned()
            .ok_or("mobile-closed")?;
        let mut wallet = session.workspace.try_lock().map_err(|_| "mobile-busy")?;
        if session.closed.load(Ordering::Acquire) {
            return Err("mobile-closed".into());
        }
        wallet
            .as_mut()
            .ok_or("mobile-closed")?
            .execute(serde_json::from_slice(command)?, secret)
    })();
    let response = match result {
        Ok(result) => json!({"result":result}),
        Err(error) => {
            json!({"error":public_error(&error.to_string())})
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
            let command = Zeroizing::new(bytes(&env, &command, 32 * 1024)?);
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
                let command = bytes(command, command_len, 32 * 1024)?;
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

    #[cfg(not(target_os = "android"))]
    #[test]
    fn c_adapter_rejects_null_and_oversized_buffers() {
        use super::c_adapter::*;
        use std::{ffi::CStr, ptr};

        // SAFETY: Rejected null or over-limit inputs must be checked before
        // dereferencing. The returned response is freed exactly once.
        unsafe {
            assert_eq!(cairn_mobile_open(ptr::null(), 1, ptr::null(), 0), 0);
            assert_eq!(cairn_mobile_open(ptr::null(), 4097, ptr::null(), 0), 0);
            for (command_length, secret_length) in [(1, 0), (32769, 0), (0, 1025)] {
                let response = cairn_mobile_request(
                    0,
                    ptr::null(),
                    command_length,
                    ptr::null(),
                    secret_length,
                );
                assert!(!response.is_null());
                let value = CStr::from_ptr(response).to_bytes().to_vec();
                cairn_mobile_free(response);
                assert_eq!(value, br#"{"error":"invalid-native-request"}"#);
            }
            cairn_mobile_free(ptr::null_mut());
        }
    }

    #[test]
    fn handles_are_bounded_and_close_invalidates_access() {
        let path = std::env::temp_dir().join(format!("cairn-native-{}", random_handle().unwrap()));
        let printable = path.to_str().unwrap();
        assert_eq!(open(printable.as_bytes(), b"bad"), 0);
        let id = open(printable.as_bytes(), b"regtest");
        assert_ne!(id, 0);
        let value: Value =
            serde_json::from_str(&request(id, br#"{"op":"workspace"}"#, &[])).unwrap();
        assert_eq!(value["result"]["network"], "regtest");
        close(id);
        assert!(request(id, br#"{"op":"workspace"}"#, &[]).contains("mobile-closed"));
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn background_request_never_exposes_a_wallet_or_unlocks_it() {
        let path = std::env::temp_dir().join(format!("cairn-bg-{}", random_handle().unwrap()));
        let id = open(path.to_str().unwrap().as_bytes(), b"regtest");
        assert_ne!(id, 0);
        let command = br#"{"op":"background-sync","notify":true}"#;
        let result: Value = serde_json::from_str(&request(id, command, &[])).unwrap();
        assert_eq!(result["result"], json!({"eligible":false}));
        let result: Value =
            serde_json::from_str(&request(id, br#"{"op":"workspace"}"#, &[])).unwrap();
        assert_eq!(result["result"]["locked"], true);
        close(id);
        assert!(request(id, command, &[]).contains("mobile-closed"));
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn workspace_bridge_starts_with_the_requested_network() {
        let path = std::env::temp_dir().join(format!(
            "cairn-native-workspace-{}",
            random_handle().unwrap()
        ));
        assert_eq!(open(path.to_str().unwrap().as_bytes(), b"work:testnet"), 0);
        let handle = open(path.to_str().unwrap().as_bytes(), b"testnet");
        assert_ne!(handle, 0);
        let result: Value =
            serde_json::from_str(&request(handle, br#"{"op":"workspace"}"#, &[])).unwrap();
        assert_eq!(result["result"]["network"], "testnet");
        assert_eq!(result["result"]["locked"], true);
        close(handle);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn close_invalidates_handle_before_waiting_for_in_flight_work() {
        use std::time::{Duration, Instant};

        let path =
            std::env::temp_dir().join(format!("cairn-native-close-{}", random_handle().unwrap()));
        let id = open(path.to_str().unwrap().as_bytes(), b"regtest");
        assert_ne!(id, 0);
        let session = clients().lock().unwrap().get(&id).unwrap().clone();
        let admitted_work = session.workspace.lock().unwrap();
        let command = br#"{"op":"workspace"}"#;
        assert!(request(id, command, &[]).contains("mobile-busy"));
        let closer = std::thread::spawn(move || close(id));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.closed.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::yield_now();
        }
        let invalidated = request(id, command, &[]).contains("mobile-closed");
        assert!(admitted_work.is_some());
        drop(admitted_work);
        closer.join().unwrap();
        assert!(invalidated);
        assert!(session.workspace.lock().unwrap().is_none());
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn encrypted_wallet_backup_restore_and_wrong_password_through_bridge() {
        let path =
            std::env::temp_dir().join(format!("cairn-native-wallet-{}", random_handle().unwrap()));
        let handle = open(path.to_str().unwrap().as_bytes(), b"regtest");
        assert_ne!(handle, 0);
        let password = b"isolated bridge test password";
        let call = |id, action: Value, secret: &[u8]| {
            serde_json::from_str::<Value>(&request(
                id,
                &serde_json::to_vec(&action).unwrap(),
                secret,
            ))
            .unwrap()
        };
        let created = call(
            handle,
            serde_json::json!({"op":"create-wallet","name":"Fixture"}),
            password,
        );
        assert_eq!(created["result"]["locked"], true);
        assert!(
            call(
                handle,
                serde_json::json!({"op":"unlock"}),
                b"incorrect password"
            )
            .get("error")
            .is_some()
        );
        let unlocked = call(handle, serde_json::json!({"op":"unlock"}), password);
        let address = unlocked["result"]["address"].as_str().unwrap();
        assert!(address.starts_with("rcrn1"));
        let backup = call(handle, serde_json::json!({"op":"backup"}), password);
        let envelope = backup["result"]["envelope"].as_str().unwrap();
        close(handle);
        let other = path.join("restored");
        let handle = open(other.to_str().unwrap().as_bytes(), b"regtest");
        let restored = call(
            handle,
            serde_json::json!({"op":"restore-wallet","name":"Restored","envelope":envelope}),
            password,
        );
        assert_eq!(restored["result"]["locked"], true);
        assert_eq!(
            call(handle, serde_json::json!({"op":"unlock"}), password)["result"]["address"],
            address
        );
        close(handle);
        std::fs::remove_dir_all(path).unwrap();
    }
}
