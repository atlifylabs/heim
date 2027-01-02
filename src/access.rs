//! Owner-mediated enrollment. Only the authenticated endpoint may collect
//! its encrypted parcel. The node never receives a collection key.
use crate::store::HeimStore;
use anyhow::{Result, bail, ensure};
use atlify_identity::now_epoch_ms;
use iroh::{
    EndpointId,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

pub const ACCESS: &[u8] = b"/atlify/heim/access/1";
pub const SCOPED: &[u8] = b"/atlify/heim/replica/2";
const WINDOW: u64 = 300_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub endpoint: String,
    pub app: String,
    pub scope: String,
    pub write: bool,
    pub fresh: bool,
    pub parcel: Vec<u8>,
}
#[derive(Serialize, Deserialize)]
pub enum Operation {
    Claim {
        token: String,
        group: String,
        grants: Vec<Grant>,
    },
    Approve {
        group: String,
        expires: u64,
        grants: Vec<Grant>,
    },
    Enroll {
        group: String,
        expires: u64,
        phone: bool,
        grants: Vec<Grant>,
    },
    Health,
    Link {
        group: String,
        expires: u64,
        app: String,
        endpoint: String,
        scope: String,
    },
    Roster {
        after: String,
    },
    Protect {
        recovery: String,
        primary: String,
    },
    Restore {
        owner: String,
        primary: String,
        group: String,
    },
    CheckOwner {
        primary: String,
    },
    Collect,
    Confirm,
    Revoke {
        group: String,
    },
}
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub enum Reply {
    Ok,
    Health {
        used: u64,
        quota: u64,
        records: u64,
        recovery: bool,
    },
    Waiting,
    Devices(Vec<(String, String)>),
    Parcel(Vec<u8>),
    Denied,
}

fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
fn valid_endpoint(value: &str) -> bool {
    value
        .parse::<EndpointId>()
        .is_ok_and(|id| id.to_string() == value)
}

impl HeimStore {
    pub fn scoped_mode(&self) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM home)", [], |r| r.get(0))?)
    }
    pub fn activate(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO home(id) SELECT 1
             WHERE NOT EXISTS (SELECT 1 FROM authorized_peers)
             AND NOT EXISTS (SELECT 1 FROM blobs)
             AND NOT EXISTS (SELECT 1 FROM envelopes)",
            [],
        )?;
        ensure!(
            self.scoped_mode()?,
            "use an empty node to enable scoped access"
        );
        Ok(())
    }
    pub fn setup(&self, now: u64) -> Result<String> {
        let token = blake3::Hash::from_bytes(rand::random())
            .to_hex()
            .to_string();
        let digest = blake3::hash(token.as_bytes());
        ensure!(
            self.conn.execute(
                "UPDATE home SET challenge=?1,until_ms=?2 WHERE id=1 AND owner IS NULL",
                params![digest.as_bytes().as_slice(), now + WINDOW]
            )? == 1,
            "home already claimed or scoped mode disabled"
        );
        Ok(token)
    }
    pub fn access(&mut self, remote: &str, op: Operation, now: u64) -> Result<Reply> {
        let quota = self.quota_bytes;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let owner: Option<String> =
            tx.query_row("SELECT owner FROM home WHERE id=1", [], |r| r.get(0))?;
        let admin = owner.as_deref() == Some(remote);
        let managed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM grants g JOIN home h ON g.endpoint=h.primary_endpoint
             WHERE g.app='heim' AND g.active=1)",
            [],
            |r| r.get(0),
        )?;
        // Delegation is an explicit grant and cannot be inferred from a device name.
        let console: bool = managed && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM grants g JOIN devices d ON g.device=d.id
             WHERE g.endpoint=?1 AND g.active=1 AND g.app='heim' AND d.kind='desktop' AND g.writable=0)",
            [remote],|r|r.get(0))?;
        let mut kind = "legacy";
        let mut pending = None;
        let mut companion = false;
        let reply = match op {
            Operation::Claim {
                token,
                group,
                grants,
            } => {
                ensure!(hex(&token) && owner.is_none());
                let digest = blake3::hash(token.as_bytes());
                ensure!(tx.execute("UPDATE home SET owner=?1,challenge=NULL,until_ms=NULL WHERE id=1 AND owner IS NULL AND challenge=?2 AND until_ms>?3 AND until_ms<=?4",params![remote,digest.as_bytes().as_slice(),now,now+WINDOW])?==1);
                let first = grants
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("empty claim"))?;
                ensure!(first.fresh && first.write);
                if first.app == "heim" {
                    ensure!(grants.len() == 1);
                }
                tx.execute(
                    "UPDATE home SET primary_endpoint=?1 WHERE id=1",
                    [&first.endpoint],
                )?;
                pending = Some((group, 0, grants));
                Reply::Ok
            }
            Operation::Approve {
                group,
                expires,
                grants,
            } => {
                ensure!(!managed && expires > now && expires <= now + WINDOW);
                if !admin {
                    // Only an explicitly linked local phone app can issue a
                    // single desktop grant for its own existing collection.
                    ensure!(grants.len() == 1);
                    let target = &grants[0];
                    ensure!(!target.fresh && (target.app != "lytt" || !target.write));
                    ensure!(tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM grants g JOIN devices d ON g.device=d.id
                         WHERE d.companion=1 AND g.endpoint=?1 AND g.active=1 AND g.writable=1
                         AND g.app=?2 AND g.scope=?3)",
                        params![remote, target.app, target.scope],
                        |r| r.get::<_, bool>(0)
                    )?);
                }
                pending = Some((group, expires, grants));
                Reply::Ok
            }
            Operation::Health => {
                ensure!(admin || console);
                let (used,records,recovery)=tx.query_row(
                    "SELECT coalesce(sum(size_bytes),0),count(*),(SELECT recovery IS NOT NULL FROM home WHERE id=1) FROM envelopes",
                    [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
                Reply::Health {
                    used,
                    quota,
                    records,
                    recovery,
                }
            }
            Operation::Enroll {
                group,
                expires,
                phone,
                grants,
            } => {
                ensure!(managed && admin && expires > now && expires <= now + WINDOW);
                ensure!(!grants.is_empty() && grants.len() <= 12 && (!phone || grants.len() == 1));
                for (i, g) in grants.iter().enumerate() {
                    ensure!(!g.fresh && !grants[..i].iter().any(|e| e.app == g.app));
                    ensure!(match g.app.as_str() {
                        "heim" => !phone && !g.write,
                        "lytt" => g.write == phone,
                        "skriv" => g.write,
                        "ark" => !phone && g.write,
                        "lytt-media" => g.write,
                        _ => false,
                    });
                }
                kind = if phone { "phone" } else { "desktop" };
                pending = Some((group, expires, grants));
                Reply::Ok
            }
            Operation::Link {
                group,
                expires,
                app,
                endpoint,
                scope,
            } => {
                ensure!(!managed && admin && expires > now && expires <= now + WINDOW);
                ensure!(matches!(app.as_str(), "skriv" | "lytt"));
                companion = true;
                pending = Some((
                    group,
                    expires,
                    vec![Grant {
                        app,
                        endpoint,
                        scope,
                        fresh: true,
                        write: true,
                        parcel: vec![],
                    }],
                ));
                Reply::Ok
            }
            Operation::Roster { after } => {
                ensure!((admin || console) && (after.is_empty() || hex(&after)));
                let mut stmt = tx.prepare(
                    "SELECT g.device, CASE WHEN d.companion=1 OR d.kind='phone' THEN 'Phone app' ELSE 'Computer' END
                       || char(10) || substr(group_concat(DISTINCT g.app),1,160)
                     FROM grants g JOIN devices d ON g.device=d.id
                     WHERE g.device>?1 AND (g.active=1 OR g.expires>?2)
                       AND g.device IS NOT (SELECT device FROM grants WHERE endpoint=
                        (SELECT primary_endpoint FROM home WHERE id=1))
                     GROUP BY g.device ORDER BY g.device LIMIT 12",
                )?;
                let rows = stmt.query_map(params![after, now], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Reply::Devices(rows.collect::<rusqlite::Result<_>>()?)
            }
            Operation::Protect { recovery, primary } => {
                ensure!(
                    admin && valid_endpoint(&recovery) && recovery != remote && recovery != primary
                );
                // v2 databases created before this migration lack the first endpoint.
                ensure!(
                    tx.execute(
                        "UPDATE home SET recovery=?1,primary_endpoint=?2 WHERE id=1
                     AND (primary_endpoint IS NULL OR primary_endpoint=?2)
                     AND EXISTS(SELECT 1 FROM grants WHERE endpoint=?2 AND active=1 AND writable=1)
                     AND NOT EXISTS(SELECT 1 FROM grants WHERE endpoint=?1)",
                        params![recovery, primary]
                    )? == 1
                );
                Reply::Ok
            }
            Operation::CheckOwner { primary } => {
                ensure!(
                    admin
                        && tx.query_row(
                            "SELECT primary_endpoint=?1 FROM home WHERE id=1",
                            [primary],
                            |r| r.get::<_, bool>(0)
                        )?
                );
                Reply::Ok
            }
            Operation::Restore {
                owner: replacement,
                primary,
                group,
            } => {
                ensure!(valid_endpoint(&replacement) && valid_endpoint(&primary) && hex(&group));
                ensure!(remote != replacement && remote != primary && primary != replacement);
                ensure!(tx.query_row(
                    "SELECT recovery=?1 AND owner<>?2 AND owner<>?3 AND NOT EXISTS(
                     SELECT 1 FROM grants WHERE endpoint IN (?2,?3)) FROM home WHERE id=1",
                    params![remote, replacement, primary],
                    |r| r.get::<_, bool>(0)
                )?);
                let (app, scope) = tx.query_row(
                    "SELECT app,scope FROM grants WHERE endpoint=(SELECT primary_endpoint FROM home WHERE id=1)
                     AND active=1 AND writable=1", [], |r|Ok((r.get(0)?,r.get(1)?)))?;
                tx.execute(
                    "DELETE FROM grants WHERE device=(SELECT device FROM grants WHERE endpoint=
                            (SELECT primary_endpoint FROM home WHERE id=1))
                            OR device IN (SELECT id FROM devices WHERE companion=1 OR kind='phone') OR active=0",
                    [],
                )?;
                tx.execute(
                    "UPDATE home SET owner=?1,primary_endpoint=?2,recovery=NULL WHERE id=1",
                    params![replacement, primary],
                )?;
                pending = Some((
                    group,
                    0,
                    vec![Grant {
                        app,
                        scope,
                        endpoint: primary,
                        write: true,
                        fresh: false,
                        parcel: vec![],
                    }],
                ));
                Reply::Ok
            }
            Operation::Collect => {
                let parcel: Option<Vec<u8>> = tx
                    .query_row(
                        "SELECT parcel FROM grants WHERE endpoint=?1 AND expires>?2 AND active=0 AND length(parcel)>0",
                        params![remote, now],
                        |r| r.get(0),
                    )
                    .optional()?;
                parcel.map_or(Reply::Waiting, Reply::Parcel)
            }
            Operation::Confirm => {
                ensure!(tx.execute("UPDATE grants SET active=1,parcel=NULL,expires=0 WHERE endpoint=?1 AND (active=1 OR expires>?2)",params![remote,now])?==1);
                Reply::Ok
            }
            Operation::Revoke { group } => {
                ensure!(hex(&group));
                if !admin && !console {
                    ensure!(tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM devices d JOIN grants g ON d.issuer=g.endpoint
                         JOIN devices src ON src.id=g.device
                         WHERE d.id=?1 AND d.issuer=?2 AND src.companion=1 AND g.active=1)",
                        params![group, remote],
                        |r| r.get::<_, bool>(0)
                    )?);
                }
                ensure!(!tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM grants WHERE device=?1 AND endpoint=
                    (SELECT primary_endpoint FROM home WHERE id=1))",
                    [&group],
                    |r| r.get::<_, bool>(0)
                )?);
                tx.execute("DELETE FROM grants WHERE device=?1", [group])?;
                Reply::Ok
            }
        };
        if let Some((group, expires, grants)) = pending {
            ensure!(hex(&group) && !grants.is_empty() && grants.len() <= 256);
            tx.execute("DELETE FROM grants WHERE active=0 AND expires<=?1", [now])?;
            // A previously approved or revoked QR cannot create a second group.
            tx.execute(
                "INSERT INTO devices(id,issuer,companion,kind) VALUES(?1,?2,?3,?4)",
                params![group, remote, companion, kind],
            )?;
            for g in grants {
                if kind != "legacy" {
                    tx.execute(
                        "INSERT INTO collections(app,scope) VALUES(?1,?2) ON CONFLICT DO NOTHING",
                        params![&g.app, &g.scope],
                    )?;
                } else if g.fresh {
                    tx.execute(
                        "INSERT INTO collections(app,scope) VALUES(?1,?2)",
                        params![&g.app, &g.scope],
                    )?;
                } else {
                    ensure!(tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM collections WHERE app=?1 AND scope=?2)",
                        params![&g.app, &g.scope],
                        |r| r.get::<_, bool>(0)
                    )?);
                }
                let id: EndpointId = g.endpoint.parse()?;
                ensure!(id.to_string() == g.endpoint && hex(&g.scope) && g.endpoint != remote);
                ensure!(!tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM home WHERE owner=?1 OR recovery=?1)",
                    [&g.endpoint],
                    |r| r.get::<_, bool>(0)
                )?);
                ensure!(
                    !g.app.is_empty()
                        && g.app.len() <= 48
                        && g.app
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                );
                ensure!(if expires == 0 || companion {
                    g.parcel.is_empty()
                } else {
                    (40..=512).contains(&g.parcel.len())
                });
                tx.execute("INSERT INTO grants(endpoint,device,app,scope,writable,parcel,expires,active) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![g.endpoint,group,g.app,g.scope,g.write,g.parcel,expires,expires==0])?;
            }
        }
        tx.commit()?;
        Ok(reply)
    }

    pub fn permitted(&self, remote: &str, req: &crate::proto::ReplicaRequest) -> Result<bool> {
        use crate::proto::ReplicaRequest::*;
        let (app, scope, write) = match req {
            PutEnvelope { app, namespace, .. } => (app, namespace, true),
            ListSince { app, namespace, .. } | GetEnvelope { app, namespace, .. } => {
                (app, namespace, false)
            }
            // v1 blob lookups have no collection argument. Never expose that path.
            _ => bail!("unsupported in scoped mode"),
        };
        ensure!(app != "heim");
        // Only a separately granted file collection can address its parts.
        // The ordinary event cursor must never enumerate attachment bytes.
        let scope = if let Some(parent) = scope.strip_suffix("/parts") {
            ensure!(app == "lytt-media" && hex(parent) && !matches!(req, ListSince { .. }));
            parent
        } else {
            scope.as_str()
        };
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM grants WHERE endpoint=?1 AND app=?2 AND scope=?3 AND active=1 AND (writable OR NOT ?4))",params![remote,app,scope,write],|r|r.get(0))?)
    }
}

#[derive(Clone)]
pub struct Access(pub Arc<Mutex<HeimStore>>);
impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Heim access")
    }
}
impl ProtocolHandler for Access {
    async fn accept(&self, c: Connection) -> Result<(), AcceptError> {
        let id = c.remote_id().to_string();
        let _ = tokio::time::timeout(Duration::from_secs(10), async {
            let (mut send, mut recv) = c.accept_bi().await?;
            let raw = recv.read_to_end(256 * 1024).await?;
            let reply = serde_json::from_slice(&raw)
                .ok()
                .and_then(|op| self.0.lock().ok()?.access(&id, op, now_epoch_ms()).ok())
                .unwrap_or(Reply::Denied);
            send.write_all(&serde_json::to_vec(&reply)?).await?;
            send.finish()?;
            let _ = c.closed().await;
            Ok::<_, anyhow::Error>(())
        })
        .await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::ReplicaRequest::*;
    use iroh::SecretKey;
    fn id() -> String {
        SecretKey::generate().public().to_string()
    }
    fn grant(who: &str, fresh: bool) -> Grant {
        Grant {
            endpoint: who.into(),
            app: "lytt".into(),
            scope: "a".repeat(64),
            write: fresh,
            parcel: if fresh { vec![] } else { vec![1; 50] },
            fresh,
        }
    }
    #[test]
    fn managed_roles_are_bound_to_their_grants() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut home = HeimStore::open(&dir.path().join("managed.db"), 4096)?;
        home.activate()?;
        let owner = id();
        let primary = id();
        let console = id();
        let player = id();
        let group = id();
        let token = home.setup(1)?;
        home.access(
            &owner,
            Operation::Claim {
                token,
                group: group.clone(),
                grants: vec![Grant {
                    app: "heim".into(),
                    ..grant(&primary, true)
                }],
            },
            2,
        )?;
        let request = |phone: bool, grants| Operation::Enroll {
            group: id(),
            expires: 150,
            phone,
            grants,
        };
        let manager = || Grant {
            app: "heim".into(),
            scope: id(),
            ..grant(&console, false)
        };
        let writer = || Grant {
            write: true,
            scope: id(),
            ..grant(&player, false)
        };
        for rejected in [
            request(true, vec![manager()]),
            request(
                true,
                vec![Grant {
                    app: "ark".into(),
                    ..writer()
                }],
            ),
            request(
                true,
                vec![Grant {
                    app: "lytt-media".into(),
                    write: false,
                    ..writer()
                }],
            ),
            request(
                true,
                vec![
                    writer(),
                    Grant {
                        app: "lytt-media".into(),
                        ..writer()
                    },
                ],
            ),
            request(false, vec![writer()]),
            request(true, vec![grant(&player, false)]),
            request(false, vec![grant(&player, false), grant(&id(), false)]),
            request(
                false,
                vec![Grant {
                    app: "other".into(),
                    ..writer()
                }],
            ),
        ] {
            assert!(home.access(&owner, rejected, 3).is_err());
        }
        let files = id();
        let scope = id();
        home.access(
            &owner,
            request(
                false,
                vec![Grant {
                    app: "lytt-media".into(),
                    endpoint: files.clone(),
                    scope: scope.clone(),
                    ..writer()
                }],
            ),
            4,
        )?;
        home.access(&files, Operation::Confirm, 5)?;
        let read_part = |app: &str, ns: &str| crate::proto::ReplicaRequest::GetEnvelope {
            app: app.into(),
            namespace: format!("{ns}/parts"),
            envelope_hash: [0; 32],
        };
        assert!(home.permitted(&files, &read_part("lytt-media", &scope))?);
        assert!(!home.permitted(&files, &read_part("lytt-media", &id()))?);
        assert!(!home.permitted(&primary, &read_part("lytt-media", &scope))?);
        assert!(home.permitted(&files, &read_part("lytt", &scope)).is_err());
        assert!(
            home.permitted(
                &files,
                &crate::proto::ReplicaRequest::ListSince {
                    app: "lytt-media".into(),
                    namespace: format!("{scope}/parts"),
                    after_seq: 0,
                    limit: 10
                }
            )
            .is_err()
        );
        home.access(&owner, request(false, vec![manager()]), 4)?;
        assert!(home.access(&console, Operation::Health, 5).is_err());
        home.access(&console, Operation::Confirm, 6)?;
        assert!(matches!(
            home.access(&console, Operation::Health, 7)?,
            Reply::Health { .. }
        ));
        assert!(
            home.access(&console, Operation::Revoke { group }, 8)
                .is_err()
        );
        assert!(
            home.access(&console, request(true, vec![writer()]), 9)
                .is_err()
        );
        home.access(&owner, request(true, vec![writer()]), 10)?;
        home.access(&player, Operation::Confirm, 11)?;
        assert!(home.access(&player, Operation::Health, 12).is_err());
        assert!(
            home.access(
                &player,
                Operation::Roster {
                    after: String::new()
                },
                13
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn claim_is_single_use_and_access_is_scoped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut home = HeimStore::open(&dir.path().join("test.db"), 4096)?;
        home.activate()?;
        let owner = id();
        let phone = id();
        let pc = id();
        let group = id();
        let invite = |token| Operation::Claim {
            token,
            group: id(),
            grants: vec![grant(&phone, true)],
        };
        let expired = home.setup(10)?;
        assert!(home.access(&owner, invite(expired), 10 + WINDOW).is_err());
        let token = home.setup(20)?;
        assert_eq!(home.access(&owner, invite(token.clone()), 30)?, Reply::Ok);
        assert!(home.access(&pc, invite(token), 31).is_err());
        assert!(home.setup(31).is_err());
        assert!(home.allow_peer(&pc, "", 30).is_err());
        let approve = || Operation::Approve {
            group: group.clone(),
            expires: 200,
            grants: vec![grant(&pc, false)],
        };
        assert!(home.access(&phone, approve(), 39).is_err());
        home.access(&owner, approve(), 40)?;
        let list = |app: &str, scope: &str| ListSince {
            app: app.into(),
            namespace: scope.into(),
            after_seq: 0,
            limit: 10,
        };
        let read = list("lytt", &"a".repeat(64));
        assert!(!home.permitted(&pc, &read)?);
        assert_eq!(home.access(&id(), Operation::Collect, 45)?, Reply::Waiting);
        assert!(matches!(
            home.access(&pc, Operation::Collect, 50)?,
            Reply::Parcel(_)
        ));
        home.access(&pc, Operation::Confirm, 56)?;
        assert!(home.permitted(&pc, &read)?);
        assert!(!home.permitted(&pc, &list("ark", &"a".repeat(64)))?);
        assert!(!home.permitted(&pc, &list("lytt", &"c".repeat(64)))?);
        let write = PutEnvelope {
            app: "lytt".into(),
            namespace: "a".repeat(64),
            envelope_hash: [0; 32],
            ciphertext: vec![],
        };
        assert!(home.permitted(&phone, &write)?);
        assert!(!home.permitted(&pc, &write)?);
        for op in [
            HasBlob { hash: [0; 32] },
            GetBlob { hash: [0; 32] },
            PutBlob {
                app: "lytt".into(),
                data: vec![1],
            },
        ] {
            assert!(home.permitted(&phone, &op).is_err());
        }
        home.access(
            &owner,
            Operation::Revoke {
                group: group.clone(),
            },
            100,
        )?;
        assert!(!home.permitted(&pc, &read)?);
        assert!(home.access(&owner, approve(), 110).is_err());
        Ok(())
    }
    #[test]
    fn display_counts_approved_groups_and_legacy_nodes_cannot_switch_silently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = dir.path().join("home.sqlite");
        let mut home = HeimStore::open(&db, 4096)?;
        let owner = id();
        home.allow_peer(&owner, "peer", 0)?;
        assert!(home.activate().is_err());
        assert!(!home.scoped_mode()?);
        HeimStore::revoke_peer(&db, &owner)?;
        home.activate()?;
        let mut other = grant(&id(), true);
        other.app = "ark".into();
        let claim = Operation::Claim {
            token: home.setup(0)?,
            group: id(),
            grants: vec![grant(&id(), true), other],
        };
        home.access(&owner, claim, 1)?;
        assert_eq!(HeimStore::read_stats(&db, 4096)?.authorized_peers, 1);
        Ok(())
    }

    #[test]
    fn phone_authority_cannot_escape_its_collection() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut home = HeimStore::open(&dir.path().join("test.db"), 4096)?;
        home.activate()?;
        let owner = id();
        let primary = id();
        let linked = id();
        let spare = id();
        let root = id();
        let scope = id();
        let recover = || Operation::Restore {
            owner: id(),
            primary: id(),
            group: id(),
        };
        assert!(home.access(&spare, recover(), 1).is_err());
        let claim = Operation::Claim {
            token: home.setup(2)?,
            group: root.clone(),
            grants: vec![grant(&primary, true)],
        };
        home.access(&owner, claim, 3)?;
        let protect = |who: String| Operation::Protect {
            primary: who,
            recovery: spare.clone(),
        };
        assert!(home.access(&owner, protect(id()), 4).is_err());
        home.access(&owner, protect(primary.clone()), 4)?;
        let link = |expires| Operation::Link {
            group: id(),
            endpoint: linked.clone(),
            scope: scope.clone(),
            app: "lytt".into(),
            expires,
        };
        assert!(home.access(&primary, link(90), 5).is_err());
        assert!(home.access(&owner, link(5), 5).is_err());
        home.access(&owner, link(90), 5)?;
        let child = |endpoint: &str, scope: &str, write| {
            let mut g = grant(endpoint, false);
            g.scope = scope.to_owned();
            g.write = write;
            Operation::Approve {
                group: id(),
                grants: vec![g],
                expires: 90,
            }
        };
        assert!(
            home.access(&linked, child(&id(), &scope, false), 6)
                .is_err()
        );
        home.access(&linked, Operation::Confirm, 7)?;
        for op in [
            link(90),
            protect(primary.clone()),
            recover(),
            Operation::Roster {
                after: String::new(),
            },
            child(&owner, &scope, false),
            child(&spare, &scope, false),
            child(&id(), &scope, true),
            child(&id(), &"a".repeat(64), false),
        ] {
            assert!(home.access(&linked, op, 8).is_err());
        }
        assert!(
            home.access(&owner, Operation::Revoke { group: root }, 8)
                .is_err()
        );
        let pc = id();
        home.access(&linked, child(&pc, &scope, false), 9)?;
        home.access(&spare, recover(), 10)?;
        assert!(home.access(&pc, Operation::Confirm, 11).is_err());
        assert!(home.access(&spare, recover(), 12).is_err());
        assert!(
            home.access(&linked, child(&id(), &scope, false), 13)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn large_grants_are_atomic_and_expired_parcels_never_activate() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut home = HeimStore::open(&dir.path().join("home.sqlite"), 4096)?;
        home.activate()?;
        let owner = id();
        let init = Operation::Claim {
            token: home.setup(0)?,
            group: id(),
            grants: vec![grant(&id(), true)],
        };
        home.access(&owner, init, 1)?;
        for index in 0..4 {
            let mut grants = Vec::new();
            let recipient = id();
            for n in 0..100 {
                let mut g = grant(&id(), true);
                g.app = format!("app-{n}");
                g.scope = id();
                if n == 0 {
                    g.endpoint = recipient.clone();
                }
                g.parcel = vec![1; 50];
                grants.push(g);
            }
            home.access(
                &owner,
                Operation::Approve {
                    group: id(),
                    expires: 200,
                    grants,
                },
                index + 10,
            )?;
            assert!(home.access(&recipient, Operation::Confirm, 201).is_err());
        }
        assert_eq!(
            home.conn
                .query_row("SELECT COUNT(*) FROM grants WHERE active=0", [], |r| r
                    .get::<_, i64>(0))?,
            400
        );
        let candidate = id();
        let invalid = Operation::Approve {
            group: id(),
            expires: 250,
            grants: vec![grant(&candidate, false), grant(&candidate, false)],
        };
        assert!(home.access(&owner, invalid, 50).is_err());
        assert_eq!(
            home.access(&candidate, Operation::Collect, 60)?,
            Reply::Waiting
        );
        Ok(())
    }
}
