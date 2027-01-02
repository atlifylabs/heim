# Heim (Home) for Android and Windows

**Heim stays awake so your other devices don’t have to.**

A direct link is still the fastest way to exchange changes while devices are online together. An optional home keeps encrypted changes so a device can catch up later. The only always-on process lives on the home node. Close either manager after setup. Pausing home sync leaves direct connections alone.

These are preview clients for a [scoped home](../README.md#atlify-home-preview). Use matching builds and a fresh home for this flow. Existing app-owned previews and populated v1 nodes need their original clients. Keep their keys and data separate.

## Which screen am I using?

**Open Heim** in a Windows app launches the Windows manager. Home shows storage, connected apps and recovery status. Open **Devices** to review access. Press **Ctrl+1** through **Ctrl+4** to switch sections or **F5** to refresh Home. In **Appearance**, choose System, Light or Dark.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="windows/docs/home-dark.png">
  <img src="windows/docs/home-light.png" alt="Heim on Windows showing sample storage, connected apps, device approvals and recovery status.">
</picture>

[Light](windows/docs/home-light.png) · [Dark](windows/docs/home-dark.png)

The Pi runs the home service without a desktop. Its optional [E-Ink display](../deploy/panel.py) renders local status summaries. The owner phone handles setup and approvals.

## Set up once

1. Connect the home, phone and PC to the same trusted network. Reserve the home’s address. On a headless Pi, open **Heim → Show setup code** on the configured Windows computer. The optional helper requests a five-minute code over your existing SSH connection.
2. In **Heim on Android → Set up home**, scan the code. If using an appliance with Wi-Fi Easy Connect, complete the system Wi-Fi prompt first and then scan the setup code. Check the eight characters on both screens before you make this phone the owner. Keep codes private.
3. In **Recovery kit**, save the encrypted file somewhere you can reach without your phone. Record the separate code, confirm its last eight characters and activate the kit. Keep both parts private and apart.
4. On Windows, open **Heim → Connect apps**. Select the apps you want and choose **Create request**. Use **Add computer** on Android, check the code and each permission, and approve. Keep the Windows dialog open until it reports success.
5. In each phone app you use, open **Settings → Heim → Connect to Heim**. Review the request in Heim. Enable home sync separately in each app on each device. You can enroll either platform first. Closing Heim leaves those apps independent.

A later computer request adds another group. You can also join just one collection from a Windows app’s settings without installing the Windows manager. Apps keep their own credentials. No VPN or background manager is required.

| App | What goes through this home | What stays separate |
|---|---|---|
| Lytt progress (`lytt`) | The phone saves podcast and audiobook positions. Windows reads them for matching tracks. | Audio, artwork, queues and playlists |
| Lytt audio (`lytt-media`, preview) | Separately approved phones and computers can back up encrypted tracks and browse, stream or download them. | Listening progress, queues and playlists |
| Skriv | Text drafts and earlier text edits in conversations known to both devices | Messages, sending and attachments. Pair directly once and keep Desktop Sync enabled on the phone. |
| Ark | Local notes in the Windows preview can sync with another enrolled desktop | Other files and unrelated collections |
| Heim | Storage totals, recovery status and access groups | Reading content, issuing new approvals or replacing the owner from Windows |

### Lytt permissions

These are two permissions for one app. Choose progress alone to keep your audio on your devices, or audio alone to stream and back up tracks. A computer can request both together. A phone can grant or remove each separately. Neither is required for live handoff over a direct Lytt connection.

### Lytt audio preview

Use matching builds of the scoped server, Heim on Android and Lytt. In Lytt on the phone, open **Settings → Heim → Connect audio**. Review the file permission in Heim. For a computer select **Lytt audio** under **Heim → Connect apps** on Windows and approve the request on Android. You can add audio to a computer that already reads progress.

Turn on **Audio access** in Lytt under **Settings → Heim** on the phone or **Settings → Devices → Heim** on desktop. This allows streaming when another player sleeps. Listening progress has its own permission.

To include new imports and downloads automatically, enable **Back up this phone** or **Back up this computer** once on the source device. Backups include embedded tags and artwork. The phone uses Wi-Fi or Ethernet. The count in Lytt reflects acknowledged tracks. Use Heim to check how much storage remains. Directly paired players can also share download limits and backup settings with permission from the device being changed.

The server counts encrypted parts against the shared storage quota. It cannot see track names. Interrupted uploads and earlier versions may still use space. There is no automatic cleanup yet. Keep original files and monitor capacity. The owner can revoke a group to stop future reads. Copies already saved on a computer stay there.

## Review or recover

Use **Connected devices** on Android or **Devices** on Windows. Removing a group stops its future access. Local copies and earlier content keys remain. Remove other groups separately. Check the roster before retrying an interrupted Windows request. Existing profiles are never overwritten automatically.

On a replacement phone, use **Restore access** in a fresh installation of Heim. Open the latest activated file, enter its code, verify the home and confirm. This requires the original running home and address. Approvals for the old phone and pending requests expire. Active computers stay connected. Review their access, reapprove phone apps, restore direct pairings as needed and save a new kit. Keep independent backups. The kit restores authority and access to collections on that node. It cannot rebuild a destroyed node, recover a lost phone’s local data or rotate content keys.

## Build the preview

From this directory, use stable Rust and the pinned SDK in `Cargo.lock`. Keep the [Android libraries](https://github.com/atlifylabs/android/tree/a5e312238c61b8dd4cff32a676d7710d14d631a8) in an `android` checkout next to the `heim` repository.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

For Android, use JDK 17, Gradle 8.10.2, SDK 35, Build Tools 34.0.0 and NDK 27.1.12297006. Install BoltFFI 0.32.1 and the Android Rust targets. Use matching signing certificates for Heim, Lytt and Skriv. Local builds fall back to a debug keystore. Distribution builds must pass `-PstrictReleaseSigning` with private signing properties.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install boltffi_cli --version 0.32.1 --locked
(cd heim-ffi && boltffi pack android --release)
(cd android && gradle :app:testReleaseUnitTest :app:assembleRelease)
```

Pass `-Pemulator` to include x86_64. Use a disposable node and emulator for tests. Avoid copying real recovery kits or ownership codes to a simulator.

For Windows x64 with the .NET Framework compiler and Visual Studio C++ build tools installed, run the following in PowerShell.

```powershell
cargo build --locked --release -p heim-control
.\windows\build.ps1 -Helper .\target\release\heim-control.exe
```

Install `Heim.exe`, `heim-control.exe` and both icons from `windows\dist` together in `%LOCALAPPDATA%\Programs\Heim`. Use the public locator in `%LOCALAPPDATA%\Atlify\Home\node.txt` or select the file in **Connect apps**. It contains the 64-character public node ID, a space and its LAN address with port. For the optional Pi display helper, place `HomeSetup.exe` and a single existing WSL Ubuntu SSH alias in `ssh-host.txt` beside that locator. See [headless Pi setup](../README.md#a-headless-pi) for the SSH prerequisites.
