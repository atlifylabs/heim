mod proto;
mod server;
mod store;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use atlify_identity::{AtlifyTicket, IdentityKeypair, TicketKind, TicketPayload, now_epoch_ms};
use clap::{Parser, Subcommand};

use crate::proto::REPLICA_ALPN;
use crate::store::HeimStore;

#[derive(Debug, Parser)]
#[command(name = "heim", version, about = "Always-on encrypted home node for Atlify apps")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start the Heim blind encrypted replica daemon over Iroh 1.7
    Start {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long, env = "HEIM_QUOTA_MB", default_value_t = 10240)]
        quota_mb: u64,
        #[arg(long, env = "HEIM_LOCAL_ONLY", default_value_t = false)]
        local_only: bool,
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
        endpoint_id: String,
        #[arg(long, default_value = "")]
        label: String,
    },
    /// Print node EndpointId, authorized peer count, and disk usage
    Status {
        #[arg(long, env = "HEIM_DATA_DIR", default_value = "./data")]
        data_dir: PathBuf,
        #[arg(long, env = "HEIM_QUOTA_MB", default_value_t = 10240)]
        quota_mb: u64,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Start {
            data_dir,
            quota_mb,
            local_only,
        } => {
            let key_path = data_dir.join("node.key");
            let db_path = data_dir.join("heim.sqlite");
            let secret = atlify_net::load_or_create_secret_key(&key_path)?;
            let relay_mode = atlify_net::resolve_relay_mode(
                local_only,
                None,
                option_env!("ATLIFY_RELAY_TOKEN"),
            );
            let store = Arc::new(Mutex::new(HeimStore::open(
                &db_path,
                quota_mb.saturating_mul(1024 * 1024),
            )?));
            let endpoint =
                atlify_net::bind_endpoint(secret, relay_mode, vec![REPLICA_ALPN.to_vec()]).await?;
            println!("Heim node online");
            println!("EndpointId: {}", endpoint.id());
            println!("ALPN: {}", String::from_utf8_lossy(REPLICA_ALPN));

            let router = server::spawn_router(endpoint, store);
            tokio::signal::ctrl_c().await?;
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
                    secret: hex::decode(id.public_key_hex())?[..16].to_vec(),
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
            store.allow_peer(&endpoint_id, &label, now_epoch_ms())?;
            println!("Authorized peer {endpoint_id}");
        }
        Command::Status { data_dir, quota_mb } => {
            let key = atlify_net::load_or_create_secret_key(&data_dir.join("node.key"))?;
            let store = HeimStore::open(
                &data_dir.join("heim.sqlite"),
                quota_mb.saturating_mul(1024 * 1024),
            )?;
            let s = store.stats()?;
            println!("EndpointId: {}", key.public());
            println!("Authorized peers: {}", s.authorized_peers);
            println!("Encrypted envelopes: {}", s.envelope_count);
            println!("Content-addressed blobs: {}", s.blob_count);
            println!(
                "Storage used: {:.2} MB / {:.0} MB",
                s.total_bytes as f64 / (1024.0 * 1024.0),
                s.quota_bytes as f64 / (1024.0 * 1024.0)
            );
        }
    }
    Ok(())
}
