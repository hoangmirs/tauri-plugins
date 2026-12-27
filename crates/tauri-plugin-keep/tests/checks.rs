//! What the plugin accepts, the same on every platform.

use tauri_plugin_keep::{
    challenge_hash, check_answer, check_challenge, check_key, check_value, mark_of, signed_text,
    CHALLENGE_MAX, KEY_MAX, MARK_LEN, VALUE_MAX,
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
    assert!(check_challenge("c").is_ok());
    assert!(check_challenge(&"c".repeat(CHALLENGE_MAX)).is_ok());
    assert!(check_challenge("").is_err());
    assert!(check_challenge(&"c".repeat(CHALLENGE_MAX + 1)).is_err());
}

#[test]
fn a_challenge_that_already_holds_a_mark_is_refused() {
    let refused = check_challenge("c:922983888f4549dbc9f29dd064b60fce").unwrap_err();
    assert!(refused.contains("no ':'"), "{refused}");
    assert!(check_challenge(":").is_err());
}

#[test]
fn the_signed_text_is_the_challenge_a_colon_and_the_mark() {
    // The servers hash exactly `challenge:mark`; any other text fails there.
    assert_eq!(
        signed_text("Zm9vYmFy", "922983888f4549dbc9f29dd064b60fce"),
        "Zm9vYmFy:922983888f4549dbc9f29dd064b60fce"
    );
    assert_eq!(
        challenge_hash(&signed_text("abc", "def")),
        challenge_hash("abc:def")
    );
}

#[test]
fn only_the_known_answer_shapes_pass() {
    use serde_json::json;
    assert!(check_answer(&json!({ "kind": "unavailable" }), false).is_ok());
    assert!(check_answer(&json!({ "kind": "integrity", "token": "t" }), false).is_ok());
    assert!(check_answer(
        &json!({ "kind": "attest", "keyId": "k", "assertion": "a" }),
        false
    )
    .is_ok());
    assert!(check_answer(
        &json!({ "kind": "attest", "keyId": "k", "attestation": "x", "assertion": "a" }),
        false
    )
    .is_ok());
    assert!(check_answer(
        &json!({ "kind": "attest", "keyId": "k", "attestation": null, "assertion": "a" }),
        false
    )
    .is_err());
    assert!(check_answer(&json!({ "kind": "attest", "keyId": "k" }), false).is_err());
    assert!(check_answer(&json!({ "kind": "integrity" }), false).is_err());
    assert!(check_answer(&json!({ "kind": "error" }), false).is_err());
}

#[test]
fn a_fresh_proof_without_the_attestation_is_refused() {
    use serde_json::json;
    // A server that lost the first answer can check nothing in an assertion alone.
    let bare = json!({ "kind": "attest", "keyId": "k", "assertion": "a" });
    assert!(check_answer(&bare, true).is_err());
    let whole = json!({ "kind": "attest", "keyId": "k", "attestation": "x", "assertion": "a" });
    assert!(check_answer(&whole, true).is_ok());
    // Android and the platforms with no check have no key to make again.
    assert!(check_answer(&json!({ "kind": "integrity", "token": "t" }), true).is_ok());
    assert!(check_answer(&json!({ "kind": "unavailable" }), true).is_ok());
}

#[test]
fn a_cloud_name_is_a_record_name_cloudkit_takes() {
    use tauri_plugin_keep::{check_cloud_name, CLOUD_NAME_MAX};
    assert!(check_cloud_name("players").is_ok());
    assert!(check_cloud_name("kept-0f3a9c2e7b6d4a18").is_ok());
    assert!(check_cloud_name(&"n".repeat(CLOUD_NAME_MAX)).is_ok());
    assert!(check_cloud_name("").is_err());
    assert!(check_cloud_name(&"n".repeat(CLOUD_NAME_MAX + 1)).is_err());
    assert!(check_cloud_name("has space").is_err());
    // CloudKit keeps names that start with an underscore for itself.
    assert!(check_cloud_name("_kept").is_err());
}

#[test]
fn a_cloud_value_past_the_limit_is_refused_as_too_large() {
    use tauri_plugin_keep::{check_cloud_value, CLOUD_VALUE_MAX};
    assert!(check_cloud_value(&"v".repeat(CLOUD_VALUE_MAX)).is_ok());
    let refused = check_cloud_value(&"v".repeat(CLOUD_VALUE_MAX + 1)).unwrap_err();
    assert!(refused.starts_with("too large"), "{refused}");
}

#[test]
fn each_account_status_becomes_in_wait_or_out() {
    use tauri_plugin_keep::account_of;
    assert_eq!(account_of("available"), "in");
    assert_eq!(account_of("temporarilyUnavailable"), "wait");
    assert_eq!(account_of("couldNotDetermine"), "wait");
    assert_eq!(account_of("noAccount"), "out");
    assert_eq!(account_of("restricted"), "out");
    // A Mac copy signed with no CloudKit entitlement has no cloud at all.
    assert_eq!(account_of("none"), "none");
    // A status a later system adds must never let the app write.
    assert_eq!(account_of("somethingNew"), "wait");
}

#[test]
fn only_a_read_with_a_value_and_its_tag_or_neither_passes() {
    use serde_json::json;
    use tauri_plugin_keep::check_cloud_read;
    assert!(check_cloud_read(&json!({ "value": null, "tag": null })).is_ok());
    assert!(check_cloud_read(&json!({ "value": "{}", "tag": "t1" })).is_ok());
    // A record with no text yet still has a tag: the next write must carry it.
    assert!(check_cloud_read(&json!({ "value": null, "tag": "t1" })).is_ok());
    assert!(check_cloud_read(&json!({ "value": "{}", "tag": null })).is_err());
    assert!(check_cloud_read(&json!({ "value": 3, "tag": "t1" })).is_err());
    assert!(check_cloud_read(&json!({})).is_err());
}
