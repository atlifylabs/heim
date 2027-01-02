mod access;
mod proto;
mod screen;
mod server;
mod store;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use atlify_identity::{AtlifyTicket, IdentityKeypair, TicketKind, TicketPayload, now_epoch_ms};
use clap::{Parser, Subcommand};

use crate::proto::REPLICA_ALPN;
use crate::store::HeimStore;

#[derive(Debug, Parser)]
#[command(
    name = "heim",
    version,
    about = "Always-on encrypted home node for Atlify apps"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Display a private five-minute first-owner code for an unclaimed scoped home.
    Setup {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long)]
        address: std::net::SocketAddr,
        #[arg(long)]
        svg: bool,
        /// Render the QR as a monochrome bit grid preceded by a verification code.
        #[arg(long, conflicts_with = "svg")]
        grid: bool,
    },
    /// Render a wpa_supplicant DPP bootstrap URI read on stdin for the setup screen.
    WifiScreen,
    /// Start the Heim replica service.
    Start {
        /// Enable collection-scoped enrollment on an empty home. Persistent after restart.
        #[arg(long, env = "HEIM_SCOPED", default_value_t = false)]
        scoped: bool,
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long, env = "HEIM_QUOTA_MB", default_value_t = 10240)]
        quota_mb: u64,
        #[arg(long, env = "HEIM_LOCAL_ONLY", default_value_t = false)]
        local_only: bool,
        /// Listen on exactly this UDP address for direct connections. Requires --local-only.
        #[arg(long, env = "HEIM_BIND", requires = "local_only")]
        bind: Option<std::net::SocketAddr>,
    },
    /// Issue a signed atlify1_ pairing ticket for an app device
    Pair {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long, default_value = "heim")]
        app: String,
        #[arg(long, default_value_t = 300)]
        ttl_secs: u64,
    },
    /// Authorize a device EndpointId to replicate against this Heim node
    Allow {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        endpoint_id: iroh::EndpointId,
        #[arg(long, default_value = "")]
        label: String,
    },
    /// Remove a peer from the node-wide allowlist
    Revoke {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        endpoint_id: iroh::EndpointId,
    },
    /// Read stored counts and payload usage without initializing the node
    Status {
        /// Emit aggregate JSON only, without accessing the node identity
        #[arg(long)]
        json: bool,
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long, env = "HEIM_QUOTA_MB", default_value_t = 10240)]
        quota_mb: u64,
    },
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Setup {
            data_dir,
            address,
            svg,
            grid,
        } => {
            anyhow::ensure!(
                address.port() != 0
                    && !address.ip().is_unspecified()
                    && !address.ip().is_multicast()
            );
            let seed: [u8; 32] = std::fs::read(data_dir.join("node.key"))?
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid identity"))?;
            let id = iroh::SecretKey::from_bytes(&seed).public();
            let now = now_epoch_ms();
            let token = HeimStore::open(&data_dir.join("heim.sqlite"), 0)?.setup(now)?;
            let code = format!("ah1:{address}/{id}/{token}/{}", now + 300000);
            if svg || grid {
                println!("{}", screen::render(&code, false, grid)?)
            } else {
                println!("{code}");
            }
        }
        Command::WifiScreen => {
            use std::io::Read;
            let mut raw = String::new();
            std::io::stdin()
                .lock()
                .take(2049)
                .read_to_string(&mut raw)?;
            let uri = raw.trim();
            anyhow::ensure!(
                uri.starts_with("DPP:")
                    && uri.ends_with(";;")
                    && uri.len() <= 2048
                    && uri.is_ascii()
            );
            println!("{}", screen::render(uri, true, false)?);
        }
        Command::Start {
            scoped,
            data_dir,
            quota_mb,
            local_only,
            bind,
        } => {
            let key_path = data_dir.join("node.key");
            let db_path = data_dir.join("heim.sqlite");
            let secret = atlify_net::load_or_create_secret_key(&key_path)?;
            let relay_mode =
                atlify_net::resolve_relay_mode(local_only, None, option_env!("ATLIFY_RELAY_TOKEN"));
            let store = Arc::new(Mutex::new(HeimStore::open(
                &db_path,
                quota_mb.saturating_mul(1024 * 1024),
            )?));
            let protected = {
                let g = store.lock().expect("store lock");
                let flag = scoped || g.scoped_mode()?;
                if flag {
                    anyhow::ensure!(local_only, "scoped setup currently requires --local-only");
                    if scoped {
                        g.activate()?;
                    }
                    g.conn
                        .execute("UPDATE home SET challenge=NULL,until_ms=NULL", [])?;
                }
                flag
            };
            let protocols = if protected {
                vec![access::ACCESS.to_vec(), access::SCOPED.to_vec()]
            } else {
                vec![REPLICA_ALPN.to_vec()]
            };
            // SDK v0.1.0 enables public address discovery even with relays disabled.
            let endpoint = if local_only {
                let builder = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                    .secret_key(secret)
                    .relay_mode(iroh::RelayMode::Disabled)
                    .alpns(protocols);
                let builder = if let Some(addr) = bind {
                    builder.clear_ip_transports().bind_addr(addr)?
                } else {
                    builder
                };
                builder.bind().await?
            } else {
                atlify_net::bind_endpoint(secret, relay_mode, vec![REPLICA_ALPN.to_vec()]).await?
            };
            println!("Heim node online");
            println!("EndpointId: {}", endpoint.id());
            println!(
                "ALPN: {}",
                String::from_utf8_lossy(if protected {
                    access::SCOPED
                } else {
                    REPLICA_ALPN
                })
            );

            let router = server::spawn_router(endpoint, store);
            shutdown_signal().await?;
            router.shutdown().await?;
        }
        Command::Pair {
            data_dir,
            app,
            ttl_secs,
        } => {
            let id = IdentityKeypair::load_or_create(&data_dir.join("node.key"))?;
            let ticket = AtlifyTicket::issue(
                &id,
                TicketPayload {
                    app,
                    kind: TicketKind::DevicePair,
                    endpoint_id: id.public_key_bytes(),
                    relay_hint: Some(atlify_net::ATLIFY_RELAY_URLS[0].to_owned()),
                    secret: rand::random::<[u8; 16]>().to_vec(),
                    expires_at_ms: now_epoch_ms().saturating_add(ttl_secs.saturating_mul(1000)),
                },
            )?;
            println!("{}", ticket.encode()?);
        }
        Command::Allow {
            data_dir,
            endpoint_id,
            label,
        } => {
            let store = HeimStore::open(&data_dir.join("heim.sqlite"), 10240 * 1024 * 1024)?;
            store.allow_peer(&endpoint_id.to_string(), &label, now_epoch_ms())?;
            println!("Authorized peer {endpoint_id}");
        }
        Command::Revoke {
            data_dir,
            endpoint_id,
        } => {
            let removed =
                HeimStore::revoke_peer(&data_dir.join("heim.sqlite"), &endpoint_id.to_string())?;
            println!(
                "{}",
                if removed {
                    "Peer revoked"
                } else {
                    "Peer was not authorized"
                }
            );
        }
        Command::Status {
            data_dir,
            quota_mb,
            json,
        } => {
            let s = HeimStore::read_stats(
                &data_dir.join("heim.sqlite"),
                quota_mb.saturating_mul(1024 * 1024),
            )
            .context("cannot read Heim storage, check --data-dir and start the node first")?;
            if json {
                println!("{}", serde_json::to_string(&s)?);
                return Ok(());
            }
            let seed: [u8; 32] = std::fs::read(data_dir.join("node.key"))?
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid node key length"))?;
            println!(
                "EndpointId: {}",
                iroh::SecretKey::from_bytes(&seed).public()
            );
            println!("Authorized peers: {}", s.authorized_peers);
            println!("Encrypted envelopes: {}", s.envelope_count);
            println!("Content-addressed blobs: {}", s.blob_count);
            println!(
                "Payload used: {:.2} MiB / {:.0} MiB",
                s.total_bytes as f64 / (1024.0 * 1024.0),
                s.quota_bytes as f64 / (1024.0 * 1024.0)
            );
        }
    }
    Ok(())
}
