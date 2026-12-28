//! `tauri-plugin-revenuecat-native`: the `RevenueCat` SDK on iOS, Android and
//! macOS, through the same shared layer that `RevenueCat`'s own hybrid SDKs use.
//!
//! The typed API is the npm package `tauri-plugin-revenuecat-native-api`. It
//! also runs in a plain browser, through `RevenueCat`'s web SDK, where this
//! crate has no part.
//!
//! Three commands carry it:
//!
//! - `call { page, method, args }` runs one SDK method and answers its JSON
//! - `listen { page, event, handler }` sends an event to a channel
//! - `unlisten { page, id }` stops the channel with that id
//!
//! `page` is an id the page makes when it loads. A new id from the same webview
//! means the page reloaded. See `src/events.rs`.
//!
//! On Windows and Linux every call answers the error `UNSUPPORTED_PLATFORM`.

use serde_json::{json, Value};
use tauri::ipc::Channel;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, State, Webview};

mod error;
mod events;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(mobile)]
mod mobile;

pub use error::Error;
use events::{Answer, Events};

#[cfg(target_os = "macos")]
use macos as native;
#[cfg(mobile)]
use mobile as native;

#[cfg(not(any(mobile, target_os = "macos")))]
mod native {
    use super::{AppHandle, Error, Runtime, Value};

    // Async only to share its shape with the platforms that wait.
    #[allow(clippy::unused_async)]
    pub async fn ask<R: Runtime>(
        _app: &AppHandle<R>,
        method: &str,
        _args: Value,
    ) -> Result<Value, Error> {
        Err(Error::new(
            "UNSUPPORTED_PLATFORM",
            format!("{method} needs iOS, Android, macOS or a browser"),
        ))
    }
}

fn give<R: Runtime>(app: &AppHandle<R>, answers: impl IntoIterator<Item = Answer>) {
    for (method, args) in answers {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = native::ask(&app, method, args).await;
        });
    }
}

/// One `{ event, data }` from the native side.
#[cfg_attr(not(any(mobile, target_os = "macos")), allow(dead_code))]
fn arrived<R: Runtime>(app: &AppHandle<R>, mut message: Value) {
    let data = message.get_mut("data").map(Value::take).unwrap_or_default();
    if let Some(event) = message.get("event").and_then(Value::as_str) {
        give(app, app.state::<Events>().deliver(event, &data));
    }
}

/// Async, so a purchase sheet that stays open for minutes never holds the main
/// thread.
#[tauri::command]
async fn call<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    page: String,
    method: String,
    args: Option<Value>,
) -> Result<Value, Error> {
    let mut args = args.unwrap_or_else(|| json!({}));
    {
        let events = app.state::<Events>();
        give(&app, events.enter(webview.label(), &page));
        events.calling(&method, &args);
    }
    if method == "configure" {
        args["pluginVersion"] = env!("CARGO_PKG_VERSION").into();
    }
    native::ask(&app, &method, args).await
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn listen<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    events: State<'_, Events>,
    page: String,
    event: String,
    handler: Channel<Value>,
) {
    give(&app, events.enter(webview.label(), &page));
    events.listen(webview.label(), &event, &handler);
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn unlisten<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    events: State<'_, Events>,
    page: String,
    id: u32,
) {
    give(&app, events.enter(webview.label(), &page));
    events.unlisten(webview.label(), id);
}

/// Registers the plugin. The SDK starts only when the page calls `configure`
/// with the app's `RevenueCat` key.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("revenuecat-native")
        .invoke_handler(tauri::generate_handler![call, listen, unlisten])
        .setup(|app, api| {
            app.manage(Events::default());
            #[cfg(target_os = "macos")]
            macos::start(app);
            #[cfg(mobile)]
            mobile::start(app, &api)?;
            let _ = api;
            Ok(())
        })
        .build()
}
