//! The page's three commands through a real app. On a Mac this reaches the
//! Swift code. No call here needs a store or a `RevenueCat` key.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY,
};
use tauri::utils::acl::resolved::{Resolved, ResolvedCommand};
use tauri::utils::acl::ExecutionContext;
use tauri::webview::InvokeRequest;
use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// A mock app has no capability files, so grant what
/// `revenuecat-native:default` grants in a real app.
fn allow_all() -> Resolved {
    let mut resolved = Resolved::default();
    for command in ["call", "listen", "unlisten"] {
        resolved.allowed_commands.insert(
            format!("plugin:revenuecat-native|{command}"),
            vec![ResolvedCommand {
                context: ExecutionContext::Local,
                windows: vec!["*".parse().unwrap()],
                ..ResolvedCommand::default()
            }],
        );
    }
    resolved
}

fn window() -> WebviewWindow<MockRuntime> {
    let mut context = mock_context(noop_assets());
    *context.runtime_authority_mut() =
        tauri::ipc::RuntimeAuthority::new(BTreeMap::new(), allow_all());
    let app = mock_builder()
        .plugin(tauri_plugin_revenuecat_native::init())
        .build(context)
        .unwrap();
    WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
        .build()
        .unwrap()
}

fn invoke(w: &WebviewWindow<MockRuntime>, command: &str, body: Value) -> Result<Value, Value> {
    get_ipc_response(
        w,
        InvokeRequest {
            cmd: format!("plugin:revenuecat-native|{command}"),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(body),
            headers: tauri::http::HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .map(|body| body.deserialize().unwrap())
}

fn call(w: &WebviewWindow<MockRuntime>, method: &str, args: &Value) -> Result<Value, Value> {
    invoke(
        w,
        "call",
        json!({ "page": "p", "method": method, "args": args }),
    )
}

fn code(result: Result<Value, Value>) -> Value {
    result.unwrap_err()["code"].take()
}

#[test]
fn a_page_listens_and_stops() {
    let w = window();
    let listen = json!({ "page": "p", "event": "log", "handler": "__CHANNEL__:7" });
    assert_eq!(invoke(&w, "listen", listen), Ok(Value::Null));
    let unlisten = json!({ "page": "p", "id": 7 });
    assert_eq!(invoke(&w, "unlisten", unlisten), Ok(Value::Null));
}

#[test]
#[cfg(not(target_os = "macos"))]
fn a_desktop_without_a_store_says_so() {
    assert_eq!(
        code(call(&window(), "getOfferings", &json!({}))),
        "UNSUPPORTED_PLATFORM"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn the_mac_answers_from_swift() {
    let w = window();
    assert_eq!(
        call(&w, "isConfigured", &json!({})),
        Ok(json!({ "isConfigured": false }))
    );
    let link = json!({ "urlString": "https://example.com/không-phải" });
    assert_eq!(
        call(&w, "parseAsWebPurchaseRedemption", &link),
        Ok(json!({ "webPurchaseRedemption": null }))
    );
    // The SDK stops the app when it is used before it is configured.
    assert_eq!(code(call(&w, "getOfferings", &json!({}))), "NOT_CONFIGURED");
    assert_eq!(code(call(&w, "configure", &json!({}))), "BAD_ARGS");
    assert_eq!(
        code(call(&w, "presentPaywall", &json!({}))),
        "NOT_CONFIGURED"
    );
}
