# Heim — Repository Agent Rules

Follow [`atlifylabs/standards`](https://github.com/atlifylabs/standards) and `RFC-0004`.

- **License:** Apache-2.0
- **ALPN:** v1 nodes use `/atlify/heim/replica/1`. Scoped homes use `/atlify/heim/access/1` and `/atlify/heim/replica/2` exclusively.
- **Zero-knowledge invariant:** Heim must never require or store plaintext application payloads or workspace decryption keys.
- **Build & Test:** `mbx test` and `mbx clippy --all-targets -- -D warnings`
- **Privacy:** Commit strictly as `kongeskog <330192975+kongeskog@users.noreply.github.com>`.
