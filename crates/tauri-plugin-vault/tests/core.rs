//! The vault's states, over a native that keeps everything in memory.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use tauri_plugin_vault::core::{
    check_key, check_value, message, read, write, Level, Native, State, Stored, KEY_MAX, VALUE_MAX,
};

#[derive(Default)]
struct Inner {
    saved: HashMap<String, String>,
    unreadable: HashSet<String>,
    key: Option<Level>,
    /// The number of the key that signs. Each new key takes the next one.
    generation: u32,
    /// The older keys that `renew_key` kept: they verify and no longer sign.
    older: Vec<u32>,
    /// The keys that are there, verify, and refuse to sign.
    worn: HashSet<u32>,
    /// How many more times `sign` fails before the key signs again.
    refusals: u32,
    cannot_make_key: bool,
    cannot_renew_key: bool,
    failing: HashSet<&'static str>,
}

#[derive(Default)]
struct Fake(Mutex<Inner>);

impl Fake {
    fn saved(&self, key: &str) -> String {
        self.0.lock().unwrap().saved[key].clone()
    }

    fn put(&self, key: &str, text: &str) {
        self.0.lock().unwrap().saved.insert(key.into(), text.into());
    }

    fn lose_key(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.key = None;
        inner.older.clear();
    }

    /// The key that signs now stops signing. It still verifies.
    fn wear_key(&self) {
        let mut inner = self.0.lock().unwrap();
        let worn = inner.generation;
        inner.worn.insert(worn);
    }

    fn generation(&self) -> u32 {
        self.0.lock().unwrap().generation
    }

    fn with(&self, change: impl FnOnce(&mut Inner)) {
        change(&mut self.0.lock().unwrap());
    }
}

fn fake_signature(generation: u32, msg: &[u8]) -> Vec<u8> {
    [format!("sig:{generation}:").as_bytes(), msg].concat()
}

#[async_trait::async_trait]
impl Native for Fake {
    async fn load(&self, key: &str) -> Result<Stored, String> {
        let inner = self.0.lock().unwrap();
        if inner.failing.contains("load") {
            return Err("load failed".into());
        }
        if inner.unreadable.contains(key) {
            return Ok(Stored::Unreadable);
        }
        Ok(inner
            .saved
            .get(key)
            .map_or(Stored::Missing, |t| Stored::Text(t.clone())))
    }

    async fn save(&self, key: &str, text: &str) -> Result<(), String> {
        if self.0.lock().unwrap().failing.contains("save") {
            return Err("save failed".into());
        }
        self.put(key, text);
        Ok(())
    }

    async fn key_level(&self) -> Result<Option<Level>, String> {
        let inner = self.0.lock().unwrap();
        if inner.failing.contains("key_level") {
            return Err("key level failed".into());
        }
        Ok(inner.key)
    }

    async fn make_key(&self) -> Result<Option<Level>, String> {
        let mut inner = self.0.lock().unwrap();
        if inner.failing.contains("make_key") {
            return Err("make key failed".into());
        }
        if inner.cannot_make_key {
            return Ok(None);
        }
        if inner.key.is_none() {
            inner.key = Some(Level::Software);
            inner.generation += 1;
        }
        Ok(inner.key)
    }

    async fn renew_key(&self) -> Result<Option<Level>, String> {
        let mut inner = self.0.lock().unwrap();
        if inner.failing.contains("renew_key") {
            return Err("renew key failed".into());
        }
        if inner.key.is_none() {
            return Ok(None);
        }
        // As the platforms do: a key that signs after all stays.
        if !inner.failing.contains("sign") && !inner.worn.contains(&inner.generation) {
            return Ok(inner.key);
        }
        // A new key is kept only when it signs.
        if inner.cannot_renew_key || inner.failing.contains("sign") {
            return Ok(None);
        }
        let replaced = inner.generation;
        inner.older.push(replaced);
        inner.generation += 1;
        // As Android does: the next key is never made in StrongBox.
        if inner.key == Some(Level::Strongbox) {
            inner.key = Some(Level::Hardware);
        }
        Ok(inner.key)
    }

    async fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, String> {
        let mut inner = self.0.lock().unwrap();
        if inner.refusals > 0 {
            inner.refusals -= 1;
            return Err("sign failed".into());
        }
        if inner.failing.contains("sign") || inner.worn.contains(&inner.generation) {
            return Err("sign failed".into());
        }
        Ok(fake_signature(inner.generation, msg))
    }

    async fn verify(&self, msg: &[u8], sig: &[u8]) -> Result<bool, String> {
        let inner = self.0.lock().unwrap();
        if inner.failing.contains("verify") {
            return Err("verify failed".into());
        }
        Ok(std::iter::once(&inner.generation)
            .chain(&inner.older)
            .any(|&made| sig == fake_signature(made, msg)))
    }
}

fn edit_value(fake: &Fake, key: &str, value: &str) {
    let mut envelope: serde_json::Value = serde_json::from_str(&fake.saved(key)).unwrap();
    envelope["value"] = value.into();
    fake.put(key, &envelope.to_string());
}

#[tokio::test]
async fn nothing_stored_reads_empty() {
    let fake = Fake::default();
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Empty);
    assert_eq!(got.value, None);
}

#[tokio::test]
async fn a_written_value_reads_back_verified() {
    let fake = Fake::default();
    assert_eq!(
        write(&fake, "wallet", r#"{"stars":5}"#).await.unwrap(),
        State::Verified
    );
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Verified);
    assert_eq!(got.value.as_deref(), Some(r#"{"stars":5}"#));
}

#[tokio::test]
async fn a_changed_value_reads_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    edit_value(&fake, "wallet", "5000");
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Tampered);
    assert_eq!(got.value.as_deref(), Some("5000"));
}

#[tokio::test]
async fn a_value_moved_to_another_key_reads_tampered() {
    let fake = Fake::default();
    write(&fake, "a", "5").await.unwrap();
    fake.put("b", &fake.saved("a"));
    let got = read(&fake, "b").await.unwrap();
    assert_eq!(got.state, State::Tampered);
    assert_eq!(got.value.as_deref(), Some("5"));
}

#[tokio::test]
async fn a_broken_shape_reads_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();

    fake.put("wallet", "not json");
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Tampered);
    assert_eq!(got.value.as_deref(), Some("not json"));

    fake.put("wallet", r#"{"v":2,"value":"5","sig":"AAAA"}"#);
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);

    fake.put("wallet", r#"{"v":1,"value":"5"}"#);
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);

    fake.put("wallet", r#"{"v":1,"value":"5","sig":"not base64!"}"#);
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);

    fake.with(|i| {
        i.unreadable.insert("wallet".into());
    });
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Tampered);
    assert_eq!(got.value, None);
}

#[tokio::test]
async fn a_value_without_its_key_reads_restored_and_is_signed_again() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.lose_key();

    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Restored);
    assert_eq!(got.value.as_deref(), Some("5"));

    let again = read(&fake, "wallet").await.unwrap();
    assert_eq!(again.state, State::Verified);
    assert_eq!(again.value.as_deref(), Some("5"));
}

#[tokio::test]
async fn a_device_without_a_key_stores_unsigned() {
    let fake = Fake::default();
    fake.with(|i| i.cannot_make_key = true);
    assert_eq!(write(&fake, "wallet", "5").await.unwrap(), State::Unsigned);
    assert!(!fake.saved("wallet").contains("sig"));
    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Unsigned);
    assert_eq!(got.value.as_deref(), Some("5"));
}

#[tokio::test]
async fn a_signed_value_on_a_device_that_lost_its_key_for_good_reads_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.lose_key();
    fake.with(|i| i.cannot_make_key = true);
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);
}

#[tokio::test]
async fn a_failing_primitive_is_an_error_not_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();

    fake.with(|i| {
        i.failing.insert("load");
    });
    assert!(read(&fake, "wallet").await.is_err());
    fake.with(|i| {
        i.failing.remove("load");
    });

    fake.with(|i| {
        i.failing.insert("key_level");
    });
    assert!(read(&fake, "wallet").await.is_err());
    fake.with(|i| {
        i.failing.remove("key_level");
    });

    fake.with(|i| {
        i.failing.insert("verify");
    });
    assert!(read(&fake, "wallet").await.is_err());
    fake.with(|i| {
        i.failing.remove("verify");
    });

    fake.with(|i| {
        i.failing.insert("save");
        i.failing.insert("sign");
        i.failing.insert("make_key");
    });
    assert!(write(&fake, "wallet", "6").await.is_err());
    fake.with(|i| {
        i.failing.remove("save");
        i.failing.remove("sign");
    });
    assert!(write(&fake, "wallet", "6").await.is_ok());
    fake.lose_key();
    assert!(read(&fake, "wallet").await.is_err());
}

#[tokio::test]
async fn a_device_where_no_key_signs_after_a_lost_key_is_an_error_and_the_next_read_is_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.lose_key();
    fake.with(|i| {
        i.failing.insert("sign");
    });
    assert!(read(&fake, "wallet").await.is_err());
    fake.with(|i| {
        i.failing.remove("sign");
    });
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);
}

#[tokio::test]
async fn a_failed_save_after_a_new_key_is_an_error_and_the_next_read_is_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.lose_key();
    fake.with(|i| {
        i.failing.insert("save");
    });
    assert!(read(&fake, "wallet").await.is_err());
    fake.with(|i| {
        i.failing.remove("save");
    });
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Tampered);
}

#[test]
fn the_message_names_the_key() {
    assert_ne!(message("a", "x"), message("b", "x"));
    assert!(message("a", "x").starts_with(b"vault/1\0"));
    assert_eq!(message("a", "x"), b"vault/1\0a\0x".to_vec());
}

#[test]
fn keys_and_values_follow_keeps_rules() {
    assert!(check_key("rachoi.wallet").is_ok());
    assert!(check_key("a-b_c.1").is_ok());
    assert!(check_key("").is_err());
    assert!(check_key(&"k".repeat(KEY_MAX + 1)).is_err());
    assert!(check_key("has space").is_err());
    assert!(check_key("slash/key").is_err());

    assert!(check_value(&"v".repeat(VALUE_MAX)).is_ok());
    assert!(check_value(&"v".repeat(VALUE_MAX + 1)).is_err());
}

/// A key that is there, verifies, and refuses to sign once refused every later
/// write, while the value it had signed still read `Verified`: a device then
/// read one old wallet for ever. Now the refusal makes the next key.
#[tokio::test]
async fn a_key_that_stops_signing_gets_a_successor_and_the_write_reads_back_verified() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.wear_key();

    assert_eq!(write(&fake, "wallet", "6").await, Ok(State::Verified));
    assert_eq!(fake.generation(), 2);
    let start = read(&fake, "wallet").await.unwrap();
    assert_eq!(start.state, State::Verified);
    assert_eq!(start.value.as_deref(), Some("6"));

    // The successor signs from now on, and no write makes another.
    assert_eq!(write(&fake, "wallet", "7").await, Ok(State::Verified));
    assert_eq!(fake.generation(), 2);
    assert_eq!(
        read(&fake, "wallet").await.unwrap().value.as_deref(),
        Some("7")
    );
}

/// One key signs every name. A value the older key signed, and that nobody
/// wrote since, must not turn `Tampered` because another name needed a new key.
#[tokio::test]
async fn a_value_the_older_key_signed_still_reads_verified_after_its_successor() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    write(&fake, "token", "abc").await.unwrap();
    fake.wear_key();
    write(&fake, "wallet", "6").await.unwrap();

    let token = read(&fake, "token").await.unwrap();
    assert_eq!(token.state, State::Verified);
    assert_eq!(token.value.as_deref(), Some("abc"));
}

/// One refusal is no reason for a new key: a store under load refuses once,
/// and two writes at once would else each make a key for the same refusal.
#[tokio::test]
async fn a_key_that_refuses_once_and_signs_again_gets_no_successor() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.with(|i| i.refusals = 1);

    assert_eq!(write(&fake, "wallet", "6").await, Ok(State::Verified));
    assert_eq!(fake.generation(), 1);
    let start = read(&fake, "wallet").await.unwrap();
    assert_eq!(start.state, State::Verified);
    assert_eq!(start.value.as_deref(), Some("6"));
}

#[tokio::test]
async fn a_strongbox_key_that_stops_signing_gets_a_successor_outside_strongbox() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.with(|i| i.key = Some(Level::Strongbox));
    fake.wear_key();
    write(&fake, "wallet", "6").await.unwrap();
    assert_eq!(fake.key_level().await, Ok(Some(Level::Hardware)));
}

/// What the finding of 2026-12-27 saw on every device, and what is left on one
/// that cannot make another key: the write is an error, never a weaker store,
/// and the stored value stays `Verified`.
#[tokio::test]
async fn a_device_that_cannot_make_a_successor_fails_the_write_and_keeps_the_old_value() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.wear_key();
    fake.with(|i| i.cannot_renew_key = true);
    for newer in ["6", "7"] {
        assert_eq!(
            write(&fake, "wallet", newer).await,
            Err("sign failed".to_owned())
        );
        let start = read(&fake, "wallet").await.unwrap();
        assert_eq!(start.state, State::Verified);
        assert_eq!(start.value.as_deref(), Some("5"));
    }
    assert_eq!(fake.generation(), 1);
}

/// The write can stop after the new key and before the new value is stored: no
/// key signs, the save fails, or the app is killed. The stored value is one the
/// app wrote, so it must read `Verified`, never `Tampered`: a tampered vault
/// wins over the app's mirror, and the wallet would go back.
#[tokio::test]
async fn a_write_that_stops_after_the_new_key_leaves_the_stored_value_verified() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.wear_key();

    fake.with(|i| {
        i.failing.insert("save");
    });
    assert_eq!(
        write(&fake, "wallet", "6").await,
        Err("save failed".to_owned())
    );
    assert_eq!(fake.generation(), 2);
    let start = read(&fake, "wallet").await.unwrap();
    assert_eq!(start.state, State::Verified);
    assert_eq!(start.value.as_deref(), Some("5"));

    fake.with(|i| {
        i.failing.remove("save");
        i.failing.insert("sign");
    });
    assert!(write(&fake, "wallet", "6").await.is_err());
    assert_eq!(fake.generation(), 2, "a key that does not sign is not kept");
    let start = read(&fake, "wallet").await.unwrap();
    assert_eq!(start.state, State::Verified);
    assert_eq!(start.value.as_deref(), Some("5"));

    fake.with(|i| {
        i.failing.remove("sign");
    });
    assert_eq!(write(&fake, "wallet", "6").await, Ok(State::Verified));
    let start = read(&fake, "wallet").await.unwrap();
    assert_eq!(start.state, State::Verified);
    assert_eq!(start.value.as_deref(), Some("6"));
}

#[tokio::test]
async fn a_key_store_that_fails_to_make_the_successor_is_an_error_that_names_both() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.wear_key();
    fake.with(|i| {
        i.failing.insert("renew_key");
    });
    assert_eq!(
        write(&fake, "wallet", "6").await,
        Err("sign failed, and no new key: renew key failed".to_owned())
    );
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Verified);
}

/// Only a key that refuses to sign gets a successor. A stored value that a
/// person broke reads `Tampered`, whatever the key does: it never makes a key,
/// never becomes an error, and is never signed again.
#[tokio::test]
async fn a_broken_stored_value_makes_no_new_key_and_stays_tampered() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    edit_value(&fake, "wallet", "5000");
    let edited = fake.saved("wallet");

    for worn in [false, true] {
        if worn {
            fake.wear_key();
        }
        let got = read(&fake, "wallet").await.unwrap();
        assert_eq!(got.state, State::Tampered);
        assert_eq!(got.value.as_deref(), Some("5000"));
        assert_eq!(fake.generation(), 1);
        assert_eq!(fake.saved("wallet"), edited);
    }
}

/// After a reinstall the first key the device makes may be one that does not
/// sign, as a `StrongBox` key on some phones. The read still ends `Restored`.
#[tokio::test]
async fn a_new_key_that_does_not_sign_gets_a_successor_within_the_same_read() {
    let fake = Fake::default();
    write(&fake, "wallet", "5").await.unwrap();
    fake.lose_key();
    fake.with(|i| {
        i.worn.insert(2);
    });

    let got = read(&fake, "wallet").await.unwrap();
    assert_eq!(got.state, State::Restored);
    assert_eq!(got.value.as_deref(), Some("5"));
    assert_eq!(fake.generation(), 3);
    assert_eq!(read(&fake, "wallet").await.unwrap().state, State::Verified);
}
