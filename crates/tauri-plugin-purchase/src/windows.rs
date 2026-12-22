//! The Microsoft Store, through `Windows.Services.Store`. It answers only an
//! app that has its identity from the Store: a dev build gets an error.

// Handing the Store its window is a COM call. The block says what it relies on.
#![allow(unsafe_code)]

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::oneshot;
use windows::core::{Interface, Result as Win, GUID, HRESULT, HSTRING};
use windows::Services::Store::{
    StoreContext, StoreProduct, StoreProductQueryResult, StorePurchaseResult,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows_collections::IIterable;
use windows_future::IAsyncOperation;

use crate::microsoft::{self, Item};

const DURABLE: &str = "Durable";
/// A consumable whose fulfilment the app reports: "developer-managed" in
/// Partner Center.
const CONSUMABLE: &str = "UnmanagedConsumable";

type Reply = Result<Value, String>;

#[allow(clippy::needless_pass_by_value)] // The shape `map_err` takes.
fn said(e: windows::core::Error) -> String {
    format!("The store refused ({:#010x}): {}", e.code().0, e.message())
}

/// The answer of a query carries its own error, beside the call's.
fn passed(error: Win<HRESULT>) -> Result<(), String> {
    error.and_then(HRESULT::ok).map_err(said)
}

/// The app's window, as a number that can cross threads.
fn window<R: Runtime>(app: &AppHandle<R>) -> Result<isize, String> {
    let window = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next())
        .ok_or("the app has no window")?;
    Ok(window.hwnd().map_err(|e| e.to_string())?.0 as isize)
}

/// The Store's object. In a desktop app it needs the window before its first
/// call: without it, calls fail or answer wrong data.
fn store(window: isize) -> Win<StoreContext> {
    let store = StoreContext::GetDefault()?;
    // SAFETY: the handle is the app's own window, which lives as long as the
    // app, and the Store only reads it.
    unsafe {
        store
            .cast::<IInitializeWithWindow>()?
            .Initialize(HWND(window as *mut _))?;
    }
    Ok(store)
}

fn kinds(names: &[&str]) -> IIterable<HSTRING> {
    names
        .iter()
        .map(|n| HSTRING::from(*n))
        .collect::<Vec<_>>()
        .into()
}

fn item(product: &StoreProduct) -> Win<Item> {
    Ok(Item {
        id: product.InAppOfferToken()?.to_string(),
        store_id: product.StoreId()?.to_string(),
        price: product.Price()?.FormattedPrice()?.to_string(),
    })
}

fn listed(result: &StoreProductQueryResult) -> Result<Vec<StoreProduct>, String> {
    passed(result.ExtendedError())?;
    result
        .Products()
        .and_then(|all| all.into_iter().map(|pair| pair.Value()).collect())
        .map_err(said)
}

/// Every add-on of the app.
async fn add_ons(store: &StoreContext) -> Result<Vec<Item>, String> {
    // A line of its own: the list of kinds cannot cross threads, and an await may.
    let asked = store.GetAssociatedStoreProductsAsync(&kinds(&[DURABLE, CONSUMABLE]));
    let result = asked.map_err(said)?.await.map_err(said)?;
    listed(&result)?
        .iter()
        .map(item)
        .collect::<Win<_>>()
        .map_err(said)
}

async fn add_on(store: &StoreContext, id: &str) -> Result<Item, String> {
    add_ons(store)
        .await?
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| format!("The store has no product {id}"))
}

/// The add-ons this account holds a licence for. Windows keeps the licences on
/// the computer, so this works offline. A refunded one is not in it.
async fn licences(store: &StoreContext) -> Result<Vec<Item>, String> {
    let app = store
        .GetAppLicenseAsync()
        .map_err(said)?
        .await
        .map_err(said)?;
    let read = || -> Win<Vec<Item>> {
        let mut held = Vec::new();
        for pair in app.AddOnLicenses()? {
            let licence = pair.Value()?;
            if licence.IsActive()? {
                held.push(Item {
                    id: licence.InAppOfferToken()?.to_string(),
                    store_id: microsoft::product_of(&licence.SkuStoreId()?.to_string()).to_owned(),
                    price: String::new(),
                });
            }
        }
        Ok(held)
    };
    read().map_err(said)
}

/// What the Store itself says this account owns, over the network.
async fn collection(store: &StoreContext) -> Result<Vec<Item>, String> {
    let asked = store.GetUserCollectionAsync(&kinds(&[DURABLE]));
    let result = asked.map_err(said)?.await.map_err(said)?;
    listed(&result)?
        .iter()
        .filter(|p| p.IsInUserCollection().unwrap_or(false))
        .map(item)
        .collect::<Win<_>>()
        .map_err(said)
}

/// A purchase made elsewhere may have no licence here yet, so the Store's list
/// counts too. A Store that cannot be asked hides nothing the computer knows.
async fn restore(store: &StoreContext, ids: &[String]) -> Reply {
    let there = collection(store).await;
    let mut held = licences(store).await?;
    match there {
        Ok(more) => held.extend(more),
        Err(e) if held.is_empty() => return Err(e),
        Err(_) => {}
    }
    Ok(microsoft::owned(ids, &held))
}

/// Opens the purchase window. The Store wants that call on the main thread.
async fn window_for<R: Runtime>(
    app: &AppHandle<R>,
    window: isize,
    store_id: &str,
) -> Result<StorePurchaseResult, String> {
    let (tx, rx) = oneshot::channel::<Win<IAsyncOperation<StorePurchaseResult>>>();
    let store_id = HSTRING::from(store_id);
    app.run_on_main_thread(move || {
        // The command was dropped, so nobody waits for the answer.
        let _ = tx.send(store(window).and_then(|s| s.RequestPurchaseAsync(&store_id)));
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|_| "The store did not answer".to_owned())?
        .map_err(said)?
        .await
        .map_err(said)
}

async fn buy<R: Runtime>(app: &AppHandle<R>, id: &str, consumable: bool) -> Reply {
    let window = window(app)?;
    let item = add_on(&store(window).map_err(said)?, id).await?;
    let result = window_for(app, window, &item.store_id).await?;
    let state = microsoft::purchase_state(result.Status().map_err(said)?.0);
    Ok(microsoft::bought(state, consumable, &item.store_id))
}

async fn finish(store: &StoreContext, id: &str, tx: &str) -> Reply {
    let item = add_on(store, id).await?;
    let result = store
        .ReportConsumableFulfillmentAsync(
            &HSTRING::from(item.store_id),
            1,
            GUID::from_u128(microsoft::tracking(tx)),
        )
        .map_err(said)?
        .await
        .map_err(said)?;
    microsoft::finished(result.Status().map_err(said)?.0)
}

/// The two keys that name this player to the app's own server, made from the
/// server's tickets. The Store answers an empty key when nobody is signed in.
async fn keys(store: &StoreContext, tickets: &Value) -> Reply {
    let ticket = |name: &str| {
        tickets
            .get(name)
            .and_then(Value::as_str)
            .map(HSTRING::from)
            .ok_or_else(|| format!("keys needs the ticket for {name}"))
    };
    // The app has no accounts of its own to name.
    let nobody = HSTRING::new();
    let collections = store
        .GetCustomerCollectionsIdAsync(&ticket("collections")?, &nobody)
        .map_err(said)?
        .await
        .map_err(said)?;
    let purchase = store
        .GetCustomerPurchaseIdAsync(&ticket("purchase")?, &nobody)
        .map_err(said)?
        .await
        .map_err(said)?;
    if collections.is_empty() || purchase.is_empty() {
        return Err("The store made no key: nobody is signed in to it".into());
    }
    Ok(json!({ "collections": collections.to_string(), "purchase": purchase.to_string() }))
}

fn ids(args: &Value) -> Vec<String> {
    let ids = args.get("ids").and_then(Value::as_array);
    ids.into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

pub async fn ask<R: Runtime>(app: &AppHandle<R>, method: &str, args: Value) -> Reply {
    let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
    if method == "buy" {
        let consumable = args.get("consumable").and_then(Value::as_bool);
        return buy(app, text("id"), consumable.unwrap_or(false)).await;
    }
    let store = store(window(app)?).map_err(said)?;
    let ids = ids(&args);
    match method {
        "products" => Ok(microsoft::products(&ids, &add_ons(&store).await?)),
        "owned" => Ok(microsoft::owned(&ids, &licences(&store).await?)),
        "restore" => restore(&store, &ids).await,
        "finish" => finish(&store, text("id"), text("tx")).await,
        "keys" => keys(&store, &args["tickets"]).await,
        // An empty list would read as "nothing is open".
        "unfinished" => Err("This store tells only a server what is open: see `keys`".into()),
        _ => Err(format!("no command {method}")),
    }
}
