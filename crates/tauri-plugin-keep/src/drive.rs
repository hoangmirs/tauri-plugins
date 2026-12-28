//! The cloud copy in `OneDrive`, apart from the calls themselves, so every
//! platform's tests run it. `src/windows.rs` makes the calls.
//!
//! The copy is one file for each name, in the folder `OneDrive` gives the app.
//! The player can open that folder, so the text is scrambled with a key the app
//! carries. That stops a text editor. It is no secret from a person who takes
//! the app apart.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The first characters of a file, and the version of its shape.
const HEAD: &str = "keep1:";
const SEAL: usize = 32;

/// The item of `name`, with its tag and a link to its text.
pub fn item_url(name: &str) -> String {
    format!("https://graph.microsoft.com/v1.0/me/drive/special/approot:/{name}.sav")
}

/// Where the text of `name` is written. With no tag the app saw no copy, so
/// one that is there now must refuse the write.
pub fn write_url(name: &str, tag: Option<&str>) -> String {
    let url = format!("{}:/content", item_url(name));
    if tag.is_some() {
        url
    } else {
        format!("{url}?@microsoft.graph.conflictBehavior=fail")
    }
}

fn hash(parts: &[&[u8]]) -> [u8; SEAL] {
    let mut h = Sha256::new();
    for part in parts {
        h.update(part);
    }
    h.finalize().into()
}

/// The seal of a text under one name: a text moved to another name, or changed
/// by one letter, has another.
fn seal(salt: &str, name: &str, text: &[u8]) -> [u8; SEAL] {
    let key = hash(&[b"cloud\0", salt.as_bytes()]);
    hash(&[&key, name.as_bytes(), b"\0", text])
}

/// Adds the stream that `salt` and the seal make. Twice gives the text back.
fn stream(salt: &str, seal: &[u8], text: &mut [u8]) {
    for (i, block) in text.chunks_mut(SEAL).enumerate() {
        let pad = hash(&[
            b"stream\0",
            salt.as_bytes(),
            seal,
            &(i as u64).to_le_bytes(),
        ]);
        for (b, p) in block.iter_mut().zip(pad) {
            *b ^= p;
        }
    }
}

pub fn scramble(salt: &str, name: &str, text: &str) -> String {
    let seal = seal(salt, name, text.as_bytes());
    let mut body = text.as_bytes().to_vec();
    stream(salt, &seal, &mut body);
    format!(
        "{HEAD}{}",
        STANDARD.encode([seal.as_slice(), &body].concat())
    )
}

/// `None` for a file that this app did not write as it stands.
pub fn unscramble(salt: &str, name: &str, file: &str) -> Option<String> {
    let bytes = STANDARD.decode(file.trim().strip_prefix(HEAD)?).ok()?;
    let (mark, body) = bytes.split_at_checked(SEAL)?;
    let mut text = body.to_vec();
    stream(salt, mark, &mut text);
    if seal(salt, name, &text) != mark {
        return None;
    }
    String::from_utf8(text).ok()
}

/// `{ value, tag }` of a copy. A changed file is a copy with no text: the app
/// reads it as an erased one, and its tag lets the next save replace it.
pub fn read_of(salt: &str, name: &str, tag: &str, file: &str) -> Value {
    json!({ "value": unscramble(salt, name, file), "tag": tag })
}

/// The tag and the text's link, from an item.
pub fn item_of(body: &str) -> Result<(String, String), String> {
    let item: Value = serde_json::from_str(body).map_err(|e| format!("cloud: {e}"))?;
    let text = |k: &str| item.get(k).and_then(Value::as_str).map(str::to_owned);
    text("eTag")
        .zip(text("@microsoft.graph.downloadUrl"))
        .ok_or_else(|| "cloud: the item has no tag or no text".to_owned())
}

/// The tag of the copy a save wrote.
pub fn tag_of(body: &str) -> Result<String, String> {
    let item: Value = serde_json::from_str(body).map_err(|e| format!("cloud: {e}"))?;
    item.get("eTag")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "cloud: the save gave no tag".to_owned())
}

/// Why a call failed, in the words the cloud commands promise.
pub fn refusal(status: i32) -> String {
    let word = match status {
        // The next call asks Windows for a new token.
        401 | 408 | 429 | 500..=506 | 508..=599 => "offline",
        409 | 412 => "conflict",
        413 => "too large",
        507 => "full",
        _ => return format!("cloud: OneDrive answered {status}"),
    };
    format!("{word}: OneDrive answered {status}")
}

/// The same for a save. A copy that is gone changed too: read again.
pub fn write_refusal(status: i32) -> String {
    refusal(if status == 404 { 412 } else { status })
}

/// The account, in the words `account_of` reads, from `WebTokenRequestStatus`
/// by its number.
pub fn account(status: i32) -> &'static str {
    match status {
        0 => "available",
        // The player closed the screen, or has to see it first.
        1 | 3 => "noAccount",
        // This Windows has no account screen of Microsoft's.
        4 => "none",
        _ => "wait",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALT: &str = "app:";

    #[test]
    fn a_text_comes_back_and_no_word_of_it_shows() {
        let long = "sao vàng ".repeat(500);
        for text in ["", "{\"stars\":12}", long.as_str()] {
            let file = scramble(SALT, "player", text);
            assert_eq!(unscramble(SALT, "player", &file).as_deref(), Some(text));
            assert!(!file.contains("stars"));
        }
    }

    #[test]
    fn a_changed_file_a_moved_one_and_another_apps_have_no_text() {
        let file = scramble(SALT, "player", "{\"stars\":12}");
        let mut bytes = STANDARD.decode(&file[HEAD.len()..]).expect("base64");
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        let changed = format!("{HEAD}{}", STANDARD.encode(bytes));
        assert_eq!(unscramble(SALT, "player", &changed), None);
        assert_eq!(unscramble(SALT, "other", &file), None);
        assert_eq!(unscramble("else:", "player", &file), None);
        for odd in ["", "{\"stars\":12}", "keep1:", "keep1:AAAA", "keep1:%"] {
            assert_eq!(unscramble(SALT, "player", odd), None, "{odd:?}");
        }
        assert_eq!(
            read_of(SALT, "player", "t1", &changed),
            json!({ "value": null, "tag": "t1" }),
            "the tag lets the next save replace it"
        );
    }

    #[test]
    fn a_first_save_refuses_a_copy_that_is_there() {
        assert!(write_url("a", None)
            .ends_with("/a.sav:/content?@microsoft.graph.conflictBehavior=fail"));
        assert!(write_url("a", Some("t")).ends_with("/a.sav:/content"));
    }

    #[test]
    fn an_item_needs_its_tag_and_its_link() {
        let body = json!({ "eTag": "t", "@microsoft.graph.downloadUrl": "https://x" }).to_string();
        assert_eq!(item_of(&body), Ok(("t".into(), "https://x".into())));
        assert!(item_of("{\"eTag\":\"t\"}").is_err());
        assert_eq!(tag_of("{\"eTag\":\"t\"}"), Ok("t".into()));
        assert!(tag_of("{}").is_err());
    }

    #[test]
    fn each_refusal_starts_with_the_word_the_app_reads() {
        for (status, word) in [
            (401, "offline"),
            (409, "conflict"),
            (412, "conflict"),
            (413, "too large"),
            (429, "offline"),
            (503, "offline"),
            (507, "full"),
            (403, "cloud: "),
        ] {
            assert!(refusal(status).starts_with(word), "{status}");
        }
        assert!(write_refusal(404).starts_with("conflict"));
    }

    #[test]
    fn a_token_is_in_and_a_screen_to_see_first_is_out() {
        let words: Vec<_> = (0..=5).map(|s| crate::account_of(account(s))).collect();
        assert_eq!(words, ["in", "out", "wait", "out", "none", "wait"]);
    }
}
