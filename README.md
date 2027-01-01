# <picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/atlifylabs/standards/main/assets/logos/heim-dark.svg"><img src="https://raw.githubusercontent.com/atlifylabs/standards/main/assets/logos/heim-light.svg" width="40" height="40" align="center" alt=""></picture> Heim

> **Home** (*heim*) · A Rust daemon for storing client-encrypted envelopes and blobs on a Raspberry Pi or server over Iroh 1.7.

[atlify.com/heim](https://atlify.com/heim) · [RFC-0004](https://github.com/atlifylabs/standards/blob/main/rfcs/RFC-0004-personal-home-node.md) · [Relay Status](https://atlify.com/status) · `Apache-2.0`

---

## Install

For Linux x86_64, Linux ARM64 and Apple Silicon. [Review the installer](https://www.atlify.com/heim.sh) or [download a release](https://github.com/atlifylabs/heim/releases/latest).

```bash
curl -fsSL https://www.atlify.com/heim.sh | bash
```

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

For a fixed direct address, add `--bind 127.0.0.1:43517` to `heim start --local-only`. Use an address on the intended network interface for other devices. An occupied port fails startup. A node accepts requests only from peers you explicitly allow.

Both systemd units read the optional root-owned `/etc/default/heim`. Set `HEIM_QUOTA_MB` there so the node and panel report the same budget. To keep the node direct-only, set `HEIM_LOCAL_ONLY=true`. `HEIM_BIND` is optional and requires direct-only mode. Install the node and collector units from the same revision.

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

### Raspberry Pi display

The optional [panel tool](deploy/panel.py) has two independent commands. The collector
reads schema 1 on stdin, keeps only aggregate counts and byte totals, adds a UTC observation
time, then atomically replaces `status.json`. A failed collection leaves the last sample intact.
The renderer reads only that file. Its output is a 400 × 300, one-bit PNG. It needs Python
3.9+, Pillow and DejaVu Sans (`python3-pil` and `fonts-dejavu-core` on Raspberry Pi OS).

Try a local preview with an existing node, using the daemon's data directory and quota.

```bash
set -o pipefail
samples=$(mktemp -d)
heim status --json | python3 -I deploy/panel.py collect "$samples"
python3 -I deploy/panel.py render "$samples" > "$samples/preview.png"
```

### Browser dashboard

Run `python3 -I deploy/panel.py dashboard "$samples" > "$samples/heim.html"` and open the file locally. Keep `panel.html` next to `panel.py`. The HTML contains the sampled totals and timestamp. Add `--hide-counts` to omit device and record counts from the file. The page follows the system theme, warns when a reading gets old and makes no requests. Regenerate it to see a new sample.

### Permanent installation

Keep the two processes separate.

1. Create a system group named `heim-display`. Give a dedicated renderer account that
   group and only the hardware access needed for the panel. Do not grant access to the
   Heim data directory. Keep the daemon's state directory at mode `0700`.
2. Install `panel.py` and `panel.html` under `/usr/local/lib/heim/` and the two `heim-snapshot` units
   from `deploy/` under `/etc/systemd/system/`. Use root-owned files. Match the data path,
   inaccessible key path and quota to the existing `heim.service`. The supplied collector
   uses the service account, has no network access and only writes the display snapshot.
3. Run `systemctl daemon-reload` and `systemctl enable --now heim-snapshot.timer`.
   A successful sample creates `/run/heim-display/status.json` with mode `0640`.
4. As the renderer user, run `python3 -I /usr/local/lib/heim/panel.py render /run/heim-display`
   periodically and feed stdout to the driver for your exact panel revision. Use `--dark`
   for inverted ink or `--hide-counts` for a storage-only screen. Skip identical frames.
   Continue polling even when the snapshot stops changing so overdue readings appear.

Samples run every five minutes. After 15 minutes the screen shows **Reading overdue**
with the last observation time. A missing, invalid or future-dated reading shows
**No reading**. The timestamp stays visible because an unpowered screen can retain its
last frame. The scripts neither select a GPIO driver nor change the panel refresh mode.

A future private view needs a separately paired, explicitly enabled app client.
Keep messages, calendar data, pairing secrets and decryption keys out of the collector,
the ambient snapshot and the Heim daemon.

## License

Apache-2.0. See [LICENSE](./LICENSE).
