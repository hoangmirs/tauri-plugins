//! `app_receipt` reads the signed receipt of the app download. Each place
//! that lists the commands must name it, or a webview cannot reach it.

const BUILD: &str = include_str!("../build.rs");
const LIB: &str = include_str!("../src/lib.rs");
const BRIDGE: &str = include_str!("../macos/Bridge.swift");
const PERMISSIONS: &str = include_str!("../permissions/default.toml");
const IOS: &str = include_str!("../ios/Sources/PurchasePlugin.swift");
const STORE: &str = include_str!("../ios/Sources/Store.swift");

#[test]
fn app_receipt_is_a_command() {
    assert!(BUILD.contains("\"app_receipt\""), "build.rs COMMANDS");
    let lists: Vec<&str> = LIB
        .split("generate_handler![")
        .skip(1)
        .map(|rest| rest.split(']').next().unwrap_or_default())
        .collect();
    assert_eq!(lists.len(), 2, "src/lib.rs has two handler lists");
    for list in lists {
        assert!(list.contains("app_receipt"), "a handler list in src/lib.rs");
    }
    assert!(
        BRIDGE.contains("case \"appReceipt\":"),
        "macos/Bridge.swift"
    );
    assert!(
        PERMISSIONS.contains("\"allow-app-receipt\""),
        "permissions/default.toml"
    );
    assert!(
        IOS.contains("func appReceipt(_ invoke: Invoke)"),
        "iOS plugin"
    );
}

#[test]
fn the_receipt_never_asks_the_player_to_sign_in() {
    assert!(STORE.contains("AppTransaction.shared"));
    assert!(
        !STORE.contains("AppTransaction.refresh"),
        "refresh can open a sign-in sheet"
    );
}

#[cfg(target_os = "macos")]
mod mock_app {
    use std::collections::BTreeMap;

    use serde_json::{json, Value};
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
    use tauri::utils::acl::resolved::{Resolved, ResolvedCommand};
    use tauri::utils::acl::ExecutionContext;
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    /// A program with no App Store signature has no receipt: the answer is a
    /// null `jws`, never an error.
    #[test]
    fn an_unsigned_program_answers_a_null_jws() {
        let mut resolved = Resolved::default();
        resolved.allowed_commands.insert(
            "plugin:purchase|app_receipt".into(),
            vec![ResolvedCommand {
                context: ExecutionContext::Local,
                windows: vec!["*".parse().unwrap()],
                ..ResolvedCommand::default()
            }],
        );
        let mut context = mock_context(noop_assets());
        *context.runtime_authority_mut() =
            tauri::ipc::RuntimeAuthority::new(BTreeMap::new(), resolved);
        let app = mock_builder()
            .plugin(tauri_plugin_purchase::init())
            .build(context)
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let answer = get_ipc_response(
            &window,
            InvokeRequest {
                cmd: "plugin:purchase|app_receipt".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(json!({})),
                headers: tauri::http::HeaderMap::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|r| r.deserialize::<Value>().unwrap());
        assert_eq!(answer, Ok(json!({ "jws": null })));
    }
}
