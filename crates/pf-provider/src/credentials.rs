//! The credential store (FR-PRV-06, KQ-05): the OS credential store through `keyring` (#38),
//! target `pocket-forge/<provider>`. There is no file fallback: if the store is unavailable,
//! the provider is "not configured".

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::secret::Credentials;

/// The credential target for a provider (`pocket-forge/scenario`).
pub fn target_for(provider: &str) -> String {
    format!("pocket-forge/{provider}")
}

/// Credential store failure. The message never contains the stored values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the OS credential store is unavailable: {0}")]
pub struct StoreUnavailable(pub String);

/// Where credentials live. One entry per provider.
pub trait CredentialStore: Send + Sync {
    /// The stored credentials, or `None` if nothing is stored.
    fn load(&self) -> Result<Option<Credentials>, StoreUnavailable>;
    fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable>;
    /// Removes the entry. Idempotent.
    fn clear(&self) -> Result<(), StoreUnavailable>;
}

/// What one entry holds (the password field of the OS entry).
#[derive(Serialize, Deserialize)]
struct Stored {
    key: String,
    secret: String,
}

fn encode(c: &Credentials) -> String {
    serde_json::json!({"key": c.key.expose(), "secret": c.secret.expose()}).to_string()
}

fn decode(raw: &str) -> Option<Credentials> {
    let s: Stored = serde_json::from_str(raw).ok()?;
    (!s.key.is_empty() && !s.secret.is_empty()).then(|| Credentials::new(s.key, s.secret))
}

/// The OS credential store (Windows Credential Manager, macOS Keychain, Linux keyutils).
#[derive(Debug, Clone)]
pub struct KeyringStore {
    target: String,
    #[cfg_attr(not(windows), allow(dead_code))] // only Windows names a separate service
    service: String,
    user: String,
}

impl KeyringStore {
    /// The store for a provider (`scenario` → target `pocket-forge/scenario`).
    pub fn for_provider(provider: &str) -> Self {
        Self::with_target(&target_for(provider), provider)
    }

    /// A store with an explicit target (integration tests use a throwaway one).
    pub fn with_target(target: &str, user: &str) -> Self {
        KeyringStore {
            target: target.to_owned(),
            service: "pocket-forge".to_owned(),
            user: user.to_owned(),
        }
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    /// Windows: a Credential Manager entry whose target name is `pocket-forge/<provider>`.
    /// macOS and Linux: keyring reads a target as the keychain (or keyring) to use, and
    /// `pocket-forge/<provider>` isn't one ("invalid attribute"), so the target becomes the
    /// entry's service instead: a login-keychain item `pocket-forge/<provider>`, account `<provider>`.
    fn entry(&self) -> Result<keyring::Entry, StoreUnavailable> {
        #[cfg(windows)]
        let entry = keyring::Entry::new_with_target(&self.target, &self.service, &self.user);
        #[cfg(not(windows))]
        let entry = keyring::Entry::new(&self.target, &self.user);
        entry.map_err(|e| unavailable(&e))
    }
}

/// keyring errors can carry the attempted value in a few variants; only the kind is kept.
fn unavailable(e: &keyring::Error) -> StoreUnavailable {
    let kind = match e {
        keyring::Error::PlatformFailure(_) => "platform failure",
        keyring::Error::NoStorageAccess(_) => "no storage access",
        keyring::Error::NoEntry => "no entry",
        keyring::Error::BadEncoding(_) => "bad encoding",
        keyring::Error::TooLong(_, _) => "value too long",
        keyring::Error::Invalid(_, _) => "invalid attribute",
        keyring::Error::Ambiguous(_) => "ambiguous entry",
        _ => "unknown error",
    };
    StoreUnavailable(kind.to_owned())
}

impl CredentialStore for KeyringStore {
    fn load(&self) -> Result<Option<Credentials>, StoreUnavailable> {
        match self.entry()?.get_password() {
            Ok(raw) => {
                let c = decode(&raw);
                if c.is_none() {
                    tracing::warn!(target_name = %self.target, "credential entry is unreadable; treating it as empty");
                }
                Ok(c)
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(unavailable(&e)),
        }
    }

    fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable> {
        self.entry()?
            .set_password(&encode(credentials))
            .map_err(|e| unavailable(&e))
    }

    fn clear(&self) -> Result<(), StoreUnavailable> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(unavailable(&e)),
        }
    }
}

/// An in-memory store for tests and fixtures. `unavailable` simulates a broken OS store.
#[derive(Debug, Default)]
pub struct MemoryStore {
    raw: Mutex<Option<String>>,
    pub unavailable: AtomicBool,
}

impl MemoryStore {
    pub fn with(credentials: &Credentials) -> Self {
        let s = MemoryStore::default();
        *s.lock() = Some(encode(credentials));
        s
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.raw.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn check(&self) -> Result<(), StoreUnavailable> {
        if self.unavailable.load(Ordering::Relaxed) {
            Err(StoreUnavailable("simulated".into()))
        } else {
            Ok(())
        }
    }
}

impl CredentialStore for MemoryStore {
    fn load(&self) -> Result<Option<Credentials>, StoreUnavailable> {
        self.check()?;
        Ok(self.lock().as_deref().and_then(decode))
    }

    fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable> {
        self.check()?;
        *self.lock() = Some(encode(credentials));
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreUnavailable> {
        self.check()?;
        *self.lock() = None;
        Ok(())
    }
}

/// Reads the inner store at most once per launch (FR-PRV-40). An ad-hoc signed macOS build
/// prompts on each Keychain read of an item another build wrote (#70), so the app keeps the
/// first successful `load()` (`Some` or `None`). `save` and `clear` write through and keep the
/// cache in step. Errors are never cached, so after a Deny the next read asks again. The lock
/// is held across the inner call: two concurrent first reads give one prompt, not two.
pub struct CachedStore<S> {
    inner: S,
    /// `None` = not read yet; `Some(c)` = what the store holds.
    cache: Mutex<Option<Option<Credentials>>>,
}

impl<S: CredentialStore> CachedStore<S> {
    /// Wraps `inner` without reading it.
    pub fn new(inner: S) -> Self {
        CachedStore {
            inner,
            cache: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Option<Credentials>>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl<S: CredentialStore> CredentialStore for CachedStore<S> {
    fn load(&self) -> Result<Option<Credentials>, StoreUnavailable> {
        let mut cache = self.lock();
        if let Some(c) = cache.as_ref() {
            return Ok(c.clone());
        }
        let c = self.inner.load()?;
        *cache = Some(c.clone());
        Ok(c)
    }

    fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable> {
        let mut cache = self.lock();
        self.inner.save(credentials)?;
        *cache = Some(Some(credentials.clone()));
        Ok(())
    }

    fn clear(&self) -> Result<(), StoreUnavailable> {
        let mut cache = self.lock();
        self.inner.clear()?;
        *cache = Some(None);
        Ok(())
    }
}

impl<T: CredentialStore + ?Sized> CredentialStore for std::sync::Arc<T> {
    fn load(&self) -> Result<Option<Credentials>, StoreUnavailable> {
        (**self).load()
    }
    fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable> {
        (**self).save(credentials)
    }
    fn clear(&self) -> Result<(), StoreUnavailable> {
        (**self).clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_prv_06_target_is_pocket_forge_slash_provider() {
        assert_eq!(target_for("scenario"), "pocket-forge/scenario");
        assert_eq!(
            KeyringStore::for_provider("scenario").target(),
            "pocket-forge/scenario"
        );
    }

    #[test]
    fn fr_prv_06_memory_store_round_trip_clear_and_unavailable() {
        let s = MemoryStore::default();
        assert_eq!(s.load().unwrap(), None);
        let c = Credentials::new("k1234", "s");
        s.save(&c).unwrap();
        assert_eq!(s.load().unwrap(), Some(c));
        s.clear().unwrap();
        s.clear().unwrap();
        assert_eq!(s.load().unwrap(), None);
        s.unavailable.store(true, Ordering::Relaxed);
        assert!(s.load().is_err());
    }

    /// A memory store that counts calls to the inner store.
    #[derive(Default)]
    struct Counting {
        store: MemoryStore,
        loads: std::sync::atomic::AtomicUsize,
    }

    impl Counting {
        fn loads(&self) -> usize {
            self.loads.load(Ordering::Relaxed)
        }
    }

    impl CredentialStore for Counting {
        fn load(&self) -> Result<Option<Credentials>, StoreUnavailable> {
            self.loads.fetch_add(1, Ordering::Relaxed);
            self.store.load()
        }
        fn save(&self, credentials: &Credentials) -> Result<(), StoreUnavailable> {
            self.store.save(credentials)
        }
        fn clear(&self) -> Result<(), StoreUnavailable> {
            self.store.clear()
        }
    }

    fn cached(inner: Counting) -> CachedStore<Counting> {
        CachedStore::new(inner)
    }

    #[test]
    fn fr_prv_40_many_loads_read_the_store_once() {
        let c = Credentials::new("k1234", "s");
        let s = cached(Counting {
            store: MemoryStore::with(&c),
            ..Counting::default()
        });
        assert_eq!(s.inner.loads(), 0, "wrapping doesn't read the store");
        for _ in 0..5 {
            assert_eq!(s.load().unwrap(), Some(c.clone()));
        }
        assert_eq!(s.inner.loads(), 1);
    }

    #[test]
    fn fr_prv_40_an_empty_store_is_cached_too() {
        let s = cached(Counting::default());
        assert_eq!(s.load().unwrap(), None);
        assert_eq!(s.load().unwrap(), None);
        assert_eq!(s.inner.loads(), 1);
    }

    #[test]
    fn fr_prv_40_save_then_load_returns_the_new_value_without_a_read() {
        let s = cached(Counting::default());
        let c = Credentials::new("new-key-9876", "s2");
        s.save(&c).unwrap();
        assert_eq!(s.load().unwrap(), Some(c.clone()));
        assert_eq!(s.inner.loads(), 0);
        assert_eq!(s.inner.store.load().unwrap(), Some(c), "written through");

        // After an earlier read, a save replaces the cached value.
        let s = cached(Counting {
            store: MemoryStore::with(&Credentials::new("old-key-0001", "s")),
            ..Counting::default()
        });
        s.load().unwrap();
        let c = Credentials::new("new-key-0002", "s");
        s.save(&c).unwrap();
        assert_eq!(s.load().unwrap(), Some(c));
        assert_eq!(s.inner.loads(), 1);
    }

    #[test]
    fn fr_prv_40_clear_then_load_returns_none_without_a_read() {
        let s = cached(Counting {
            store: MemoryStore::with(&Credentials::new("k1234", "s")),
            ..Counting::default()
        });
        s.load().unwrap();
        s.clear().unwrap();
        assert_eq!(s.load().unwrap(), None);
        assert_eq!(s.inner.loads(), 1);
        assert_eq!(s.inner.store.load().unwrap(), None, "deleted through");
    }

    #[test]
    fn fr_prv_40_errors_are_not_cached() {
        let c = Credentials::new("k1234", "s");
        let s = cached(Counting {
            store: MemoryStore::with(&c),
            ..Counting::default()
        });
        s.inner.store.unavailable.store(true, Ordering::Relaxed);
        assert!(s.load().is_err());
        assert!(s.load().is_err(), "a Deny is asked again");
        assert_eq!(s.inner.loads(), 2);

        s.inner.store.unavailable.store(false, Ordering::Relaxed);
        assert_eq!(s.load().unwrap(), Some(c.clone()));
        assert_eq!(s.load().unwrap(), Some(c.clone()));
        assert_eq!(s.inner.loads(), 3);

        // A failed save or clear leaves the cache as it was.
        s.inner.store.unavailable.store(true, Ordering::Relaxed);
        assert!(s.save(&Credentials::new("other-key-1", "x")).is_err());
        assert!(s.clear().is_err());
        assert_eq!(s.load().unwrap(), Some(c));
        assert_eq!(s.inner.loads(), 3);
    }

    /// The real OS store with a throwaway target (spec §13 integration; CI runs it on Windows
    /// and macOS).
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn fr_prv_06_os_credential_store_round_trip_with_a_throwaway_target() {
        let target = format!("pocket-forge-test/{}", std::process::id());
        let store = KeyringStore::with_target(&target, "test");
        let c = Credentials::new("throwaway-key-0042", "throwaway-secret");
        store.save(&c).unwrap();
        assert_eq!(store.load().unwrap(), Some(c));
        store.clear().unwrap();
        assert_eq!(store.load().unwrap(), None);
        store.clear().unwrap();
    }
}
