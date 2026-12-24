//! The Mac: the Swift in `ios/Sources/Calls.swift`, reached through
//! `macos/Bridge.swift` over the C ABI.

// The C ABI to Swift needs `unsafe`. Each block says what it relies on.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::OnceLock;

use serde_json::Value;
use tauri::{AppHandle, Runtime};
use tokio::sync::oneshot;

use crate::error::{open, Error};

type Done = extern "C" fn(*mut c_void, *const c_char);
type Arrived = extern "C" fn(*const c_char);

extern "C" {
    fn tauri_plugin_revenuecat_call(
        method: *const c_char,
        args: *const c_char,
        ctx: *mut c_void,
        done: Done,
    );
    fn tauri_plugin_revenuecat_listen(arrived: Arrived);
}

static HEAR: OnceLock<Box<dyn Fn(Value) + Send + Sync>> = OnceLock::new();

pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let _ = HEAR.set(Box::new(move |message| crate::arrived(&app, message)));
    // SAFETY: `arrived` is a plain function and lives as long as the process.
    unsafe { tauri_plugin_revenuecat_listen(arrived) };
}

pub async fn ask<R: Runtime>(
    _app: &AppHandle<R>,
    method: &str,
    args: Value,
) -> Result<Value, Error> {
    let method = CString::new(method).map_err(Error::bridge)?;
    let args = CString::new(args.to_string()).map_err(Error::bridge)?;
    let (tx, rx) = oneshot::channel::<Option<Value>>();
    let ctx = Box::into_raw(Box::new(tx)).cast::<c_void>();
    // SAFETY: both strings are NUL-terminated and live until the call returns,
    // and `Bridge.swift` copies them first. Its `Reply` hands `ctx` back to
    // `done` exactly once, which takes the box back.
    unsafe { tauri_plugin_revenuecat_call(method.as_ptr(), args.as_ptr(), ctx, done) };
    let envelope = rx.await.ok().flatten();
    envelope.map_or_else(|| Err(Error::bridge("The Mac answered no JSON")), open)
}

extern "C" fn done(ctx: *mut c_void, body: *const c_char) {
    // SAFETY: `ctx` is the box `ask` leaked, and Swift passes it back once.
    let tx = unsafe { Box::from_raw(ctx.cast::<oneshot::Sender<Option<Value>>>()) };
    // The command was dropped when this fails, so nobody waits.
    let _ = tx.send(parse(body));
}

extern "C" fn arrived(body: *const c_char) {
    if let (Some(hear), Some(message)) = (HEAR.get(), parse(body)) {
        hear(message);
    }
}

fn parse(body: *const c_char) -> Option<Value> {
    if body.is_null() {
        return None;
    }
    // SAFETY: Swift passes a NUL-terminated string that lives for this call.
    serde_json::from_slice(unsafe { CStr::from_ptr(body) }.to_bytes()).ok()
}
