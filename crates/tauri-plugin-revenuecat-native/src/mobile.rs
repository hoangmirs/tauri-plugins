//! The phones: `ios/Sources` in Swift and `android/src` in Kotlin.

use serde_json::{json, Value};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{PluginApi, PluginHandle};
use tauri::{AppHandle, Manager, Runtime};

use crate::error::{open, Error};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_revenuecat_native);

struct Native<R: Runtime>(PluginHandle<R>);

pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    api: &PluginApi<R, ()>,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin("dev.hoangmirs.revenuecat", "RevenueCatPlugin")?;
    #[cfg(target_os = "ios")]
    let handle = api.register_ios_plugin(init_plugin_revenuecat_native)?;

    let to = app.clone();
    let handler = Channel::<Value>::new(move |body| {
        if let InvokeResponseBody::Json(text) = body {
            if let Ok(message) = serde_json::from_str(&text) {
                crate::arrived(&to, message);
            }
        }
        Ok(())
    });
    handle.run_mobile_plugin::<Value>("listen", json!({ "handler": handler }))?;
    app.manage(Native(handle));
    Ok(())
}

pub async fn ask<R: Runtime>(
    app: &AppHandle<R>,
    method: &str,
    args: Value,
) -> Result<Value, Error> {
    let handle = app.state::<Native<R>>().0.clone();
    handle
        .run_mobile_plugin_async::<Value>("call", json!({ "method": method, "args": args }))
        .await
        .map_err(Error::bridge)
        .and_then(open)
}
