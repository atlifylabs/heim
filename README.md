# Heim

An always-on encrypted home node for Atlify apps. Run it on a Raspberry Pi, a home Linux box, or a $5 AWS Lightsail instance so your phone and desktop can catch up while the other device is offline.

- **Website:** [atlify.com/heim](https://atlify.com/heim)
- **Specification:** [RFC-0004](https://github.com/atlifylabs/standards/blob/main/rfcs/RFC-0004-personal-home-node.md)
- **License:** Apache-2.0

*Heim* means "home" in Norwegian.

## How it works

- **Zero plaintext on the node:** Heim stores opaque `XChaCha20-Poly1305` encrypted envelopes and content-addressed BLAKE3 blobs. It never holds decryption keys for your messages, boards, or private files.
- **Explicit peer allowlist:** Pair each device once with an `atlify1_` ticket. Any connection from an unknown Iroh `EndpointId` is rejected immediately.
- **Multi-app catch-up:** One Heim instance backs `skriv`, `tavle`, `lytt`, and future Atlify apps under isolated `(app, namespace)` arrival-order cursors (`RFC-0004`).
- **Bounded disk usage:** Enforce a strict storage cap with `--quota-mb` (for example `10240` for a 10 GB budget on a Raspberry Pi SD card).

## Quickstart

```bash
# Run locally or on a Raspberry Pi / Lightsail server
heim start --data-dir /var/lib/heim --quota-mb 10240

# Issue a 5-minute pairing ticket for an Atlify app
heim pair --data-dir /var/lib/heim --app skriv

# Inspect authorized peers and storage usage
heim status --data-dir /var/lib/heim
```

See [`deploy/heim.service`](./deploy/heim.service) for a hardened `systemd` unit and [`Dockerfile`](./Dockerfile) for container deployments.

## License

Apache-2.0. See [LICENSE](./LICENSE).
