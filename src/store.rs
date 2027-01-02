//! Zero-knowledge SQLite WAL blind envelope + BLAKE3 blob store with disk quota enforcement.

use std::path::Path;

use atlify_sync::{SqliteMigration, open_and_migrate};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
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
},SqliteMigration {
 version:2,
 sql:"
 CREATE TABLE home(id INTEGER PRIMARY KEY CHECK(id=1),owner TEXT,challenge BLOB,until_ms INTEGER);
 CREATE TABLE devices(id TEXT PRIMARY KEY);
 CREATE TABLE collections(app TEXT NOT NULL,scope TEXT NOT NULL,PRIMARY KEY(app,scope));
 CREATE TABLE grants(endpoint TEXT PRIMARY KEY,device TEXT NOT NULL REFERENCES devices(id),
 app TEXT NOT NULL,scope TEXT NOT NULL,writable INTEGER NOT NULL,parcel BLOB,expires INTEGER NOT NULL,active INTEGER NOT NULL,UNIQUE(device,app,scope));
 CREATE INDEX grants_by_group ON grants(device);
 ",
},SqliteMigration {
 version:3,
 sql:"
 ALTER TABLE devices ADD COLUMN issuer TEXT;
 ALTER TABLE devices ADD COLUMN companion INTEGER NOT NULL DEFAULT 0;
 ALTER TABLE home ADD COLUMN recovery TEXT;
 ALTER TABLE home ADD COLUMN primary_endpoint TEXT;
 ",
},SqliteMigration {
 version:4,
 sql:"
 ALTER TABLE devices ADD COLUMN kind TEXT NOT NULL DEFAULT 'legacy';
 ",
}];

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sync/migration error: {0}")]
    Sync(#[from] atlify_sync::SyncError),
    #[error("sqlite error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("scoped home requires an owner approval")]
    Scoped,
    #[error("envelope hash already stored with different ciphertext")]
    EnvelopeConflict,
    #[error("storage quota exceeded ({used_bytes} + {incoming_bytes} > {quota_bytes} bytes)")]
    QuotaExceeded {
        used_bytes: u64,
        incoming_bytes: u64,
        quota_bytes: u64,
    },
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NodeStats {
    pub schema_version: u8,
    pub authorized_peers: u64,
    pub envelope_count: u64,
    pub blob_count: u64,
    pub total_bytes: u64,
    pub quota_bytes: u64,
}

pub struct HeimStore {
    pub(crate) conn: Connection,
    pub(crate) quota_bytes: u64,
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
        let changed = self.conn.execute(
            "INSERT INTO authorized_peers (endpoint_id, label, added_at_ms)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (SELECT 1 FROM home)
             ON CONFLICT(endpoint_id) DO UPDATE SET label = excluded.label",
            params![endpoint_id, label, now_ms as i64],
        )?;
        if changed == 0 {
            return Err(StoreError::Scoped);
        }
        Ok(())
    }

    pub fn revoke_peer(path: &Path, endpoint_id: &str) -> Result<bool, StoreError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        if conn.table_exists(None, "grants")?
            && conn.execute("DELETE FROM grants WHERE endpoint=?1", [endpoint_id])? > 0
        {
            return Ok(true);
        }
        Ok(conn.execute(
            "DELETE FROM authorized_peers WHERE endpoint_id = ?1",
            [endpoint_id],
        )? > 0)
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
        let existing = self
            .conn
            .query_row(
                "SELECT local_seq, ciphertext = ?4 FROM envelopes
             WHERE app = ?1 AND namespace = ?2 AND envelope_hash = ?3",
                params![app, namespace, &envelope_hash[..], ciphertext],
                |r| Ok((r.get::<_, u64>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((seq, same)) = existing {
            return if same {
                Ok(seq)
            } else {
                Err(StoreError::EnvelopeConflict)
            };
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
        let rows = stmt.query_map(
            params![
                app,
                namespace,
                i64::try_from(after_seq).unwrap_or(i64::MAX),
                cap
            ],
            |r| {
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
            },
        )?;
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

    /// One consistent snapshot, without initializing a node, migrating the DB,
    /// or reading labels, keys, namespace names or application data.
    pub fn read_stats(path: &Path, quota_bytes: u64) -> Result<NodeStats, StoreError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let peers = if conn.table_exists(None, "grants")? {
            "(SELECT COUNT(*) FROM authorized_peers)+(SELECT COUNT(DISTINCT device) FROM grants WHERE active=1)"
        } else {
            "(SELECT COUNT(*) FROM authorized_peers)"
        };
        Ok(conn.query_row(
            &format!(
                "SELECT {peers},
                    (SELECT COUNT(*) FROM envelopes),
                    (SELECT COUNT(*) FROM blobs),
                    (SELECT COALESCE(SUM(size_bytes), 0) FROM envelopes)
                    + (SELECT COALESCE(SUM(size_bytes), 0) FROM blobs)"
            ),
            [],
            |row| {
                Ok(NodeStats {
                    schema_version: 1,
                    authorized_peers: row.get(0)?,
                    envelope_count: row.get(1)?,
                    blob_count: row.get(2)?,
                    total_bytes: row.get(3)?,
                    quota_bytes,
                })
            },
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_read_only_and_revoke_is_visible_to_the_running_node() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("heim.sqlite");
        assert!(HeimStore::read_stats(&path, 128).is_err());
        assert!(!path.exists());
        let node = HeimStore::open(&path, 128).unwrap();
        node.allow_peer("p", "private label", 1).unwrap();
        node.put_envelope("a", "one", &[0; 32], b"x").unwrap();
        node.put_blob("a", b"yz", 1).unwrap();
        let s = HeimStore::read_stats(&path, 128).unwrap();
        assert_eq!(
            (
                s.total_bytes,
                s.envelope_count,
                s.blob_count,
                s.authorized_peers
            ),
            (3, 1, 1, 1)
        );
        assert!(HeimStore::revoke_peer(&path, "p").unwrap());
        assert!(!node.is_peer_allowed("p").unwrap());
        assert!(!HeimStore::revoke_peer(&path, "p").unwrap());
    }

    #[test]
    fn retries_cannot_replace_or_alias_different_envelopes() {
        let dir = tempfile::tempdir().unwrap();
        let node = HeimStore::open(&dir.path().join("db"), 2).unwrap();
        let hash = [1; 32];
        node.put_envelope("app", "one", &hash, b"x").unwrap();
        node.put_envelope("app", "two", &hash, b"y").unwrap();
        assert!(matches!(
            node.put_envelope("app", "one", &hash, b"z"),
            Err(StoreError::EnvelopeConflict)
        ));
        assert_eq!(node.put_envelope("app", "one", &hash, b"x").unwrap(), 1);
        assert!(
            node.list_since("app", "one", u64::MAX, 5)
                .unwrap()
                .is_empty()
        );
    }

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
