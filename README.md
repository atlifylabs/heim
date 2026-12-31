# Heim

> **Home** (*heim*) · Always-on zero-knowledge encrypted home node for Raspberry Pi or AWS Lightsail storing blind replicas and content-addressed blobs for Atlify apps over Iroh 1.7.

[atlify.com/heim](https://atlify.com/heim) · [RFC-0004](https://github.com/atlifylabs/standards/blob/main/rfcs/RFC-0004-personal-home-node.md) · [Relay Status](https://atlify.com/status) · `Apache-2.0`

---

## Architecture

| Path | Stack | Responsibility |
|---|---|---|
| `crates/heim-node` | Rust + `atlify-net` + `atlify-identity` + SQLite WAL | `/atlify/heim/replica/1` Postcard RPC server, peer allowlist, blind envelope store, BLAKE3 blob store, `--quota-mb` enforcement |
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

Run on a Raspberry Pi, home server, or Lightsail instance:

```bash
# Start daemon with a 10 GB disk cap
heim start --data-dir /var/lib/heim --quota-mb 10240

# Issue a 5-minute pairing ticket for an Atlify app
heim pair --data-dir /var/lib/heim --app skriv

# Inspect authorized peers and storage usage
heim status --data-dir /var/lib/heim
```

## Technical Notes

- **Zero plaintext on the node:** Heim stores opaque `XChaCha20-Poly1305` envelopes and BLAKE3 blobs. It never holds decryption keys for your messages, boards, or files.
- **Explicit peer allowlist:** Only devices authorized via an `atlify1_` ticket (or `heim allow`) can push or pull; all other Iroh `EndpointId`s are rejected immediately.
- **Multi-app catch-up:** One Heim instance backs `skriv`, `tavle`, `lytt`, and future Atlify apps under isolated `(app, namespace)` arrival-order cursors.

## License

Apache-2.0. See [LICENSE](./LICENSE).
