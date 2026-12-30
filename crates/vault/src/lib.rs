//! Secrets at rest and redaction.

mod redact;
pub use redact::redact;

use arrone_core::{BlobStore, Cipher, Result, Secret, SecretStore};

/// The blob store only ever sees what the cipher produced.
pub struct Vault<S, C> {
    store: S,
    cipher: C,
}

impl<S: BlobStore, C: Cipher> Vault<S, C> {
    pub fn new(store: S, cipher: C) -> Self {
        Self { store, cipher }
    }
}

impl<S: BlobStore, C: Cipher> SecretStore for Vault<S, C> {
    fn set(&self, name: &str, secret: &Secret) -> Result<()> {
        let sealed = self.cipher.seal(secret.expose().as_bytes())?;
        self.store.put(name, &sealed)
    }

    fn secret(&self, name: &str) -> Result<Option<Secret>> {
        let Some(sealed) = self.store.get(name)? else {
            return Ok(None);
        };
        let plain = self.cipher.open(&sealed)?;
        let text = String::from_utf8(plain).map_err(|_| "secret is not text".to_string())?;
        Ok(Some(Secret::new(text)))
    }

    fn remove(&self, name: &str) -> Result<()> {
        self.store.delete(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    #[derive(Default)]
    struct Memory(RefCell<HashMap<String, Vec<u8>>>);

    impl BlobStore for &Memory {
        fn put(&self, name: &str, blob: &[u8]) -> Result<()> {
            self.0.borrow_mut().insert(name.into(), blob.into());
            Ok(())
        }
        fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.0.borrow().get(name).cloned())
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }

    struct Flip;

    impl Cipher for Flip {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
            Ok(plain.iter().map(|b| !b).collect())
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>> {
            self.seal(sealed)
        }
    }

    #[test]
    fn stores_only_sealed_bytes() {
        let memory = Memory::default();
        let vault = Vault::new(&memory, Flip);
        vault.set("sonarr", &Secret::new("sekret")).unwrap();
        assert_ne!(memory.0.borrow()["sonarr"], b"sekret");
        assert_eq!(vault.secret("sonarr").unwrap().unwrap().expose(), "sekret");
        vault.remove("sonarr").unwrap();
        assert!(vault.secret("sonarr").unwrap().is_none());
    }
}
