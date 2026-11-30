//! What the plugin accepts, the same on every platform.

use tauri_plugin_keep::{
    challenge_hash, check_answer, check_challenge, check_key, check_value, mark_of, CHALLENGE_MAX,
    KEY_MAX, MARK_LEN, VALUE_MAX,
};

#[test]
fn a_short_plain_key_is_taken() {
    assert!(check_key("rachoi.kept").is_ok());
    assert!(check_key("a-b_c.1").is_ok());
}

#[test]
fn an_empty_long_or_odd_key_is_refused() {
    assert!(check_key("").is_err());
    assert!(check_key(&"k".repeat(KEY_MAX + 1)).is_err());
    assert!(check_key("has space").is_err());
    assert!(check_key("slash/key").is_err());
}

#[test]
fn a_value_up_to_the_limit_is_taken_and_a_larger_one_refused() {
    assert!(check_value(&"v".repeat(VALUE_MAX)).is_ok());
    assert!(check_value(&"v".repeat(VALUE_MAX + 1)).is_err());
}

#[test]
fn a_mark_is_32_hex_characters_and_the_same_each_time() {
    let a = mark_of("recess-mark:", "f0a1b2c3d4e5f607").expect("a mark");
    assert_eq!(a.len(), MARK_LEN);
    assert!(a
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    assert_eq!(mark_of("recess-mark:", "f0a1b2c3d4e5f607"), Some(a));
}

#[test]
fn a_mark_is_sha256_of_the_salt_and_the_raw_value() {
    // sha256("recess-mark:abc"), cut to 32 characters.
    assert_eq!(
        mark_of("recess-mark:", "abc").as_deref(),
        Some("922983888f4549dbc9f29dd064b60fce"),
    );
}

#[test]
fn another_salt_gives_another_mark_and_no_raw_value_gives_none() {
    assert_ne!(mark_of("a:", "x"), mark_of("b:", "x"));
    assert_eq!(mark_of("a:", ""), None);
}

#[test]
fn the_challenge_hash_is_base64_of_sha256() {
    // sha256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
    assert_eq!(
        challenge_hash("abc"),
        "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
    );
}

#[test]
fn an_empty_or_long_challenge_is_refused() {
    assert!(check_challenge("c:m").is_ok());
    assert!(check_challenge("").is_err());
    assert!(check_challenge(&"c".repeat(CHALLENGE_MAX + 1)).is_err());
}

#[test]
fn only_the_known_answer_shapes_pass() {
    use serde_json::json;
    assert!(check_answer(&json!({ "kind": "unavailable" })).is_ok());
    assert!(check_answer(&json!({ "kind": "integrity", "token": "t" })).is_ok());
    assert!(check_answer(&json!({ "kind": "attest", "keyId": "k", "assertion": "a" })).is_ok());
    assert!(check_answer(
        &json!({ "kind": "attest", "keyId": "k", "attestation": "x", "assertion": "a" })
    )
    .is_ok());
    assert!(check_answer(
        &json!({ "kind": "attest", "keyId": "k", "attestation": null, "assertion": "a" })
    )
    .is_err());
    assert!(check_answer(&json!({ "kind": "attest", "keyId": "k" })).is_err());
    assert!(check_answer(&json!({ "kind": "integrity" })).is_err());
    assert!(check_answer(&json!({ "kind": "error" })).is_err());
}
