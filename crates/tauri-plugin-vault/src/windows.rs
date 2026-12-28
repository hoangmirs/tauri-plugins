//! Windows' vault: a file in the player's Saved Games folder, and a P-256 key
//! that Windows holds and does not export.
//!
//! An uninstall of a packaged app removes its own data. The Saved Games folder
//! belongs to the person, so the file stays there, and the next install reads
//! it.

// The key calls are the C ABI of Windows. Each block says what it relies on.
#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use sha2::{Digest, Sha256};
use windows::core::{Error, Owned, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{NTE_BAD_KEYSET, NTE_NO_KEY};
use windows::Win32::Security::Cryptography::{
    BCryptDestroyKey, BCryptImportKeyPair, BCryptVerifySignature, NCryptCreatePersistedKey,
    NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey, NCryptOpenKey, NCryptOpenStorageProvider,
    NCryptSignHash, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
    BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_FLAGS, BCRYPT_KEY_HANDLE, CERT_KEY_SPEC,
    MS_KEY_STORAGE_PROVIDER, MS_PLATFORM_CRYPTO_PROVIDER, NCRYPT_FLAGS, NCRYPT_KEY_HANDLE,
    NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_SavedGames, SHGetKnownFolderPath, KF_FLAG_CREATE};

use crate::core::{Level, Native, Stored};
use crate::files;

/// P-256's signature: two numbers of 32 bytes each.
const SIG: usize = 64;

type Key = Owned<NCRYPT_KEY_HANDLE>;

#[allow(clippy::needless_pass_by_value)] // The shape `map_err` takes.
fn said(e: Error) -> String {
    format!(
        "Windows' key store refused ({:#010x}): {}",
        e.code().0,
        e.message()
    )
}

/// Windows' two key stores: the security chip, and its own files.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Chip,
    Files,
}

impl Place {
    fn level(self) -> Level {
        match self {
            Place::Chip => Level::Hardware,
            Place::Files => Level::Software,
        }
    }

    fn provider(self) -> Result<Owned<NCRYPT_PROV_HANDLE>, Error> {
        let name: PCWSTR = match self {
            Place::Chip => MS_PLATFORM_CRYPTO_PROVIDER,
            Place::Files => MS_KEY_STORAGE_PROVIDER,
        };
        let mut handle = NCRYPT_PROV_HANDLE::default();
        // SAFETY: `handle` outlives the call, and `Owned` frees it once.
        unsafe {
            NCryptOpenStorageProvider(&raw mut handle, name, 0)?;
            Ok(Owned::new(handle))
        }
    }

    /// `None` when this store holds no key under `name`.
    fn open(self, name: &HSTRING) -> Result<Option<Key>, Error> {
        let provider = self.provider()?;
        let mut handle = NCRYPT_KEY_HANDLE::default();
        // SAFETY: the provider and `handle` outlive the call, and `Owned` frees
        // the key once.
        unsafe {
            match NCryptOpenKey(
                *provider,
                &raw mut handle,
                name,
                CERT_KEY_SPEC(0),
                NCRYPT_SILENT_FLAG,
            ) {
                Ok(()) => Ok(Some(Owned::new(handle))),
                Err(e) if is_missing(e.code()) => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    fn make(self, name: &HSTRING) -> Result<Key, Error> {
        let provider = self.provider()?;
        let mut handle = NCRYPT_KEY_HANDLE::default();
        // SAFETY: as in `open`. A new key cannot be exported unless its export
        // policy says so, and none is set.
        unsafe {
            NCryptCreatePersistedKey(
                *provider,
                &raw mut handle,
                BCRYPT_ECDSA_P256_ALGORITHM,
                name,
                CERT_KEY_SPEC(0),
                NCRYPT_FLAGS(0),
            )?;
            let key = Owned::new(handle);
            NCryptFinalizeKey(*key, NCRYPT_SILENT_FLAG)?;
            Ok(key)
        }
    }
}

fn is_missing(code: HRESULT) -> bool {
    code == NTE_BAD_KEYSET || code == NTE_NO_KEY
}

fn sign(key: &Key, msg: &[u8]) -> Result<Vec<u8>, Error> {
    let hash = Sha256::digest(msg);
    let mut sig = vec![0; SIG];
    let mut len = 0;
    // SAFETY: every buffer outlives the call, and `len` says how much it wrote.
    unsafe {
        NCryptSignHash(
            **key,
            None,
            &hash,
            Some(&mut sig),
            &raw mut len,
            NCRYPT_SILENT_FLAG,
        )?;
    }
    sig.truncate(len as usize);
    Ok(sig)
}

/// The public half, as `BCryptImportKeyPair` reads it.
fn public(key: &Key) -> Result<Vec<u8>, Error> {
    let mut len = 0;
    // SAFETY: the first call only asks for the size, and the second writes at
    // most that many bytes.
    unsafe {
        NCryptExportKey(
            **key,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            None,
            None,
            &raw mut len,
            NCRYPT_SILENT_FLAG,
        )?;
        let mut blob = vec![0; len as usize];
        NCryptExportKey(
            **key,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            None,
            Some(&mut blob),
            &raw mut len,
            NCRYPT_SILENT_FLAG,
        )?;
        blob.truncate(len as usize);
        Ok(blob)
    }
}

/// Any signature that does not check out is `false`, a malformed one too.
fn verify(key: &Key, msg: &[u8], sig: &[u8]) -> Result<bool, Error> {
    let blob = public(key)?;
    let hash = Sha256::digest(msg);
    let mut handle = BCRYPT_KEY_HANDLE::default();
    // SAFETY: the buffers outlive the calls. The key is destroyed once, after
    // its last use.
    unsafe {
        BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            &raw mut handle,
            &blob,
            0,
        )
        .ok()?;
        let right = BCryptVerifySignature(handle, None, &hash, sig, BCRYPT_FLAGS(0)).is_ok();
        let _ = BCryptDestroyKey(handle);
        Ok(right)
    }
}

/// `%USERPROFILE%\Saved Games`, wherever the person moved it.
fn saved_games() -> Result<PathBuf, String> {
    // SAFETY: Windows allocates the text, and this frees it once, after the
    // copy.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_SavedGames, KF_FLAG_CREATE, None)
            .map_err(|e| format!("Windows gave no Saved Games folder: {}", e.message()))?;
        let path = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        path.map(PathBuf::from).map_err(|e| e.to_string())
    }
}

struct Side {
    /// Or why Windows gave none. Each command says it, and the app still opens.
    folder: Result<PathBuf, String>,
    /// The key's name in Windows' key stores.
    name: HSTRING,
    /// Whether this run has seen the chip's key sign. A chip that was cleared
    /// still opens its old keys, and signs with none.
    tried: Mutex<bool>,
    /// Two first calls at once make one key, not one in each place.
    making: Mutex<()>,
}

impl Side {
    /// The key and its place. The files come first: a key is made there only
    /// when the chip made none, so a chip that works again one day does not
    /// take over from the key that signed the file.
    ///
    /// A chip that cannot be asked is a chip with no key: on a computer with
    /// none, every call to it fails. Should a key be in it after all, the value
    /// reads as `restored`, and nothing is lost.
    fn key(&self) -> Result<Option<(Key, Place)>, String> {
        if let Some(key) = Place::Files.open(&self.name).map_err(said)? {
            return Ok(Some((key, Place::Files)));
        }
        let Ok(Some(key)) = Place::Chip.open(&self.name) else {
            return Ok(None);
        };
        let mut tried = self.tried.lock().unwrap_or_else(PoisonError::into_inner);
        if !*tried {
            if sign(&key, b"vault").is_err() {
                delete(key);
                return Ok(None);
            }
            *tried = true;
        }
        Ok(Some((key, Place::Chip)))
    }

    fn need(&self) -> Result<Key, String> {
        self.key()?
            .map(|(key, _)| key)
            .ok_or_else(|| "the vault has no key".to_owned())
    }

    fn make(&self) -> Result<Option<Level>, String> {
        let _one = self.making.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, place)) = self.key()? {
            return Ok(Some(place.level()));
        }
        // A key that cannot sign is no key.
        if let Ok(key) = Place::Chip.make(&self.name) {
            if sign(&key, b"vault").is_ok() {
                return Ok(Some(Level::Hardware));
            }
            delete(key);
        }
        Ok(Place::Files
            .make(&self.name)
            .is_ok()
            .then_some(Level::Software))
    }
}

/// Deletes the key from its store. The call frees the handle too, so `Owned`
/// must not free it again.
fn delete(key: Key) {
    let handle = *key;
    std::mem::forget(key);
    // SAFETY: the handle is live, and nothing uses it after this.
    let _ = unsafe { NCryptDeleteKey(handle, NCRYPT_SILENT_FLAG.0) };
}

/// `R` only lets the plugin name one managed type for every runtime, as the
/// phones' handle does.
pub struct Local<R>(Arc<Side>, PhantomData<fn() -> R>);

impl<R> Local<R> {
    /// `folder` is the app's own in Saved Games, and `id` names its key.
    pub fn new(folder: &str, id: &str) -> Result<Self, String> {
        files::check_folder(folder)?;
        let side = Side {
            folder: saved_games().map(|saves| saves.join(folder)),
            name: HSTRING::from(format!("{id}.vault")),
            tried: Mutex::new(false),
            making: Mutex::new(()),
        };
        Ok(Self(Arc::new(side), PhantomData))
    }

    /// The chip can take a moment, so every call runs off the async threads.
    async fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&Side) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let side = Arc::clone(&self.0);
        tauri::async_runtime::spawn_blocking(move || job(&side))
            .await
            .map_err(|e| e.to_string())?
    }
}

#[async_trait::async_trait]
impl<R: tauri::Runtime> Native for Local<R> {
    async fn load(&self, key: &str) -> Result<Stored, String> {
        let key = key.to_owned();
        self.run(move |s| files::load(s.folder.as_ref()?, &key))
            .await
    }

    async fn save(&self, key: &str, text: &str) -> Result<(), String> {
        let (key, text) = (key.to_owned(), text.to_owned());
        self.run(move |s| files::save(s.folder.as_ref()?, &key, &text))
            .await
    }

    async fn key_level(&self) -> Result<Option<Level>, String> {
        self.run(|s| Ok(s.key()?.map(|(_, place)| place.level())))
            .await
    }

    async fn make_key(&self) -> Result<Option<Level>, String> {
        self.run(Side::make).await
    }

    /// Windows makes no successor. A chip's key that stops signing is deleted
    /// at the next start, by `Side::key`, and the value then reads `restored`.
    async fn renew_key(&self) -> Result<Option<Level>, String> {
        Ok(None)
    }

    async fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, String> {
        let msg = msg.to_vec();
        self.run(move |s| sign(&s.need()?, &msg).map_err(said))
            .await
    }

    async fn verify(&self, msg: &[u8], sig: &[u8]) -> Result<bool, String> {
        let (msg, sig) = (msg.to_vec(), sig.to_vec());
        self.run(move |s| verify(&s.need()?, &msg, &sig).map_err(said))
            .await
    }
}

/// These run on Windows only, with its own key store.
#[cfg(test)]
mod tests {
    use super::*;

    fn side() -> (Side, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("a folder");
        let side = Side {
            folder: Ok(dir.path().to_owned()),
            name: HSTRING::from(format!("dev.hoangmirs.vault.test-{}", std::process::id())),
            tried: Mutex::new(false),
            making: Mutex::new(()),
        };
        (side, dir)
    }

    #[test]
    fn a_key_signs_and_only_its_own_signature_checks_out() {
        let (side, _dir) = side();
        assert!(side.make().expect("a key store").is_some());
        let sig = sign(&side.need().expect("a key"), b"stars").expect("a signature");
        assert_eq!(sig.len(), SIG);
        let key = side.need().expect("the same key");
        assert_eq!(verify(&key, b"stars", &sig), Ok(true));
        assert_eq!(verify(&key, b"more stars", &sig), Ok(false));
        assert_eq!(verify(&key, b"stars", b"short"), Ok(false));
        delete(key);
        assert!(side.key().expect("a key store").is_none());
    }
}
