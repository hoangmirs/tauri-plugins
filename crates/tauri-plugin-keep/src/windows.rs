//! Windows' side: the device mark, and the cloud copy in the app's own folder
//! of the player's `OneDrive`.
//!
//! Windows' account broker gives the token, so the app never sees a password,
//! and the token never reaches the page.

// The account screen is asked for its window through a COM call. The block
// says what it relies on.
#![allow(unsafe_code)]

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::oneshot;
use windows::core::{factory, Result as Win, HSTRING};
use windows::Foundation::Uri;
use windows::Security::Authentication::Web::Core::{
    WebAuthenticationCoreManager, WebTokenRequest, WebTokenRequestResult,
};
use windows::Security::Credentials::WebAccountProvider;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::Streams::UnicodeEncoding;
use windows::System::Profile::{SystemIdentification, SystemIdentificationSource};
use windows::Web::Http::Filters::{
    HttpBaseProtocolFilter, HttpCacheReadBehavior, HttpCacheWriteBehavior,
};
use windows::Web::Http::{HttpClient, HttpMethod, HttpRequestMessage, HttpStringContent};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IWebAuthenticationCoreManagerInterop;
use windows_future::IAsyncOperation;

use crate::{drive, Options};

/// Microsoft's own accounts, a person's and not a company's.
const PROVIDER: &str = "https://login.microsoft.com";
const AUTHORITY: &str = "consumers";
/// The app's own folder and nothing else of the drive.
const SCOPE: &str = "https://graph.microsoft.com/Files.ReadWrite.AppFolder";

type Reply = Result<Value, String>;

#[allow(clippy::needless_pass_by_value)] // The shape `map_err` takes.
fn said(e: windows::core::Error) -> String {
    format!(
        "cloud: Windows refused ({:#010x}): {}",
        e.code().0,
        e.message()
    )
}

/// Windows' id of this computer for apps of this publisher, hex. It stays the
/// same after a reinstall. `None` on a computer that cannot give one.
pub fn raw() -> Option<String> {
    let info = SystemIdentification::GetSystemIdForPublisher().ok()?;
    if info.Source().ok()? == SystemIdentificationSource::None {
        return None;
    }
    let hex = CryptographicBuffer::EncodeToHexString(&info.Id().ok()?).ok()?;
    Some(hex.to_string()).filter(|h| !h.is_empty())
}

async fn provider() -> Win<WebAccountProvider> {
    WebAuthenticationCoreManager::FindAccountProviderWithAuthorityAsync(
        &HSTRING::from(PROVIDER),
        &HSTRING::from(AUTHORITY),
    )?
    .await
}

fn request(provider: &WebAccountProvider, client: &str) -> Win<WebTokenRequest> {
    let request = WebTokenRequest::Create(provider, &HSTRING::from(SCOPE), &HSTRING::from(client))?;
    let properties = request.Properties()?;
    // The second version of Microsoft's sign-in, which knows Graph's scopes.
    for (key, value) in [("wam_compat", "2.0"), ("api-version", "2.0")] {
        properties.Insert(&HSTRING::from(key), &HSTRING::from(value))?;
    }
    Ok(request)
}

fn client<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let options = app.state::<Options>();
    options
        .cloud_client_id
        .clone()
        .ok_or_else(|| "cloud: the app named no client id".to_owned())
}

/// A token with no screen, or why there is none.
async fn silent<R: Runtime>(app: &AppHandle<R>) -> Result<WebTokenRequestResult, String> {
    let client = client(app)?;
    let provider = provider().await.map_err(said)?;
    let asked = request(&provider, &client)
        .and_then(|r| WebAuthenticationCoreManager::GetTokenSilentlyAsync(&r));
    asked.map_err(said)?.await.map_err(said)
}

/// Windows' own account screen, once, with the consent for the app's folder.
async fn connect<R: Runtime>(app: &AppHandle<R>) -> Reply {
    let client = client(app)?;
    let window = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next())
        .ok_or("cloud: the app has no window")?;
    let window = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let provider = provider().await.map_err(said)?;
    let (tx, rx) = oneshot::channel::<Win<IAsyncOperation<WebTokenRequestResult>>>();
    app.run_on_main_thread(move || {
        let open = || {
            let request = request(&provider, &client)?;
            let screen =
                factory::<WebAuthenticationCoreManager, IWebAuthenticationCoreManagerInterop>()?;
            // SAFETY: the handle is the app's own window, which lives as long
            // as the app, and Windows only places its screen over it.
            unsafe { screen.RequestTokenForWindowAsync(HWND(window as *mut _), &request) }
        };
        // The command was dropped, so nobody waits for the answer.
        let _ = tx.send(open());
    })
    .map_err(|e| e.to_string())?;
    let result = rx
        .await
        .map_err(|_| "cloud: the account screen did not answer".to_owned())?
        .map_err(said)?
        .await
        .map_err(said)?;
    account(&result)
}

fn account(result: &WebTokenRequestResult) -> Reply {
    let status = result.ResponseStatus().map_err(said)?.0;
    Ok(json!({ "account": drive::account(status) }))
}

struct Answer {
    status: i32,
    body: String,
}

impl Answer {
    fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

fn http() -> Win<HttpClient> {
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowUI(false)?;
    // An old copy from Windows' own cache would hide another device's save.
    let cache = filter.CacheControl()?;
    cache.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
    cache.SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    HttpClient::Create(&filter)
}

async fn send(
    method: HttpMethod,
    url: &str,
    headers: &[(&str, &str)],
    text: Option<&str>,
) -> Result<Answer, String> {
    let ask = || {
        let request = HttpRequestMessage::Create(&method, &Uri::CreateUri(&HSTRING::from(url))?)?;
        let list = request.Headers()?;
        for (name, value) in headers {
            list.TryAppendWithoutValidation(&HSTRING::from(*name), &HSTRING::from(*value))?;
        }
        if let Some(text) = text {
            request.SetContent(
                &HttpStringContent::CreateFromStringWithEncodingAndMediaType(
                    &HSTRING::from(text),
                    UnicodeEncoding::Utf8,
                    &HSTRING::from("text/plain"),
                )?,
            )?;
        }
        http()?.SendRequestAsync(&request)
    };
    // A call that got no answer at all: no network, or no such host.
    let offline = |e: windows::core::Error| format!("offline: {}", e.message());
    let response = ask().map_err(said)?.await.map_err(offline)?;
    let status = response.StatusCode().map_err(said)?.0;
    let reading = response
        .Content()
        .and_then(|c| c.ReadAsStringAsync())
        .map_err(said)?;
    let body = reading.await.map_err(offline)?.to_string();
    Ok(Answer { status, body })
}

/// The header that carries the token, for one call.
async fn bearer<R: Runtime>(app: &AppHandle<R>) -> Result<(WebTokenRequestResult, String), String> {
    let result = silent(app).await?;
    match drive::account(result.ResponseStatus().map_err(said)?.0) {
        "available" => {}
        "wait" => return Err("offline: Windows gave no token now".into()),
        _ => return Err("out: nobody gave the app its folder".into()),
    }
    let token = result
        .ResponseData()
        .and_then(|all| all.GetAt(0))
        .and_then(|first| first.Token())
        .map_err(said)?;
    Ok((result, format!("Bearer {token}")))
}

/// `OneDrive` refused the token, so Windows must not give the same one again.
async fn forget(result: &WebTokenRequestResult, status: i32) {
    if status == 401 {
        if let Ok(going) = result.InvalidateCacheAsync() {
            let _ = going.await;
        }
    }
}

async fn get<R: Runtime>(app: &AppHandle<R>, name: &str) -> Reply {
    let (token, bearer) = bearer(app).await?;
    let item = send(
        HttpMethod::Get().map_err(said)?,
        &drive::item_url(name),
        &[("Authorization", &bearer)],
        None,
    )
    .await?;
    if item.status == 404 {
        return Ok(json!({ "value": null, "tag": null }));
    }
    if !item.is_ok() {
        forget(&token, item.status).await;
        return Err(drive::refusal(item.status));
    }
    let (tag, link) = drive::item_of(&item.body)?;
    // The link carries its own proof and refuses a token. A save that lands
    // between the two calls leaves an old tag, and the next save meets a
    // conflict.
    let file = send(HttpMethod::Get().map_err(said)?, &link, &[], None).await?;
    if !file.is_ok() {
        return Err(drive::refusal(file.status));
    }
    let salt = app.state::<Options>().mark_salt.clone();
    Ok(drive::read_of(&salt, name, &tag, &file.body))
}

async fn set<R: Runtime>(app: &AppHandle<R>, name: &str, value: &str, tag: Option<&str>) -> Reply {
    let (token, bearer) = bearer(app).await?;
    let salt = app.state::<Options>().mark_salt.clone();
    let mut headers = vec![("Authorization", bearer.as_str())];
    if let Some(tag) = tag {
        headers.push(("If-Match", tag));
    }
    let saved = send(
        HttpMethod::Put().map_err(said)?,
        &drive::write_url(name, tag),
        &headers,
        Some(&drive::scramble(&salt, name, value)),
    )
    .await?;
    if !saved.is_ok() {
        forget(&token, saved.status).await;
        return Err(drive::write_refusal(saved.status));
    }
    Ok(json!({ "tag": drive::tag_of(&saved.body)? }))
}

pub async fn ask<R: Runtime>(app: &AppHandle<R>, method: &str, args: Value) -> Reply {
    let text = |name: &str| args.get(name).and_then(Value::as_str);
    let name = text("name").unwrap_or_default();
    match method {
        "cloudStatus" => account(&silent(app).await?),
        "cloudConnect" => connect(app).await,
        "cloudGet" => get(app, name).await,
        "cloudSet" => set(app, name, text("value").unwrap_or_default(), text("tag")).await,
        _ => Err(format!("cloud: no command {method}")),
    }
}
