//! The stored text on Windows: one file for each key, in one folder. Plain
//! file calls, so every platform's tests run it.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::core::Stored;

/// The prefix keeps a key such as `con` from naming a device, and the ending
/// keeps the file from opening in a program.
fn file(folder: &Path, key: &str) -> PathBuf {
    folder.join(format!("vault-{key}.sav"))
}

pub fn load(folder: &Path, key: &str) -> Result<Stored, String> {
    let path = file(folder, key);
    match fs::read(&path) {
        Ok(bytes) => Ok(String::from_utf8(bytes).map_or(Stored::Unreadable, Stored::Text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Stored::Missing),
        Err(_) if path.is_dir() => Ok(Stored::Unreadable),
        Err(e) => Err(format!("the file cannot be read: {e}")),
    }
}

/// Two saves at once would write one new file.
static SAVING: Mutex<()> = Mutex::new(());

/// Writes a new file and puts it in place of the old one, so a computer that
/// stops in the middle leaves one whole copy.
pub fn save(folder: &Path, key: &str, text: &str) -> Result<(), String> {
    let path = file(folder, key);
    let fresh = path.with_extension("new");
    let _one = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
    let put = || {
        fs::create_dir_all(folder)?;
        let mut out = fs::File::create(&fresh)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        drop(out);
        fs::rename(&fresh, &path)
    };
    put().map_err(|e| format!("the file cannot be written: {e}"))
}

/// A folder name is one plain name, never a path out of the saves.
pub fn check_folder(name: &str) -> Result<(), String> {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_');
    if name.is_empty()
        || !name.chars().all(plain)
        || name.starts_with('.')
        || name.ends_with(['.', ' '])
    {
        return Err(
            "a folder is letters, digits, spaces, '.', '-' or '_', with no '.' first or last"
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(stored: Stored) -> Option<String> {
        match stored {
            Stored::Text(t) => Some(t),
            Stored::Missing => None,
            Stored::Unreadable => Some("unreadable".into()),
        }
    }

    #[test]
    fn a_saved_text_comes_back_and_a_second_save_replaces_it() {
        let dir = tempfile::tempdir().expect("a folder");
        let folder = dir.path().join("Game");
        assert_eq!(text(load(&folder, "stars").expect("a read")), None);
        save(&folder, "stars", "one").expect("a write");
        save(&folder, "stars", "two").expect("a write");
        assert_eq!(
            text(load(&folder, "stars").expect("a read")),
            Some("two".into())
        );
        let names: Vec<_> = fs::read_dir(&folder)
            .expect("the folder")
            .map(|e| e.expect("a file").file_name())
            .collect();
        assert_eq!(names, ["vault-stars.sav"], "no half file stays");
    }

    #[test]
    fn a_file_that_is_no_text_is_unreadable_and_not_missing() {
        let dir = tempfile::tempdir().expect("a folder");
        fs::write(file(dir.path(), "bytes"), [0xff, 0xfe, 0x00]).expect("a write");
        fs::create_dir(file(dir.path(), "folder")).expect("a folder");
        for key in ["bytes", "folder"] {
            assert!(matches!(load(dir.path(), key), Ok(Stored::Unreadable)));
        }
    }

    #[test]
    fn a_folder_name_cannot_leave_the_saves() {
        assert!(check_folder("Recess").is_ok());
        assert!(check_folder("Two Words").is_ok());
        for bad in ["", "..", "a/b", "a\\b", "C:", ".hidden", "ends.", "ends "] {
            assert!(check_folder(bad).is_err(), "{bad:?}");
        }
    }
}
