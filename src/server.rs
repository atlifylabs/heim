//! Iroh 1.7 blind replica server accepting `/atlify/heim/replica/1`.

use std::sync::{Arc, Mutex};

use anyhow::Result;
use atlify_identity::now_epoch_ms;
use iroh::Endpoint;
#[cfg(test)]
use iroh::EndpointAddr;
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};

use crate::proto::{MAX_FRAME_BYTES, REPLICA_ALPN, ReplicaRequest, ReplicaResponse};
use crate::store::HeimStore;

#[derive(Clone)]
pub struct ReplicaHandler {
    scoped: bool,
    store: Arc<Mutex<HeimStore>>,
}

impl std::fmt::Debug for ReplicaHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplicaHandler").finish()
    }
}

impl ReplicaHandler {
    pub fn new(store: Arc<Mutex<HeimStore>>) -> Self {
        Self {
            store,
            scoped: false,
        }
    }

    fn dispatch(&self, remote_id: &str, req: ReplicaRequest) -> ReplicaResponse {
        let guard = match self.store.lock() {
            Ok(g) => g,
            Err(_) => {
                return ReplicaResponse::Error {
                    message: "store lock poisoned".into(),
                };
            }
        };
        // A peer may have been revoked while the request was in flight.
        let allowed = if self.scoped {
            guard.permitted(remote_id, &req).unwrap_or(false)
        } else {
            !guard.scoped_mode().unwrap_or(true)
                && guard.is_peer_allowed(remote_id).unwrap_or(false)
        };
        if !allowed {
            return ReplicaResponse::Error {
                message: "unauthorized peer".into(),
            };
        }
        let now = now_epoch_ms();
        match req {
            ReplicaRequest::PutEnvelope {
                app,
                namespace,
                envelope_hash,
                ciphertext,
            } => match guard.put_envelope(&app, &namespace, &envelope_hash, &ciphertext) {
                Ok(local_seq) => ReplicaResponse::Stored { local_seq },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
            ReplicaRequest::ListSince {
                app,
                namespace,
                after_seq,
                limit,
            } => match guard.list_since(&app, &namespace, after_seq, limit) {
                Ok(entries) => ReplicaResponse::EnvelopeList { entries },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
            ReplicaRequest::GetEnvelope {
                app,
                namespace,
                envelope_hash,
            } => match guard.get_envelope(&app, &namespace, &envelope_hash) {
                Ok(ciphertext) => ReplicaResponse::Envelope { ciphertext },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
            ReplicaRequest::PutBlob { app, data } => match guard.put_blob(&app, &data, now) {
                Ok(hash) => ReplicaResponse::BlobStored { hash },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
            ReplicaRequest::HasBlob { hash } => match guard.has_blob(&hash) {
                Ok(present) => ReplicaResponse::BlobPresent { present },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
            ReplicaRequest::GetBlob { hash } => match guard.get_blob(&hash, now) {
                Ok(data) => ReplicaResponse::Blob { data },
                Err(e) => ReplicaResponse::Error {
                    message: e.to_string(),
                },
            },
        }
    }
}

impl ProtocolHandler for ReplicaHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote_id = connection.remote_id().to_string();
        let allowed = self
            .store
            .lock()
            .ok()
            .and_then(|g| {
                if self.scoped {
                    g.conn
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM grants WHERE endpoint=?1 AND active=1)",
                            [&remote_id],
                            |r| r.get::<_, bool>(0),
                        )
                        .ok()
                } else {
                    g.is_peer_allowed(&remote_id).ok()
                }
            })
            .unwrap_or(false);

        if !allowed {
            connection.close(403u32.into(), b"unauthorized peer");
            return Ok(());
        }

        let (mut send, mut recv) = connection.accept_bi().await?;
        let req_bytes = recv
            .read_to_end(MAX_FRAME_BYTES)
            .await
            .map_err(|e| AcceptError::from_err(std::io::Error::other(e.to_string())))?;
        let resp = match postcard::from_bytes::<ReplicaRequest>(&req_bytes) {
            Ok(req) => self.dispatch(&remote_id, req),
            Err(e) => ReplicaResponse::Error {
                message: format!("invalid request: {e}"),
            },
        };
        let out = postcard::to_stdvec(&resp)
            .map_err(|e| AcceptError::from_err(std::io::Error::other(e.to_string())))?;
        send.write_all(&out)
            .await
            .map_err(|e| AcceptError::from_err(std::io::Error::other(e.to_string())))?;
        send.finish()
            .map_err(|e| AcceptError::from_err(std::io::Error::other(e.to_string())))?;
        let _ = connection.closed().await;
        Ok(())
    }
}

/// Spawns the Iroh protocol router hosting `/atlify/heim/replica/1`.
pub fn spawn_router(endpoint: Endpoint, store: Arc<Mutex<HeimStore>>) -> Router {
    if store
        .lock()
        .expect("store lock")
        .scoped_mode()
        .expect("home mode")
    {
        return Router::builder(endpoint)
            .accept(crate::access::ACCESS, crate::access::Access(store.clone()))
            .accept(
                crate::access::SCOPED,
                ReplicaHandler {
                    store,
                    scoped: true,
                },
            )
            .spawn();
    }
    Router::builder(endpoint)
        .accept(REPLICA_ALPN, ReplicaHandler::new(store))
        .spawn()
}

/// Sends a single framed RPC request to a Heim node over `/atlify/heim/replica/1`.
#[cfg(test)]
pub async fn send_rpc(
    client: &Endpoint,
    addr: EndpointAddr,
    req: &ReplicaRequest,
) -> Result<ReplicaResponse> {
    let conn = client.connect(addr, REPLICA_ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    let bytes = postcard::to_stdvec(req)?;
    send.write_all(&bytes).await?;
    send.finish()?;
    let resp_bytes = recv.read_to_end(MAX_FRAME_BYTES).await?;
    conn.close(0u32.into(), b"done");
    Ok(postcard::from_bytes(&resp_bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::{RelayMode, SecretKey};

    #[tokio::test]
    async fn authorized_peer_replicates_encrypted_envelope_and_stranger_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(
            HeimStore::open(&dir.path().join("heim.sqlite"), 1024 * 1024).unwrap(),
        ));

        let server_ep = atlify_net::bind_endpoint(
            SecretKey::generate(),
            RelayMode::Disabled,
            vec![REPLICA_ALPN.to_vec()],
        )
        .await
        .unwrap();
        let client_ep =
            atlify_net::bind_endpoint(SecretKey::generate(), RelayMode::Disabled, vec![])
                .await
                .unwrap();
        let rogue_ep =
            atlify_net::bind_endpoint(SecretKey::generate(), RelayMode::Disabled, vec![])
                .await
                .unwrap();

        store
            .lock()
            .unwrap()
            .allow_peer(&client_ep.id().to_string(), "desktop", 1000)
            .unwrap();

        let router = spawn_router(server_ep.clone(), store.clone());
        let addr = server_ep.addr();

        // Authorized peer pushes and reads back ciphertext
        let hash = *blake3::hash(b"opaque-ciphertext").as_bytes();
        let stored = send_rpc(
            &client_ep,
            addr.clone(),
            &ReplicaRequest::PutEnvelope {
                app: "skriv".into(),
                namespace: "inbox".into(),
                envelope_hash: hash,
                ciphertext: b"opaque-ciphertext".to_vec(),
            },
        )
        .await
        .unwrap();
        assert_eq!(stored, ReplicaResponse::Stored { local_seq: 1 });

        let fetched = send_rpc(
            &client_ep,
            addr.clone(),
            &ReplicaRequest::GetEnvelope {
                app: "skriv".into(),
                namespace: "inbox".into(),
                envelope_hash: hash,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            fetched,
            ReplicaResponse::Envelope {
                ciphertext: Some(b"opaque-ciphertext".to_vec())
            }
        );

        HeimStore::revoke_peer(&dir.path().join("heim.sqlite"), &client_ep.id().to_string())
            .unwrap();
        let revoked = send_rpc(&client_ep, addr.clone(), &ReplicaRequest::HasBlob { hash }).await;
        assert!(revoked.is_err());

        // Unauthorized peer is rejected
        let rogue_res = send_rpc(&rogue_ep, addr, &ReplicaRequest::HasBlob { hash }).await;
        assert!(rogue_res.is_err());

        router.shutdown().await.unwrap();
        client_ep.close().await;
        rogue_ep.close().await;
    }
}
