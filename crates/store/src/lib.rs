//! SQLite persistence. Holds ciphertext only for secrets.

use arrone_core::{BlobStore, Result};
use rusqlite::{Connection, OptionalExtension};
use std::{path::Path, time::Duration};

/// Append only; never edit a released entry.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE secrets (name TEXT PRIMARY KEY, blob BLOB NOT NULL)",
    "CREATE TABLE journal (id INTEGER PRIMARY KEY, at TEXT NOT NULL DEFAULT (datetime('now')),
     action TEXT NOT NULL, state TEXT NOT NULL)",
];

pub struct Store(Connection);

fn text(e: rusqlite::Error) -> String {
    e.to_string()
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut db = Connection::open(path).map_err(text)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(text)?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(text)?;
        let done: u32 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(text)?;
        let latest = MIGRATIONS.len() as u32;
        if done > latest {
            return Err("database is from a newer ArrOne".into());
        }
        for sql in &MIGRATIONS[done as usize..] {
            tx.execute_batch(sql).map_err(text)?;
        }
        tx.pragma_update(None, "user_version", latest)
            .map_err(text)?;
        tx.commit().map_err(text)?;
        Ok(Self(db))
    }

    /// Append only: what ArrOne set out to change in other apps, and how it ended.
    pub fn journal(&self, action: &str, state: &str) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO journal (action, state) VALUES (?1, ?2)",
                (action, state),
            )
            .map_err(text)?;
        Ok(())
    }
}

impl BlobStore for Store {
    fn put(&self, name: &str, blob: &[u8]) -> Result<()> {
        self.0
            .execute(
                "INSERT INTO secrets VALUES (?1, ?2)
                 ON CONFLICT(name) DO UPDATE SET blob = ?2",
                (name, blob),
            )
            .map_err(text)?;
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
        self.0
            .query_row("SELECT blob FROM secrets WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(text)
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM secrets WHERE name = ?1", [name])
            .map_err(text)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_reopen_and_refuses_newer_database() {
        let path = std::env::temp_dir().join(format!("arrone-store-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        store.put("a", b"1").unwrap();
        store.put("a", b"2").unwrap();
        // A database from before the journal is upgraded without losing secrets.
        store.0.execute_batch("DROP TABLE journal").unwrap();
        store.0.pragma_update(None, "user_version", 1).unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        store.journal("link x", "running").unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.get("a").unwrap().unwrap(), b"2");
        store.delete("a").unwrap();
        assert!(store.get("a").unwrap().is_none());
        store.0.pragma_update(None, "user_version", 99).unwrap();
        drop(store);
        assert!(Store::open(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
