//! The Mac's cloud copy: the `CloudKit` code in `ios/Sources/Cloud.swift`,
//! reached through `macos/Bridge.swift` over the C ABI.
//!
//! A mobile plugin's events go through the core's `register_listener`. A
//! desktop plugin has no core for that, so this module answers those two
//! commands itself, with the same arguments.

// The C ABI to Swift needs `unsafe`. Each block says what it relies on.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Mutex, Once};

use serde_json::Value;
use tauri::ipc::Channel;
use tokio::sync::oneshot;

type Reply = Result<Value, String>;
type Done = extern "C" fn(*mut c_void, bool, *const c_char);
type Changed = extern "C" fn();

extern "C" {
    fn tauri_plugin_keep_cloud_call(
        method: *const c_char,
        args: *const c_char,
        ctx: *mut c_void,
        done: Done,
    );
    fn tauri_plugin_keep_cloud_watch(changed: Changed);
}

/// One cloud command. Swift copies both strings before it returns, and calls
/// `done` once when `CloudKit` answers.
pub async fn ask(method: &str, args: Value) -> Reply {
    let method = CString::new(method).map_err(|e| e.to_string())?;
    let args = CString::new(args.to_string()).map_err(|e| e.to_string())?;
    let (tx, rx) = oneshot::channel::<Reply>();
    let ctx = Box::into_raw(Box::new(tx)).cast::<c_void>();
    // SAFETY: both strings are NUL-terminated and live until the call returns,
    // and `Bridge.swift` copies them first. It hands `ctx` back to `done`
    // exactly once, which takes the box back.
    unsafe { tauri_plugin_keep_cloud_call(method.as_ptr(), args.as_ptr(), ctx, done) };
    rx.await
        .unwrap_or_else(|_| Err("cloud: CloudKit did not answer".into()))
}

extern "C" fn done(ctx: *mut c_void, ok: bool, body: *const c_char) {
    // SAFETY: `ctx` is the box `ask` leaked, and Swift passes it back once.
    let tx = unsafe { Box::from_raw(ctx.cast::<oneshot::Sender<Reply>>()) };
    let reply = text(body).and_then(|text| {
        if ok {
            serde_json::from_str(&text).map_err(|e| e.to_string())
        } else {
            Err(text)
        }
    });
    // The command was dropped, so nobody waits for the answer.
    let _ = tx.send(reply);
}

fn text(body: *const c_char) -> Result<String, String> {
    if body.is_null() {
        return Err("cloud: CloudKit answered nothing".into());
    }
    // SAFETY: Swift passes a NUL-terminated string that lives for this call.
    Ok(unsafe { CStr::from_ptr(body) }
        .to_string_lossy()
        .into_owned())
}

static LISTENERS: Mutex<Vec<(String, Channel<Value>)>> = Mutex::new(Vec::new());
static WATCH: Once = Once::new();

/// Watches the iCloud account, once per process.
pub fn watch() {
    // SAFETY: `changed` is a plain function and lives as long as the process.
    WATCH.call_once(|| unsafe { tauri_plugin_keep_cloud_watch(changed) });
}

extern "C" fn changed() {
    send("cloudChange", &serde_json::json!({ "reason": "account" }));
}

fn send(event: &str, payload: &Value) {
    let Ok(listeners) = LISTENERS.lock() else {
        return;
    };
    for (name, channel) in listeners.iter() {
        if name == event {
            // A closed webview's channel fails. The others still hear it.
            let _ = channel.send(payload.clone());
        }
    }
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands command arguments over by value.
pub fn register_listener(event: String, handler: Channel<Value>) -> Result<(), String> {
    LISTENERS
        .lock()
        .map_err(|e| e.to_string())?
        .push((event, handler));
    Ok(())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands command arguments over by value.
pub fn remove_listener(event: String, channel_id: u32) -> Result<(), String> {
    LISTENERS
        .lock()
        .map_err(|e| e.to_string())?
        .retain(|(name, channel)| !(name == &event && channel.id() == channel_id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(rx: oneshot::Receiver<Reply>) -> Reply {
        rx.blocking_recv().expect("done sends")
    }

    fn ctx() -> (*mut c_void, oneshot::Receiver<Reply>) {
        let (tx, rx) = oneshot::channel::<Reply>();
        (Box::into_raw(Box::new(tx)).cast::<c_void>(), rx)
    }

    #[test]
    fn an_answer_comes_back_as_json_and_a_failure_as_its_reason() {
        let (c, rx) = ctx();
        done(c, true, c"{\"tag\":\"t2\"}".as_ptr());
        assert_eq!(wait(rx), Ok(serde_json::json!({ "tag": "t2" })));

        let (c, rx) = ctx();
        done(c, false, c"conflict".as_ptr());
        assert_eq!(wait(rx), Err("conflict".into()));

        let (c, rx) = ctx();
        done(c, true, c"not json".as_ptr());
        assert!(wait(rx).is_err(), "an answer that is not JSON is an error");
    }

    #[test]
    fn a_status_from_the_mac_with_no_entitlement_is_none() {
        // A Developer ID copy has no CloudKit entitlement, and must never
        // touch `CKContainer`, which would end the app. This runs the real
        // Swift in an unsigned test binary, which has no entitlement either.
        let reply = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime")
            .block_on(ask("cloudStatus", serde_json::json!({})));
        assert_eq!(reply, Ok(serde_json::json!({ "account": "none" })));
    }
}
