//! Who hears the SDK's events, and what to answer when nobody does.
//!
//! Some events are questions: a paywall waits for the page before it starts a
//! purchase. A page that reloads, or never listened, cannot answer, and the
//! paywall would wait forever. So this module answers for it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use tauri::ipc::Channel;

const CUSTOMER_INFO: &str = "customerInfoUpdated";
const PROMOTED_PRODUCT: &str = "promotedProductReady";

/// A call to make on the page's behalf.
pub(crate) type Answer = (&'static str, Value);

#[derive(Clone)]
struct Listener {
    webview: String,
    event: String,
    channel: Channel<Value>,
}

struct Question {
    webview: String,
    event: String,
}

#[derive(Default)]
struct Inner {
    /// The page each webview shows. A reload brings a new id.
    pages: HashMap<String, String>,
    listeners: Vec<Listener>,
    /// Questions a page heard and has not answered, by request id.
    asked: HashMap<String, Question>,
    /// Events a later listener still needs, by name.
    kept: HashMap<String, Value>,
}

#[derive(Default)]
pub(crate) struct Events(Mutex<Inner>);

impl Events {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes which page speaks. When it replaces another page of the same
    /// webview, the old page's listeners go, and its open questions come back
    /// as the answers to give.
    pub(crate) fn enter(&self, webview: &str, page: &str) -> Vec<Answer> {
        let mut inner = self.inner();
        let old = inner.pages.insert(webview.into(), page.into());
        if old.is_none_or(|old| old == page) {
            return Vec::new();
        }
        inner.listeners.retain(|l| l.webview != webview);
        let gone: Vec<String> = inner
            .asked
            .iter()
            .filter(|(_, q)| q.webview == webview)
            .map(|(id, _)| id.clone())
            .collect();
        gone.iter()
            .filter_map(|id| {
                let question = inner.asked.remove(id)?;
                answer_for(&question.event, id, true)
            })
            .collect()
    }

    pub(crate) fn listen(&self, webview: &str, event: &str, channel: &Channel<Value>) {
        let kept = {
            let mut inner = self.inner();
            inner.listeners.push(Listener {
                webview: webview.into(),
                event: event.into(),
                channel: channel.clone(),
            });
            if event == PROMOTED_PRODUCT {
                inner.kept.remove(event)
            } else {
                inner.kept.get(event).cloned()
            }
        };
        if let Some(payload) = kept {
            let _ = channel.send(payload);
        }
    }

    pub(crate) fn unlisten(&self, webview: &str, id: u32) {
        self.inner()
            .listeners
            .retain(|l| !(l.webview == webview && l.channel.id() == id));
    }

    /// Notes a call the page makes: the answer to a question closes it, and a
    /// new configuration makes the last customer stale.
    pub(crate) fn calling(&self, method: &str, args: &Value) {
        let mut inner = self.inner();
        if let Some(id) = args.get("requestId").and_then(Value::as_str) {
            inner.asked.remove(id);
        }
        if method == "configure" {
            inner.kept.remove(CUSTOMER_INFO);
        }
    }

    /// Sends one event to every page that listens. Returns the answer to give
    /// when the event is a question and no page heard it.
    pub(crate) fn deliver(&self, event: &str, payload: &Value) -> Option<Answer> {
        let request = payload.get("requestId").and_then(Value::as_str);
        let listeners: Vec<Listener> = {
            let mut inner = self.inner();
            let heard: Vec<Listener> = inner
                .listeners
                .iter()
                .filter(|l| l.event == event)
                .cloned()
                .collect();
            // Noted before it is sent: a page may answer before `send` returns.
            if let (Some(id), Some(first)) = (request, heard.first()) {
                inner.asked.insert(
                    id.into(),
                    Question {
                        webview: first.webview.clone(),
                        event: event.into(),
                    },
                );
            }
            if event == CUSTOMER_INFO || (event == PROMOTED_PRODUCT && heard.is_empty()) {
                inner.kept.insert(event.into(), payload.clone());
            }
            heard
        };
        // Sent without the lock: a send can wait for the main thread, and the
        // main thread may wait for the lock.
        let dead: Vec<u32> = listeners
            .iter()
            .filter(|l| l.channel.send(payload.clone()).is_err())
            .map(|l| l.channel.id())
            .collect();
        let mut inner = self.inner();
        inner
            .listeners
            .retain(|l| !(l.event == event && dead.contains(&l.channel.id())));
        if dead.len() < listeners.len() {
            return None;
        }
        let id = request?;
        inner.asked.remove(id);
        answer_for(event, id, false)
    }
}

/// `reloaded` is true when a page heard the question and then went away. The
/// app wanted to decide on that purchase, so it does not start on its own.
fn answer_for(event: &str, id: &str, reloaded: bool) -> Option<Answer> {
    const NOBODY: &str = "No page answers for the app's own purchase logic";
    Some(match event {
        "onPurchaseInitiated" => (
            "resumePurchaseInitiated",
            json!({ "requestId": id, "shouldProceed": !reloaded }),
        ),
        "onPerformPurchaseRequest" => (
            "resumePurchaseLogicPurchase",
            json!({ "requestId": id, "result": "ERROR", "error": { "message": NOBODY } }),
        ),
        "onPerformRestoreRequest" => (
            "resumePurchaseLogicRestore",
            json!({ "requestId": id, "result": "ERROR", "error": { "message": NOBODY } }),
        ),
        "checkpointPaywallPresentation" => (
            "completePaywallPresentation",
            json!({ "requestId": id, "result": "NAVIGATED_BACK" }),
        ),
        "checkpointErrorDialogRequested" => (
            "resolveErrorDialog",
            json!({ "requestId": id, "type": "useDefault" }),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tauri::ipc::InvokeResponseBody;

    type Heard = Arc<Mutex<Vec<Value>>>;

    fn channel() -> (Channel<Value>, Heard) {
        let heard = Heard::default();
        let into = heard.clone();
        let channel = Channel::new(move |body| {
            if let InvokeResponseBody::Json(text) = body {
                into.lock()
                    .unwrap()
                    .push(serde_json::from_str(&text).unwrap());
            }
            Ok(())
        });
        (channel, heard)
    }

    #[test]
    fn an_event_reaches_only_its_listeners_until_they_stop() {
        let events = Events::default();
        let (a, heard_a) = channel();
        let (b, heard_b) = channel();
        let id = a.id();
        events.listen("main", "log", &a);
        events.listen("main", "paywallDismissed", &b);
        assert!(events.deliver("log", &json!({ "message": "hi" })).is_none());
        events.unlisten("main", id);
        events.deliver("log", &json!({ "message": "again" }));
        assert_eq!(*heard_a.lock().unwrap(), [json!({ "message": "hi" })]);
        assert!(heard_b.lock().unwrap().is_empty());
    }

    #[test]
    fn a_question_nobody_hears_is_answered() {
        let events = Events::default();
        let ask = |event| events.deliver(event, &json!({ "requestId": "r" })).unwrap();
        assert_eq!(
            ask("onPurchaseInitiated"),
            (
                "resumePurchaseInitiated",
                json!({ "requestId": "r", "shouldProceed": true })
            )
        );
        for event in ["onPerformPurchaseRequest", "onPerformRestoreRequest"] {
            assert_eq!(ask(event).1["result"], "ERROR");
        }
        assert_eq!(
            ask("checkpointPaywallPresentation").1["result"],
            "NAVIGATED_BACK"
        );
        assert_eq!(
            ask("checkpointErrorDialogRequested").1["type"],
            "useDefault"
        );
        assert!(events
            .deliver("log", &json!({ "requestId": "r" }))
            .is_none());
    }

    #[test]
    fn a_dead_channel_does_not_count_as_hearing() {
        let events = Events::default();
        let dead = Channel::new(|_| Err(tauri::Error::WebviewNotFound));
        events.listen("main", "onPurchaseInitiated", &dead);
        let asked = json!({ "requestId": "r" });
        assert!(events.deliver("onPurchaseInitiated", &asked).is_some());
        assert!(events.inner().listeners.is_empty());
    }

    #[test]
    fn a_reload_drops_the_listeners_and_answers_only_what_is_open() {
        let events = Events::default();
        assert!(events.enter("main", "one").is_empty());
        let (main, heard) = channel();
        let (other, heard_other) = channel();
        events.listen("main", "onPurchaseInitiated", &main);
        events.enter("other", "x");
        events.listen("other", "log", &other);
        for id in ["open", "answered"] {
            let asked = json!({ "requestId": id });
            assert!(events.deliver("onPurchaseInitiated", &asked).is_none());
        }
        events.calling(
            "resumePurchaseInitiated",
            &json!({ "requestId": "answered" }),
        );
        assert!(events.enter("main", "one").is_empty(), "the same page");
        assert_eq!(
            events.enter("main", "two"),
            [(
                "resumePurchaseInitiated",
                json!({ "requestId": "open", "shouldProceed": false })
            )]
        );
        assert!(events
            .deliver("onPurchaseInitiated", &json!({ "requestId": "next" }))
            .is_some());
        assert_eq!(heard.lock().unwrap().len(), 2);
        events.deliver("log", &json!({}));
        assert_eq!(
            heard_other.lock().unwrap().len(),
            1,
            "another webview stays"
        );
    }

    #[test]
    fn a_late_listener_gets_the_last_customer_until_a_new_configuration() {
        let events = Events::default();
        events.deliver("customerInfoUpdated", &json!({ "v": 1 }));
        events.deliver("customerInfoUpdated", &json!({ "v": 2 }));
        let (a, heard_a) = channel();
        events.listen("main", "customerInfoUpdated", &a);
        assert_eq!(*heard_a.lock().unwrap(), [json!({ "v": 2 })]);
        events.calling("configure", &json!({}));
        let (b, heard_b) = channel();
        events.listen("main", "customerInfoUpdated", &b);
        assert!(heard_b.lock().unwrap().is_empty());
    }

    #[test]
    fn a_promoted_product_waits_for_its_first_listener_only() {
        let events = Events::default();
        events.deliver("promotedProductReady", &json!({ "callId": "1" }));
        let (a, heard_a) = channel();
        let (b, heard_b) = channel();
        events.listen("main", "promotedProductReady", &a);
        events.listen("main", "promotedProductReady", &b);
        assert_eq!(heard_a.lock().unwrap().len(), 1);
        assert!(heard_b.lock().unwrap().is_empty());
    }
}
