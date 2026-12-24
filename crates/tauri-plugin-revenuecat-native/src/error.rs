use serde::Serialize;
use serde_json::Value;

/// What a failed call rejects with. `code` is `RevenueCat`'s own error number as
/// a string, or a name from this plugin such as `UNSUPPORTED_PLATFORM`.
/// `info` is the SDK's error as `RevenueCat`'s other hybrid SDKs send it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Error {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub info: Value,
}

impl Error {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            info: Value::Null,
        }
    }

    pub(crate) fn bridge(message: impl std::fmt::Display) -> Self {
        Self::new("BRIDGE_ERROR", message.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// Reads `{ "ok": … }` or `{ "error": { code, message, info } }`. Swift and
/// Kotlin answer in this envelope because Tauri's own rejection keeps no data,
/// and gives it a different shape on each phone.
#[cfg_attr(not(any(mobile, target_os = "macos", test)), allow(dead_code))]
pub(crate) fn open(mut envelope: Value) -> Result<Value, Error> {
    if let Some(error) = envelope.get_mut("error") {
        let text = |key: &str| error.get(key).and_then(Value::as_str).map(str::to_owned);
        let code = text("code").unwrap_or_else(|| "BRIDGE_ERROR".into());
        let message = text("message").unwrap_or_default();
        let info = error.get_mut("info").map(Value::take).unwrap_or_default();
        return Err(Error {
            code,
            message,
            info,
        });
    }
    envelope
        .get_mut("ok")
        .map(Value::take)
        .ok_or_else(|| Error::bridge("The native side answered in an unknown shape"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_envelope_opens_to_its_value_or_its_error() {
        assert_eq!(open(json!({ "ok": { "a": 1 } })), Ok(json!({ "a": 1 })));
        assert_eq!(open(json!({ "ok": null })), Ok(Value::Null));
        let error = open(json!({ "error": {
            "code": "1", "message": "Cancelled", "info": { "userCancelled": true }
        } }))
        .unwrap_err();
        assert_eq!(error.code, "1");
        assert_eq!(error.info, json!({ "userCancelled": true }));
        assert_eq!(open(json!({})).unwrap_err().code, "BRIDGE_ERROR");
    }
}
