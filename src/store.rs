//! Zero-knowledge SQLite WAL blind envelope + BLAKE3 blob store with disk quota enforcement.

use std::path::Path;

use atlify_sync::{SqliteMigration, open_and_migrate};
use rusqlite::{Connection, params};
use thiserror::Error;

use crate::proto::EnvelopeRef;

const MIGRATIONS: &[SqliteMigration] = &[SqliteMigration {
    version: 1,
    sql: "
        CREATE TABLE authorized_peers (
            endpoint_id TEXT PRIMARY KEY,
            label TEXT NOT NULL DEFAULT '',
            added_at_ms INTEGER NOT NULL
        );
        CREATE TABLE envelopes (
            local_seq INTEGER PRIMARY KEY AUTOINCREMENT,
            app TEXT NOT NULL,
            namespace TEXT NOT NULL,
            envelope_hash BLOB NOT NULL,
            ciphertext BLOB NOT NULL,
            size_bytes INTEGER NOT NULL,
            UNIQUE(app, namespace, envelope_hash)
        );
        CREATE INDEX idx_envelopes_ns_seq ON envelopes(app, namespace, local_seq);
        CREATE TABLE blobs (
            hash BLOB PRIMARY KEY,
            app TEXT NOT NULL,
            data BLOB NOT NULL,
            size_bytes INTEGER NOT NULL,
            last_access_ms INTEGER NOT NULL
        );
    ",
}];

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sync/migration error: {0}")]
    Sync(#[from] atlify_sync::SyncError),
    #[error("sqlite error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("storage quota exceeded ({used_bytes} + {incoming_bytes} > {quota_bytes} bytes)")]
    QuotaExceeded {
        used_bytes: u64,
        incoming_bytes: u64,
        quota_bytes: u64,
    },
}

#[derive(Debug, Clone)]
pub struct NodeStats {
    pub authorized_peers: u64,
    pub envelope_count: u64,
    pub blob_count: u64,
    pub total_bytes: u64,
    pub quota_bytes: u64,
}

pub struct HeimStore {
    conn: Connection,
    quota_bytes: u64,
}

impl HeimStore {
    pub fn open(path: &Path, quota_bytes: u64) -> Result<Self, StoreError> {
        let conn = open_and_migrate(path, MIGRATIONS)?;
        Ok(Self { conn, quota_bytes })
    }

    pub fn allow_peer(
        &self,
        endpoint_id: &str,
        label: &str,
        now_ms: u64,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO authorized_peers (endpoint_id, label, added_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(endpoint_id) DO UPDATE SET label = excluded.label",
            params![endpoint_id, label, now_ms as i64],
        )?;
        Ok(())
    }

    pub fn is_peer_allowed(&self, endpoint_id: &str) -> Result<bool, StoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM authorized_peers WHERE endpoint_id = ?1",
            params![endpoint_id],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn total_bytes(&self) -> Result<u64, StoreError> {
        let env_bytes: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM envelopes",
            [],
            |r| r.get(0),
        )?;
        let blob_bytes: i64 =
            self.conn
                .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM blobs", [], |r| {
                    r.get(0)
                })?;
        Ok((env_bytes + blob_bytes).max(0) as u64)
    }

    pub fn put_envelope(
        &self,
        app: &str,
        namespace: &str,
        envelope_hash: &[u8; 32],
        ciphertext: &[u8],
    ) -> Result<u64, StoreError> {
        if let Ok(existing_seq) = self.conn.query_row(
            "SELECT local_seq FROM envelopes WHERE app = ?1 AND namespace = ?2 AND envelope_hash = ?3",
            params![app, namespace, &envelope_hash[..]],
            |r| r.get::<_, i64>(0),
        ) {
            return Ok(existing_seq as u64);
        }

        let used = self.total_bytes()?;
        let incoming = ciphertext.len() as u64;
        if used.saturating_add(incoming) > self.quota_bytes {
            return Err(StoreError::QuotaExceeded {
                used_bytes: used,
                incoming_bytes: incoming,
                quota_bytes: self.quota_bytes,
            });
        }

        self.conn.execute(
            "INSERT INTO envelopes (app, namespace, envelope_hash, ciphertext, size_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                app,
                namespace,
                &envelope_hash[..],
                ciphertext,
                incoming as i64
            ],
        )?;
        Ok(self.conn.last_insert_rowid() as u64)
    }

    pub fn list_since(
        &self,
        app: &str,
        namespace: &str,
        after_seq: u64,
        limit: u32,
    ) -> Result<Vec<EnvelopeRef>, StoreError> {
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT local_seq, envelope_hash FROM envelopes
             WHERE app = ?1 AND namespace = ?2 AND local_seq > ?3
             ORDER BY local_seq ASC LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![app, namespace, after_seq as i64, cap], |r| {
            let seq: i64 = r.get(0)?;
            let h: Vec<u8> = r.get(1)?;
            let mut arr = [0u8; 32];
            if h.len() == 32 {
                arr.copy_from_slice(&h);
            }
            Ok(EnvelopeRef {
                local_seq: seq as u64,
                envelope_hash: arr,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn get_envelope(
        &self,
        app: &str,
        namespace: &str,
        envelope_hash: &[u8; 32],
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT ciphertext FROM envelopes WHERE app = ?1 AND namespace = ?2 AND envelope_hash = ?3",
        )?;
        let mut rows = stmt.query(params![app, namespace, &envelope_hash[..]])?;
        if let Some(r) = rows.next()? {
            Ok(Some(r.get(0)?))
        } else {
            Ok(None)
        }
    }

    pub fn put_blob(&self, app: &str, data: &[u8], now_ms: u64) -> Result<[u8; 32], StoreError> {
        let hash = *blake3::hash(data).as_bytes();
        if self.has_blob(&hash)? {
            self.conn.execute(
                "UPDATE blobs SET last_access_ms = ?1 WHERE hash = ?2",
                params![now_ms as i64, &hash[..]],
            )?;
            return Ok(hash);
        }

        let used = self.total_bytes()?;
        let incoming = data.len() as u64;
        if used.saturating_add(incoming) > self.quota_bytes {
            return Err(StoreError::QuotaExceeded {
                used_bytes: used,
                incoming_bytes: incoming,
                quota_bytes: self.quota_bytes,
            });
        }

        self.conn.execute(
            "INSERT INTO blobs (hash, app, data, size_bytes, last_access_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&hash[..], app, data, incoming as i64, now_ms as i64],
        )?;
        Ok(hash)
    }

    pub fn has_blob(&self, hash: &[u8; 32]) -> Result<bool, StoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM blobs WHERE hash = ?1",
            params![&hash[..]],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn get_blob(&self, hash: &[u8; 32], now_ms: u64) -> Result<Option<Vec<u8>>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT data FROM blobs WHERE hash = ?1")?;
        let mut rows = stmt.query(params![&hash[..]])?;
        if let Some(r) = rows.next()? {
            let data: Vec<u8> = r.get(0)?;
            let _ = self.conn.execute(
                "UPDATE blobs SET last_access_ms = ?1 WHERE hash = ?2",
                params![now_ms as i64, &hash[..]],
            );
            Ok(Some(data))
        } else {
            Ok(None)
        }
    }

    pub fn stats(&self) -> Result<NodeStats, StoreError> {
        let authorized_peers: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM authorized_peers", [], |r| r.get(0))?;
        let envelope_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM envelopes", [], |r| r.get(0))?;
        let blob_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM blobs", [], |r| r.get(0))?;
        Ok(NodeStats {
            authorized_peers: authorized_peers.max(0) as u64,
            envelope_count: envelope_count.max(0) as u64,
            blob_count: blob_count.max(0) as u64,
            total_bytes: self.total_bytes()?,
            quota_bytes: self.quota_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_blind_envelopes_blobs_and_enforces_quota() {
        let dir = tempfile::tempdir().unwrap();
        let store = HeimStore::open(&dir.path().join("heim.sqlite"), 1024).unwrap();
        store.allow_peer("peer-1", "kompakt", 1000).unwrap();
        assert!(store.is_peer_allowed("peer-1").unwrap());
        assert!(!store.is_peer_allowed("stranger").unwrap());

        let h1 = *blake3::hash(b"ct-1").as_bytes();
        let seq1 = store
            .put_envelope("skriv", "default", &h1, b"ct-1")
            .unwrap();
        assert_eq!(seq1, 1);
        // Idempotent duplicate returns same local_seq
        assert_eq!(
            store
                .put_envelope("skriv", "default", &h1, b"ct-1")
                .unwrap(),
            1
        );

        let list = store.list_since("skriv", "default", 0, 10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            store
                .get_envelope("skriv", "default", &h1)
                .unwrap()
                .unwrap(),
            b"ct-1"
        );

        let bh = store.put_blob("lytt", b"mp3-bytes", 2000).unwrap();
        assert!(store.has_blob(&bh).unwrap());
        assert_eq!(store.get_blob(&bh, 3000).unwrap().unwrap(), b"mp3-bytes");

        // Exceeding quota fails cleanly
        let huge = vec![0u8; 2048];
        assert!(matches!(
            store.put_blob("lytt", &huge, 4000),
            Err(StoreError::QuotaExceeded { .. })
        ));
    }
}
