//! `tauri-plugin-purchase`: one-time purchases through the device's own store,
//! `StoreKit` 2 on iOS and macOS, the Play Billing Library on Android and the
//! Microsoft Store on Windows.
//!
//! Nine commands, each answering JSON:
//!
//! - `products { ids }` → `{ products: [{ id, price }] }`, the price as the
//!   store writes it in the player's currency
//! - `buy { id, consumable? }` → `{ state, proof?, tx? }`, where `state` is
//!   `bought`, `cancelled`, `pending` or `failed`, and `proof` comes with
//!   `bought`. A consumable also answers `tx` and stays open: the store does
//!   not finish it until the app calls `finish`
//! - `owned { ids }` → `{ owned: [{ id, proof }] }`, what this store account
//!   owns now. A refunded purchase is not in it
//! - `restore { ids }` → the same as `owned`, after asking the store to bring
//!   back past purchases
//! - `finish { tx, id? }` → `{}`, finishes a consumable on iOS and macOS and
//!   consumes it on Android, once the app has claimed it. Windows needs `id`,
//!   the product's
//! - `unfinished { ids }` → `{ open: [{ id, tx }] }`, the consumables bought
//!   and not yet finished
//! - `keys { tickets: { collections, purchase } }` → `{ collections, purchase }`,
//!   on Windows only: the keys that name this player to the app's own server
//! - `app_receipt` → `{ jws }`, the App Store's signed receipt of the app
//!   download (`StoreKit` 2's `AppTransaction`), or `null`. It answers `null`
//!   on Android, Windows and Linux, before iOS 16 and macOS 13, in a build
//!   Apple did not sign, and after any error. It never asks for a sign-in
//!
//! A consumable that completes later, such as a pending Android payment or an
//! Apple purchase cut off by a closed app, arrives as the `arrived` event with
//! `{ id, tx }`.
//!
//! `proof` is what a server checks with the store: on iOS and macOS the
//! transaction Apple signed (its JWS), on Android the Play purchase token. The plugin
//! never decides on its own that something is bought, and an app should not
//! either: a server that asks the store is the one check a phone cannot fake.
//!
//! On macOS only an app from the Mac App Store, or `TestFlight`, can buy. On
//! Linux every command answers an error, except `app_receipt`, which answers
//! `null`.
//!
//! The Microsoft Store tells the app less than the others do. On Windows:
//!
//! - `proof` is the Store's id of the product, which any copy of the app knows.
//!   It proves nothing to a server
//! - a consumable's `buy` answers no `tx`, `unfinished` answers an error, and
//!   nothing arrives as `arrived`. The app's server gets Microsoft's two tickets,
//!   the app turns them into keys with `keys`, and the server asks the Store
//!   which orders are open. Pass such an order's id to `finish` as `tx`
//! - only a copy installed from the Store can buy

use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod microsoft;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_purchase);

#[cfg(mobile)]
struct Native<R: Runtime>(tauri::plugin::PluginHandle<R>);

/// Async, so waiting on the store (a purchase sheet can stay open for
/// minutes) never holds the main thread.
#[cfg(mobile)]
async fn ask<R: Runtime>(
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

#[cfg(target_os = "macos")]
async fn ask<R: Runtime>(
    _app: &tauri::AppHandle<R>,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    macos::ask(method, args).await
}

#[cfg(windows)]
async fn ask<R: Runtime>(
    app: &tauri::AppHandle<R>,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    windows::ask(app, method, args).await
}

#[cfg(not(any(mobile, target_os = "macos", windows)))]
const NO_STORE: &str = "Purchases need a store: iOS, Android, macOS or Windows has one";

// Async only to share the commands' shape with the platforms that wait.
#[cfg(not(any(mobile, target_os = "macos", windows)))]
#[allow(clippy::unused_async)]
async fn ask<R: Runtime>(
    _app: &tauri::AppHandle<R>,
    _method: &str,
    _args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    Err(NO_STORE.into())
}

#[tauri::command]
async fn products<R: Runtime>(
    app: tauri::AppHandle<R>,
    ids: Vec<String>,
) -> Result<serde_json::Value, String> {
    ask(&app, "products", serde_json::json!({ "ids": ids })).await
}

#[tauri::command]
async fn buy<R: Runtime>(
    app: tauri::AppHandle<R>,
    id: String,
    consumable: Option<bool>,
) -> Result<serde_json::Value, String> {
    ask(
        &app,
        "buy",
        serde_json::json!({ "id": id, "consumable": consumable.unwrap_or(false) }),
    )
    .await
}

#[tauri::command]
async fn owned<R: Runtime>(
    app: tauri::AppHandle<R>,
    ids: Vec<String>,
) -> Result<serde_json::Value, String> {
    ask(&app, "owned", serde_json::json!({ "ids": ids })).await
}

#[tauri::command]
async fn finish<R: Runtime>(
    app: tauri::AppHandle<R>,
    tx: String,
    id: Option<String>,
) -> Result<serde_json::Value, String> {
    let args = match id {
        Some(id) => serde_json::json!({ "tx": tx, "id": id }),
        None => serde_json::json!({ "tx": tx }),
    };
    ask(&app, "finish", args).await
}

#[tauri::command]
#[cfg_attr(not(windows), allow(clippy::unused_async))] // Async everywhere, so Windows can wait.
async fn keys<R: Runtime>(
    app: tauri::AppHandle<R>,
    tickets: serde_json::Value,
) -> Result<serde_json::Value, String> {
    #[cfg(windows)]
    return ask(&app, "keys", serde_json::json!({ "tickets": tickets })).await;
    #[cfg(not(windows))]
    {
        let _ = (app, tickets);
        Err("Only the Microsoft Store makes keys".into())
    }
}

#[tauri::command]
async fn unfinished<R: Runtime>(
    app: tauri::AppHandle<R>,
    ids: Vec<String>,
) -> Result<serde_json::Value, String> {
    ask(&app, "unfinished", serde_json::json!({ "ids": ids })).await
}

#[tauri::command]
async fn restore<R: Runtime>(
    app: tauri::AppHandle<R>,
    ids: Vec<String>,
) -> Result<serde_json::Value, String> {
    ask(&app, "restore", serde_json::json!({ "ids": ids })).await
}

/// `{ jws }`, the App Store's signed receipt of the app download, or `null`.
/// It is null on every system that has none, and after any error. Only iOS and
/// macOS ask the store, so Android, Windows and Linux never reach a store.
#[tauri::command]
async fn app_receipt<R: Runtime>(app: tauri::AppHandle<R>) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    {
        Ok(ask(&app, "appReceipt", serde_json::json!({}))
            .await
            .unwrap_or_else(|_| serde_json::json!({ "jws": null })))
    }
    #[cfg(not(any(target_os = "ios", target_os = "macos")))]
    {
        let _ = app;
        Ok(serde_json::json!({ "jws": null }))
    }
}

/// Registers the plugin: the Swift side on iOS and macOS, the Kotlin side on
/// Android, the Microsoft Store on Windows, and commands that answer an error
/// on Linux.
///
/// Register it at launch. On iOS and macOS it then finishes non-consumable
/// purchases that complete while the app is closed, such as one a parent
/// approved later, and on Android it acknowledges each non-consumable
/// purchase, which Play refunds after three days without one. A consumable
/// stays open until the app calls `finish`.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new("purchase");
    // A mobile plugin's listeners belong to the core, so only the Mac lists
    // its own.
    #[cfg(target_os = "macos")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        products,
        buy,
        owned,
        restore,
        finish,
        unfinished,
        keys,
        app_receipt,
        macos::register_listener,
        macos::remove_listener
    ]);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        products,
        buy,
        owned,
        restore,
        finish,
        unfinished,
        keys,
        app_receipt
    ]);
    builder
        .setup(|app, api| {
            #[cfg(target_os = "macos")]
            macos::listen();
            #[cfg(mobile)]
            {
                use tauri::Manager;
                #[cfg(target_os = "android")]
                let handle =
                    api.register_android_plugin("dev.hoangmirs.purchase", "PurchasePlugin")?;
                #[cfg(target_os = "ios")]
                let handle = api.register_ios_plugin(init_plugin_purchase)?;
                app.manage(Native(handle));
            }
            #[cfg(not(mobile))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}
