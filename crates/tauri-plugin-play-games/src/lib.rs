//! `tauri-plugin-play-games`: the Play Games sign-in and one saved game, on
//! Android.
//!
//! - `start { on }` says whether Play Games starts at the next launch. It
//!   starts at launch or not at all, and once started it signs the player in
//!   by itself, which can show Google's sheets. Off until the app turns it on.
//! - `status` answers `{ state }`: `"in"` when Play Games signed the player
//!   in, `"out"` when it did not, `"off"` when it did not start at this
//!   launch, and `"none"` when the phone cannot (no Play services, or not
//!   Android).
//! - `connect` shows the Play Games sign-in and answers `{ state }` as
//!   `status` does.
//! - `read { name }` answers `{ text, at, other }`: the save's text, or `null`
//!   when there is none, the time it was written in ms, and, when two phones
//!   wrote at once, `other`, the text of the second copy. The app merges the
//!   two, and the next `write` settles the conflict.
//! - `write { name, text }` writes the save and answers `{ at }`. It rejects
//!   with `conflict` when another phone wrote since the last read: read again,
//!   merge, then write.
//!
//! Anywhere but Android, `status` and `connect` answer `"none"`, `read`
//! answers nothing, and `write` rejects.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

#[cfg(target_os = "android")]
struct Native<R: Runtime>(tauri::plugin::PluginHandle<R>);

/// Runs one Kotlin command off the main thread. The answer is read as any
/// JSON value, so the Kotlin side owns its shape.
#[cfg(target_os = "android")]
async fn call<R: Runtime>(
    app: &tauri::AppHandle<R>,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    use tauri::Manager;
    let handle = app.state::<Native<R>>().0.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>(method, args)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn start<R: Runtime>(app: tauri::AppHandle<R>, on: bool) -> Result<(), String> {
    call(&app, "start", serde_json::json!({ "on": on }))
        .await
        .map(|_| ())
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn status<R: Runtime>(app: tauri::AppHandle<R>) -> Result<serde_json::Value, String> {
    call(&app, "status", serde_json::Value::Null).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn connect<R: Runtime>(app: tauri::AppHandle<R>) -> Result<serde_json::Value, String> {
    call(&app, "connect", serde_json::Value::Null).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn read<R: Runtime>(
    app: tauri::AppHandle<R>,
    name: String,
) -> Result<serde_json::Value, String> {
    call(&app, "read", serde_json::json!({ "name": name })).await
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn write<R: Runtime>(
    app: tauri::AppHandle<R>,
    name: String,
    text: String,
) -> Result<serde_json::Value, String> {
    call(
        &app,
        "write",
        serde_json::json!({ "name": name, "text": text }),
    )
    .await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn start(on: bool) {
    let _ = on;
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn status() -> serde_json::Value {
    serde_json::json!({ "state": "none" })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn connect() -> serde_json::Value {
    serde_json::json!({ "state": "none" })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn read(name: String) -> serde_json::Value {
    drop(name);
    serde_json::json!({ "text": null, "at": null, "other": null })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn write(name: String, text: String) -> Result<(), String> {
    drop((name, text));
    Err("no saved games on this platform".into())
}

/// Registers the plugin: the Kotlin side on Android, and commands that answer
/// "none" everywhere else.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("play-games")
        .invoke_handler(tauri::generate_handler![
            start, status, connect, read, write
        ])
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle =
                    _api.register_android_plugin("dev.hoangmirs.playgames", "PlayGamesPlugin")?;
                _app.manage(Native(handle));
            }
            Ok(())
        })
        .build()
}
