//! `tauri-plugin-keep`: keeps a few small text values on an iPhone, an iPad
//! or an Android phone after the app is deleted, gives each device one mark that stays the same
//! after a reinstall, and asks the platform whether the app runs unmodified on
//! a real device.
//!
//! On iOS each value is a Keychain item, saved with
//! `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` and never synchronized:
//! it stays on this device, out of iCloud and out of a backup moved to another
//! phone. iOS keeps an app's Keychain items when the app is deleted. Apple does
//! not document that promise, so treat a missing value as a fresh install.
//! Erasing the device removes them.
//!
//! On Android each value is deflated and split over Block Store entries, with
//! a header that holds the chunk count and a CRC-32. Block Store keeps data
//! across a reinstall only when the phone's Google backup is on. It holds 16
//! entries of at most 1024 bytes each, key included, so a value that does not
//! fit after compression is refused with an error that starts with `too large`.
//! A value whose chunks do not match its header (a write the app stopped in
//! the middle) reads as `null`. A phone without Play services, or with one too
//! old for Block Store, keeps nothing: `get` answers `null` and the others do
//! nothing, so a caller never waits on a store that cannot answer.
//!
//! Values:
//!
//! - `get { key }` → the value, or `null` when nothing is kept under `key`
//! - `set { key, value }` → keeps `value` under `key`, in place of any older one
//! - `remove { key }` → forgets `key`; forgetting a key that is not there is fine
//!
//! Everywhere but iOS and Android, `get` answers `null` and the others do
//! nothing.
//!
//! The device:
//!
//! - `mark` → 32 hex characters, the same after a reinstall, or `null` when the
//!   device cannot give one now. See [`mark_of`].
//! - `device_check_token` → a `DeviceCheck` token, base64, on iOS. `null` elsewhere.
//! - `device_check { challenge, fresh? }` → `{ kind: "attest", keyId, attestation?, assertion }`
//!   on iOS (App Attest), `{ kind: "integrity", token }` on Android (Play
//!   Integrity, standard request), or `{ kind: "unavailable" }` where the
//!   platform has no such check. Both sign `sha256(challenge + ":" + mark)`,
//!   with the plugin's own mark, so the page cannot pick the mark. A challenge
//!   holds no `:`. A failure that may pass later, such as no mark yet, throws,
//!   and never answers `unavailable`.
//!
//!   iOS gives `attestation` only in the first answer of a key. A server that
//!   never got that answer can check nothing in the later ones. `fresh: true`
//!   makes a new key each time, so the answer always has `attestation`. Apple
//!   counts new keys against the app, so ask for one only when the server
//!   holds no key. Android ignores `fresh`.
//! - `install_referrer` → the `ref` value of the Play install referrer, on
//!   Android, at the first call after an install. `null` after that and elsewhere.
//!
//! The cloud copy, on iOS, macOS and Windows, once the app turns it on with
//! [`Builder::cloud`]: one text a name. On iOS and macOS it is in the private
//! `CloudKit` database of the app's first iCloud container, in an encrypted
//! field. On Windows it is a file in the app's own folder of the player's
//! `OneDrive`, scrambled with the mark's salt. The player can open that folder,
//! so a file that this app did not write reads as a copy with no text. The copy
//! follows the player's account to every device, and never reaches the app's own
//! servers.
//!
//! - `cloud_status` → `{ account }`: `in`, `wait` (signed in, but `CloudKit`
//!   cannot answer now), `out` (no account) or `none` (no cloud here). See
//!   [`account_of`].
//! - `cloud_connect` → `{ account }`, after the account screen on Windows, where
//!   the player lets the app use its folder once. The same as `cloud_status`
//!   everywhere else.
//! - `cloud_get { name }` → `{ value, tag }`, both `null` when nothing is kept
//!   under `name`.
//! - `cloud_set { name, value, tag }` → `{ tag }`. `tag` is the one the last
//!   read or write gave, or `null` when the app saw no record. A save over a
//!   newer copy fails with `conflict`: read again, merge, and write.
//!
//! A cloud command fails with a message that starts with `conflict`,
//! `too large`, `full` (the account's storage), `offline` or `out`, or with
//! `cloud: ` and Apple's text. The event `cloudChange` (`{ reason: "account" }`)
//! comes when the device's iCloud account changes. On Windows nothing tells.
//!
//! Everywhere else, and wherever the app did not turn the cloud on,
//! `cloud_status` answers `none`, `cloud_get` answers two `null`s and
//! `cloud_set` keeps nothing. On macOS a build signed with no `CloudKit`
//! entitlement (a Developer ID copy) answers the same.

use sha2::{Digest, Sha256};
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::{Manager, Runtime};

/// The longest key, in bytes.
pub const KEY_MAX: usize = 64;
/// The largest value, in bytes. The Keychain is for small items; a larger
/// value belongs in a file or a cloud store.
pub const VALUE_MAX: usize = 64 * 1024;
/// The length of a mark, in hex characters.
pub const MARK_LEN: usize = 32;
/// The longest challenge `device_check` takes, in bytes.
pub const CHALLENGE_MAX: usize = 1024;
/// The salt of a mark when the app names none.
pub const DEFAULT_MARK_SALT: &str = "keep-mark:";
/// The longest cloud name, in bytes. `CloudKit` takes 255.
pub const CLOUD_NAME_MAX: usize = 128;
/// The largest cloud value, in bytes. A `CloudKit` record holds 1 MB in all.
pub const CLOUD_VALUE_MAX: usize = 900 * 1024;

/// A key is 1 to `KEY_MAX` letters, digits, `.`, `-` or `_`.
///
/// # Errors
/// Says why a key is refused.
pub fn check_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > KEY_MAX {
        return Err(format!("a key is 1 to {KEY_MAX} characters"));
    }
    if !key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("a key is letters, digits, '.', '-' or '_'".into());
    }
    Ok(())
}

/// A value is at most `VALUE_MAX` bytes of text.
///
/// # Errors
/// Says why a value is refused.
pub fn check_value(value: &str) -> Result<(), String> {
    if value.len() > VALUE_MAX {
        return Err(format!("a value is at most {VALUE_MAX} bytes"));
    }
    Ok(())
}

/// A challenge is 1 to `CHALLENGE_MAX` bytes, with no `:`.
///
/// # Errors
/// Says why a challenge is refused.
pub fn check_challenge(challenge: &str) -> Result<(), String> {
    if challenge.is_empty() || challenge.len() > CHALLENGE_MAX {
        return Err(format!("a challenge is 1 to {CHALLENGE_MAX} bytes"));
    }
    // A caller from 0.1.0-alpha.4 or before still passes `challenge:mark`.
    // Taking it would sign `challenge:mark:mark`, which no server accepts.
    if challenge.contains(':') {
        return Err("a challenge holds no ':': the plugin adds the mark itself".into());
    }
    Ok(())
}

/// The text `device_check` signs: `challenge:mark`.
#[must_use]
pub fn signed_text(challenge: &str, mark: &str) -> String {
    format!("{challenge}:{mark}")
}

/// A cloud name is 1 to `CLOUD_NAME_MAX` letters, digits, `.`, `-` or `_`,
/// and does not start with `_`, which `CloudKit` keeps for itself.
///
/// # Errors
/// Says why a name is refused.
pub fn check_cloud_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > CLOUD_NAME_MAX {
        return Err(format!("a cloud name is 1 to {CLOUD_NAME_MAX} characters"));
    }
    if name.starts_with('_')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err("a cloud name is letters, digits, '.', '-' or '_', not first '_'".into());
    }
    Ok(())
}

/// A cloud value is at most `CLOUD_VALUE_MAX` bytes of text.
///
/// # Errors
/// Starts with `too large`, as `CloudKit`'s own refusal does.
pub fn check_cloud_value(value: &str) -> Result<(), String> {
    if value.len() > CLOUD_VALUE_MAX {
        return Err(format!(
            "too large: a cloud value is at most {CLOUD_VALUE_MAX} bytes"
        ));
    }
    Ok(())
}

/// `in`, `wait` or `out`, from the name of a `CKAccountStatus` case. A case
/// this crate does not know is `wait`, so the app never writes on a guess.
#[must_use]
pub fn account_of(status: &str) -> &'static str {
    match status {
        "available" => "in",
        "noAccount" | "restricted" => "out",
        "none" => "none",
        _ => "wait",
    }
}

/// A read is `{ value, tag }`: a value always comes with its tag. A tag with
/// no value is a record with no text yet.
///
/// # Errors
/// Says what is wrong with the answer.
pub fn check_cloud_read(answer: &serde_json::Value) -> Result<(), String> {
    let field = |k: &str| match answer.get(k) {
        Some(serde_json::Value::Null) => Ok(false),
        Some(serde_json::Value::String(_)) => Ok(true),
        _ => Err(format!("a cloud read gave no text or null for {k}")),
    };
    if field("value")? && !field("tag")? {
        return Err("a cloud read gave a value with no tag".into());
    }
    Ok(())
}

/// The mark of a raw device value: `sha256(salt + raw)`, hex, the first
/// `MARK_LEN` characters. The raw value never leaves the plugin. `None` for
/// an empty raw value.
#[must_use]
pub fn mark_of(salt: &str, raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let digest = Sha256::digest(format!("{salt}{raw}").as_bytes());
    let mut hex = hex_of(&digest);
    hex.truncate(MARK_LEN);
    Some(hex)
}

/// Lower-case hex of `bytes`.
fn hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// `sha256(challenge)`, standard base64: the hash App Attest and Play
/// Integrity sign.
#[must_use]
pub fn challenge_hash(challenge: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(Sha256::digest(challenge.as_bytes()))
}

/// The shapes `device_check` answers. Anything else is the native side's
/// mistake, and throws rather than reach a server. A `fresh` App Attest answer
/// always has its `attestation`.
///
/// # Errors
/// Says what is wrong with the answer.
pub fn check_answer(answer: &serde_json::Value, fresh: bool) -> Result<(), String> {
    let text = |k: &str| {
        answer
            .get(k)
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.is_empty())
    };
    let ok = match answer.get("kind").and_then(|v| v.as_str()) {
        Some("attest") => {
            text("keyId")
                && text("assertion")
                && answer
                    .get("attestation")
                    .map_or(!fresh, |_| text("attestation"))
        }
        Some("integrity") => text("token"),
        Some("unavailable") => true,
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err("the device check gave an answer of no known shape".into())
    }
}

/// What an app sets when it registers the plugin.
#[derive(Clone, Debug)]
struct Options {
    mark_salt: String,
    // Read on Android only.
    #[allow(dead_code)]
    cloud_project_number: Option<u64>,
    // Read on iOS, macOS and Windows only.
    #[allow(dead_code)]
    cloud: bool,
    // Read on Windows only.
    #[allow(dead_code)]
    cloud_client_id: Option<String>,
}

/// Registers the plugin with the app's own settings.
#[derive(Clone, Debug)]
pub struct Builder(Options);

impl Default for Builder {
    fn default() -> Self {
        Self(Options {
            mark_salt: DEFAULT_MARK_SALT.to_owned(),
            cloud_project_number: None,
            cloud: false,
            cloud_client_id: None,
        })
    }
}

impl Builder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The salt of every mark. Two apps with different salts give the same
    /// device different marks. Changing it changes every mark the app has.
    #[must_use]
    pub fn mark_salt(mut self, salt: impl Into<String>) -> Self {
        self.0.mark_salt = salt.into();
        self
    }

    /// The Google Cloud project number that Play Integrity links to the app.
    /// Without it, `device_check` on Android throws.
    #[must_use]
    pub fn cloud_project_number(mut self, number: u64) -> Self {
        self.0.cloud_project_number = Some(number);
        self
    }

    /// Turns on the cloud copy. Turn it on only in a build whose entitlements
    /// name a `CloudKit` container: on an iOS device, the first cloud command of
    /// a build without one ends the app. The Simulator and macOS check first.
    #[must_use]
    pub fn cloud(mut self, on: bool) -> Self {
        self.0.cloud = on;
        self
    }

    /// The client id of the app's registration with Microsoft, which the cloud
    /// copy on Windows needs. Without it, `cloud_status` on Windows answers
    /// `none`. The registration takes personal accounts, and names the redirect
    /// address `ms-appx-web://microsoft.aad.brokerplugin/<client id>`.
    #[must_use]
    pub fn cloud_client_id(mut self, id: impl Into<String>) -> Self {
        self.0.cloud_client_id = Some(id.into());
        self
    }

    /// The plugin: the Swift side on iOS, the Kotlin side on Android, the
    /// Keychain on macOS, Windows' own calls on Windows, and commands that keep nothing everywhere else.
    #[must_use]
    pub fn build<R: Runtime>(self) -> TauriPlugin<R> {
        let options = self.0;
        let builder = PluginBuilder::new("keep");
        // A mobile plugin's listeners belong to the core, so only the Mac
        // lists its own.
        #[cfg(target_os = "macos")]
        let builder = builder.invoke_handler(tauri::generate_handler![
            get,
            set,
            remove,
            mark,
            device_check_token,
            device_check,
            install_referrer,
            cloud_status,
            cloud_get,
            cloud_set,
            cloud_connect,
            cloud_mac::register_listener,
            cloud_mac::remove_listener
        ]);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.invoke_handler(tauri::generate_handler![
            get,
            set,
            remove,
            mark,
            device_check_token,
            device_check,
            install_referrer,
            cloud_status,
            cloud_get,
            cloud_set,
            cloud_connect
        ]);
        builder
            .setup(move |app, _api| {
                #[cfg(target_os = "macos")]
                if options.cloud {
                    cloud_mac::watch();
                }
                app.manage(options);
                #[cfg(target_os = "ios")]
                app.manage(Native(_api.register_ios_plugin(init_plugin_keep)?));
                #[cfg(target_os = "android")]
                app.manage(Native(
                    _api.register_android_plugin("dev.hoangmirs.keep", "KeepPlugin")?,
                ));
                Ok(())
            })
            .build()
    }
}

/// Registers the plugin with the default settings: the default mark salt and
/// no Play Integrity.
#[must_use]
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new().build()
}

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_keep);

#[cfg(mobile)]
struct Native<R: Runtime>(tauri::plugin::PluginHandle<R>);

#[cfg(mobile)]
async fn ask<R: Runtime>(
    app: &tauri::AppHandle<R>,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let handle = app.state::<Native<R>>().0.clone();
    handle
        .run_mobile_plugin_async::<serde_json::Value>(method, args)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(mobile)]
fn text_of(answer: &serde_json::Value) -> Option<String> {
    answer
        .get("value")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(mobile)]
#[tauri::command]
async fn get<R: Runtime>(app: tauri::AppHandle<R>, key: String) -> Result<Option<String>, String> {
    check_key(&key)?;
    let answer = ask(&app, "get", serde_json::json!({ "key": key })).await?;
    Ok(answer
        .get("value")
        .and_then(|v| v.as_str())
        .map(str::to_owned))
}

#[cfg(mobile)]
#[tauri::command]
async fn set<R: Runtime>(
    app: tauri::AppHandle<R>,
    key: String,
    value: String,
) -> Result<(), String> {
    check_key(&key)?;
    check_value(&value)?;
    ask(
        &app,
        "set",
        serde_json::json!({ "key": key, "value": value }),
    )
    .await
    .map(|_| ())
}

#[cfg(mobile)]
#[tauri::command]
async fn remove<R: Runtime>(app: tauri::AppHandle<R>, key: String) -> Result<(), String> {
    check_key(&key)?;
    ask(&app, "remove", serde_json::json!({ "key": key }))
        .await
        .map(|_| ())
}

#[cfg(not(mobile))]
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands command arguments over by value.
fn get(key: String) -> Result<Option<String>, String> {
    check_key(&key)?;
    Ok(None)
}

#[cfg(not(mobile))]
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands command arguments over by value.
fn set(key: String, value: String) -> Result<(), String> {
    check_key(&key)?;
    check_value(&value)
}

#[cfg(not(mobile))]
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands command arguments over by value.
fn remove(key: String) -> Result<(), String> {
    check_key(&key)
}

/// This device's mark, or `None` when the device cannot give one now.
#[allow(clippy::unused_async)] // Async everywhere, so the phones can wait for their native side.
async fn device_mark<R: Runtime>(app: &tauri::AppHandle<R>) -> Result<Option<String>, String> {
    let salt = app.state::<Options>().mark_salt.clone();
    #[cfg(mobile)]
    let raw = text_of(&ask(app, "markRaw", serde_json::json!({})).await?);
    #[cfg(target_os = "macos")]
    let raw = mac::raw(&format!("{}.keep-mark", app.config().identifier));
    #[cfg(windows)]
    let raw = windows::raw();
    #[cfg(not(any(mobile, target_os = "macos", windows)))]
    let raw: Option<String> = None;
    Ok(raw.and_then(|r| mark_of(&salt, &r)))
}

#[tauri::command]
async fn mark<R: Runtime>(app: tauri::AppHandle<R>) -> Result<Option<String>, String> {
    device_mark(&app).await
}

#[tauri::command]
#[allow(clippy::unused_async)] // Async everywhere, so iOS can wait for Apple.
async fn device_check_token<R: Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Option<String>, String> {
    #[cfg(target_os = "ios")]
    return Ok(text_of(
        &ask(&app, "deviceCheckToken", serde_json::json!({})).await?,
    ));
    #[cfg(not(target_os = "ios"))]
    {
        let _ = app;
        Ok(None)
    }
}

#[tauri::command]
#[allow(clippy::unused_async)] // Async everywhere, so the phones can wait for Apple or Google.
async fn device_check<R: Runtime>(
    app: tauri::AppHandle<R>,
    challenge: String,
    fresh: Option<bool>,
) -> Result<serde_json::Value, String> {
    check_challenge(&challenge)?;
    let fresh = fresh.unwrap_or(false);
    #[cfg(mobile)]
    let hash = {
        let mark = device_mark(&app)
            .await?
            .ok_or("no device mark now: ask again later")?;
        challenge_hash(&signed_text(&challenge, &mark))
    };
    #[cfg(target_os = "ios")]
    let answer = ask(
        &app,
        "deviceCheck",
        serde_json::json!({ "hash": hash, "fresh": fresh }),
    )
    .await?;
    #[cfg(target_os = "android")]
    let answer = {
        let project = app
            .state::<Options>()
            .cloud_project_number
            .ok_or("the app named no Google Cloud project number")?;
        ask(
            &app,
            "deviceCheck",
            serde_json::json!({ "hash": hash, "cloudProjectNumber": project }),
        )
        .await?
    };
    #[cfg(not(mobile))]
    let answer = {
        let _ = app;
        serde_json::json!({ "kind": "unavailable" })
    };
    check_answer(&answer, fresh)?;
    Ok(answer)
}

#[tauri::command]
#[allow(clippy::unused_async)] // Async everywhere, so Android can wait for Play.
async fn install_referrer<R: Runtime>(app: tauri::AppHandle<R>) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    return Ok(text_of(
        &ask(&app, "installReferrer", serde_json::json!({})).await?,
    ));
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(None)
    }
}

/// Whether the app turned the cloud on. Where no platform has one, never.
fn cloud_on<R: Runtime>(app: &tauri::AppHandle<R>) -> bool {
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    return app.state::<Options>().cloud;
    #[cfg(windows)]
    {
        let options = app.state::<Options>();
        options.cloud && options.cloud_client_id.is_some()
    }
    #[cfg(not(any(target_os = "ios", target_os = "macos", windows)))]
    {
        let _ = app;
        false
    }
}

/// One cloud call to the native side, which answers only when the cloud is on.
#[allow(clippy::unused_async)] // Async everywhere, so iOS and the Mac can wait for Apple.
async fn cloud_ask<R: Runtime>(
    app: &tauri::AppHandle<R>,
    method: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "ios")]
    return ask(app, method, args).await;
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        return cloud_mac::ask(method, args).await;
    }
    #[cfg(windows)]
    return windows::ask(app, method, args).await;
    #[cfg(not(any(target_os = "ios", target_os = "macos", windows)))]
    {
        let _ = (app, method, args);
        Err("no cloud here".into())
    }
}

#[tauri::command]
async fn cloud_status<R: Runtime>(app: tauri::AppHandle<R>) -> Result<serde_json::Value, String> {
    account_from(&app, "cloudStatus").await
}

/// Only Windows has a screen of its own to open. Elsewhere the device's
/// account is enough.
#[tauri::command]
async fn cloud_connect<R: Runtime>(app: tauri::AppHandle<R>) -> Result<serde_json::Value, String> {
    let method = if cfg!(windows) {
        "cloudConnect"
    } else {
        "cloudStatus"
    };
    account_from(&app, method).await
}

async fn account_from<R: Runtime>(
    app: &tauri::AppHandle<R>,
    method: &str,
) -> Result<serde_json::Value, String> {
    if !cloud_on(app) {
        return Ok(serde_json::json!({ "account": "none" }));
    }
    let answer = cloud_ask(app, method, serde_json::json!({})).await?;
    let raw = answer
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("couldNotDetermine");
    Ok(serde_json::json!({ "account": account_of(raw) }))
}

#[tauri::command]
async fn cloud_get<R: Runtime>(
    app: tauri::AppHandle<R>,
    name: String,
) -> Result<serde_json::Value, String> {
    check_cloud_name(&name)?;
    if !cloud_on(&app) {
        return Ok(serde_json::json!({ "value": null, "tag": null }));
    }
    let answer = cloud_ask(&app, "cloudGet", serde_json::json!({ "name": name })).await?;
    check_cloud_read(&answer)?;
    Ok(serde_json::json!({ "value": answer["value"], "tag": answer["tag"] }))
}

#[tauri::command]
async fn cloud_set<R: Runtime>(
    app: tauri::AppHandle<R>,
    name: String,
    value: String,
    tag: Option<String>,
) -> Result<serde_json::Value, String> {
    check_cloud_name(&name)?;
    check_cloud_value(&value)?;
    if !cloud_on(&app) {
        return Ok(serde_json::json!({ "tag": null }));
    }
    let answer = cloud_ask(
        &app,
        "cloudSet",
        serde_json::json!({ "name": name, "value": value, "tag": tag }),
    )
    .await?;
    let tag = answer
        .get("tag")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    Ok(serde_json::json!({ "tag": tag }))
}

#[cfg(target_os = "macos")]
mod cloud_mac;
#[cfg(any(windows, test))]
mod drive;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
mod mac {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use security_framework::random::SecRandom;
    use std::sync::{Mutex, PoisonError};

    const ACCOUNT: &str = "mark";
    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;
    /// Two first calls at once make one item, not two different ones.
    static FIRST: Mutex<()> = Mutex::new(());

    /// 16 random bytes, hex, kept in the login Keychain under `service`. The
    /// Keychain keeps the item when the app is deleted. `None` when the
    /// Keychain refuses now, such as when it is locked.
    pub(crate) fn raw(service: &str) -> Option<String> {
        let _first = FIRST.lock().unwrap_or_else(PoisonError::into_inner);
        match get_generic_password(service, ACCOUNT) {
            Ok(bytes) => String::from_utf8(bytes).ok(),
            Err(e) if e.code() == NOT_FOUND => {
                let mut bytes = [0u8; 16];
                SecRandom::default().copy_bytes(&mut bytes).ok()?;
                let raw = super::hex_of(&bytes);
                set_generic_password(service, ACCOUNT, raw.as_bytes()).ok()?;
                Some(raw)
            }
            Err(_) => None,
        }
    }

    #[cfg(test)]
    mod tests {
        use security_framework::passwords::delete_generic_password;

        #[test]
        fn the_first_call_makes_a_mark_and_the_next_reads_the_same() {
            let service = "dev.hoangmirs.keep.test-mark";
            let _ = delete_generic_password(service, super::ACCOUNT);
            let first = super::raw(service).expect("a raw value");
            assert_eq!(first.len(), 32);
            assert_eq!(super::raw(service), Some(first));
            delete_generic_password(service, super::ACCOUNT).expect("the item goes");
        }
    }
}
