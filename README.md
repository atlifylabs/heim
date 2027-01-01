# Heim

> **Home** (*heim*) · A Rust daemon for storing client-encrypted envelopes and blobs on a Raspberry Pi or server over Iroh 1.7.

[atlify.com/heim](https://atlify.com/heim) · [RFC-0004](https://github.com/atlifylabs/standards/blob/main/rfcs/RFC-0004-personal-home-node.md) · [Relay Status](https://atlify.com/status) · `Apache-2.0`

---

## Architecture

| Path | Stack | Responsibility |
|---|---|---|
| `src/{main,server,proto,store}.rs` | Rust + `atlify-net` + `atlify-identity` + SQLite WAL | `/atlify/heim/replica/1` Postcard RPC server, peer allowlist, blind envelope store, BLAKE3 blob store, `--quota-mb` enforcement |
| `deploy/heim.service` | systemd | Hardened Linux service unit (`ProtectSystem=strict`, `NoNewPrivileges=yes`) for Raspberry Pi / Lightsail |
| `Dockerfile` | Multi-stage Docker | Minimal container image for ARM64 and x86_64 |

## Quickstart

```bash
# Test (includes live localhost Iroh replication and unauthorized-peer rejection)
mbx test --workspace
mbx clippy --workspace --all-targets -- -D warnings

# Build release binary
mbx build --release
```

## Running a node

Start the daemon in the foreground. Use a dedicated data directory and keep the node identity private.

```bash
export HEIM_DATA_DIR=./data
export HEIM_QUOTA_MB=10240
heim start
```

Use `heim start --local-only` to disable relays and public address discovery. A client then needs a reachable direct address.

In another terminal with the same environment, use `heim status` for the node ID and storage totals. For a system service, set `HEIM_DATA_DIR=/var/lib/heim` and run commands as the service user. See [heim.service](deploy/heim.service).

## Pairing and access

- `heim pair --app heim` issues a signed ticket with a five-minute default lifetime. Keep the ticket private. It describes the node and does **not** add a peer to the database.
- Verify a device's Iroh endpoint ID independently. Use `heim allow <endpoint-id> --label laptop` to grant access. Use `heim revoke <endpoint-id>` to remove that grant. Revocation takes effect for subsequent requests. Existing copies remain on the peer.
- A grant covers the **entire node**. Envelope queries use an app and namespace. Blobs use a node-wide content hash. Use separate nodes for separate trust groups.
- Clients must encrypt payloads before upload and keep decryption keys off Heim. The database contains metadata such as peer labels, app and namespace names, sequence numbers, hashes and sizes. The daemon cannot verify that opaque bytes were encrypted.
- The RPC frame limit is 16 MiB including serialization. The quota counts payload bytes. Leave room for SQLite tables, indexes and WAL files. A full node rejects new payloads and does not evict existing data.

Skriv, Tavle and Lytt currently use their own sync protocols. Their released clients cannot back up to Heim yet. The local Iroh tests exercise a compatible client against the replica protocol.

## Read-only status for a display

`heim status --json` prints one JSON object and exits. It opens the existing database read-only, without reading `node.key` or printing identifiers, labels, tickets or payloads.

```json
{"schema_version":1,"authorized_peers":2,"envelope_count":18,"blob_count":3,"total_bytes":42176,"quota_bytes":10737418240}
```

Pass the same `--quota-mb` or `HEIM_QUOTA_MB` as the daemon. The limit is a launch setting in MiB. The snapshot describes stored data, including the number of authorized peers, regardless of current connections or process health.

For an E-Ink panel, run the command locally as the service user and pass only its output to the renderer. Refresh on changes. If the command fails or the schema is unknown, mark the last reading stale. Monitor the daemon separately before displaying an online indicator. No inbound HTTP listener is needed.

## License

Apache-2.0. See [LICENSE](./LICENSE).
