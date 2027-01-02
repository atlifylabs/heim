# <picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/atlifylabs/standards/main/assets/logos/heim-dark.svg"><img src="https://raw.githubusercontent.com/atlifylabs/standards/main/assets/logos/heim-light.svg" width="40" height="40" align="center" alt=""></picture> Heim (Home)

> A self-hosted node that holds encrypted changes until your other devices come online. Your devices keep the decryption keys.

[atlify.com/heim](https://atlify.com/heim) · [RFC-0004](https://github.com/atlifylabs/standards/blob/main/rfcs/RFC-0004-personal-home-node.md) · [Relay Status](https://atlify.com/status) · `Apache-2.0`

---

## Install

For Linux x86_64, Linux ARM64 and Apple Silicon. [Review the installer](https://www.atlify.com/heim.sh) or [download a release](https://github.com/atlifylabs/heim/releases/latest).

```bash
curl -fsSL https://www.atlify.com/heim.sh | bash
```

## Atlify Home preview

**Heim stays awake so your other devices don’t have to.** A phone can save a playback position, go offline and leave an encrypted record for a computer to read hours later. Direct pairing still works without a home. This section requires matching development builds of the server, SDK and apps. The release installer above supplies the older protocol.

Start with an empty directory on a trusted LAN. Choose a reserved IPv4 address for the node. Allow inbound UDP on the chosen interface and port only from the intended network. Keep the address stable across reboots.

```sh
umask 077
export HEIM_DATA_DIR=./home-preview
mkdir -p "$HEIM_DATA_DIR"
export HEIM_BIND=192.168.1.20:43517
export HEIM_LOCAL_ONLY=true HEIM_SCOPED=true HEIM_QUOTA_MB=512
heim start
```

From another terminal with the same environment, run the following as the service account. Send the SVG to a private display renderer.

```sh
heim setup --address "$HEIM_BIND" --svg
```

1. In [Heim on Android](clients/README.md) choose **Set up home**. Verify the eight characters on both displays and approve. Each new code replaces the previous one and expires after five minutes or a restart. The phone becomes the owner. Save a recovery kit.
2. On Windows choose **Heim → Connect apps**. Select Lytt, Skriv or Ark. The [Lytt audio preview](clients/README.md#lytt-audio-preview) has a separate checkbox for desktop audio backup. On Android choose **Lytt → Settings → Heim → Connect audio** to request file access for the phone. Audio and listening progress are independent. On the phone choose **Heim → Add computer**. Compare the code and review each permission. A single approval covers those installations. Each gets its own credentials.
3. In Lytt or Skriv on the same phone, choose **Settings → Heim → Connect to Heim**. Review the app’s request in Heim. For Skriv, pair the phone and computer directly and start Desktop Sync on Android. Enable home sync separately in each app. Enrolling Windows first or the phone app first reaches the same collection.
4. Use **Connected devices** on Android or **Devices** on Windows to review or revoke groups. Windows can view storage and remove other groups. Only the owner can approve access or replace the recovery kit. Direct pairings, previously copied data and local keys remain after revocation.

### Losing the owner phone

Choose **Recovery kit** in Heim on Android. Save the encrypted file somewhere independent of the phone. Record its code separately, verify the last eight characters and activate the kit. A new kit replaces the previous one. Keep both parts private even after replacement. Together they can reveal the root used to recover app collections.

On a replacement phone, use **Restore access** in a fresh copy of Heim on the same home network. Open the file, enter the code, verify the displayed home and confirm. The original node and address must still be available. Restoration consumes the kit, replaces both owner identities and revokes linked phone apps and pending requests. Active computers keep their grants. Review devices, reconnect phone apps, restore any direct pairings and save a new kit.

Keep separate backups of the node and your local files. Restoring authority does not recreate a lost node or rotate the content keys.

The [scoped server](src/access.rs) accepts only the access and v2 replica protocols. Access is checked for the calling endpoint, application and collection on every request. Blob operations are unavailable. Enabling scoped access persists in the database and refuses a populated v1 node. Back up the database and node identity before switching. Avoid running older binaries on the new database.

### A headless Pi

Windows can show the same temporary code without a panel. With the .NET Framework compiler, build [HomeSetup.cs](deploy/HomeSetup.cs) from the repository root.

```powershell
& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /target:winexe /platform:x64 /optimize+ /out:HomeSetup.exe deploy\HomeSetup.cs
```

Place `node.txt` next to `HomeSetup.exe`. The single line contains the public node ID in hex, a space and the reachable IPv4 address and port. The Windows preview apps look for this file under `%LOCALAPPDATA%\Atlify\Home`. Run `.\HomeSetup.exe my-home` using an existing trusted SSH host alias in WSL Ubuntu. The SSH account needs permission to run the setup command as the Heim user. The window obtains a temporary code on demand and keeps it in memory. The network address in the locator must match the node. Only the owner needs this helper.

### A Wi-Fi appliance

[commission.py](deploy/commission.py) is a prototype for an appliance with USB-C power, a 400 × 300 monochrome display and Wi-Fi. It uses [Wi-Fi Easy Connect](https://developer.android.com/develop/connectivity/wifi/wifi-easy) and a [DPP-enabled supplicant](https://android.googlesource.com/platform/external/wpa_supplicant_8/+/refs/heads/main/wpa_supplicant/README-DPP). No touch input or Bluetooth is required.

- Start the scoped daemon first. If the address is assigned later, restrict access at the firewall before binding a wildcard address. Configure DHCP and a persistent, writable network configuration. Use a dedicated account with access to the Wi-Fi control socket and home state.
- Run `python3 -I deploy/commission.py --interface wlan0 --screen /run/heim-private/setup.svg` with a private runtime directory on tmpfs. Give the panel driver the minimum access needed. The first scan uses the phone's system Wi-Fi setup. Once connected, scan again to claim the home. An existing network profile takes precedence over opening provisioning again.
- Clear the panel when the file disappears, the controller stops or the deadline passes. Return to the aggregate display after setup. An unpowered E-Ink screen may retain a stale image. Never feed a setup frame to the dashboard. The panel driver, Wi-Fi firmware and physical scan still need validation on the intended hardware.

## Architecture

| Path | Stack | Responsibility |
|---|---|---|
| `src/{main,server,proto,store}.rs` | Rust + `atlify-net` + `atlify-identity` + SQLite WAL | `/atlify/heim/replica/1` Postcard RPC server, peer allowlist, blind envelope store, BLAKE3 blob store, `--quota-mb` enforcement |
| [clients](clients/README.md) | Android, Windows and Rust | Foreground setup, requests, access management and recovery |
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

## Running a v1 node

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

## Pairing and access on a v1 node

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
