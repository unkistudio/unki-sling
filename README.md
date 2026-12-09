# Unki Sling

Deploy local project files to remote POSIX servers over SSH.

Unki Sling is a single-user desktop application. It plans a deployment
from a local directory (git-aware or plain files), stages it with your newline
policy, streams a tar.gz over SSH, lints the staged tree, applies it atomically
per file, prunes files it previously deployed, and records a manifest so drift
can be detected later.

- Native desktop window (Tauri v2).
- No Node, no bundler, no local web server.
- Secrets in the OS keychain, with an age-encrypted vault fallback.
- Mandatory SSH host-key pinning.
- No backups: rollback is a git operation or "deploy revision".
- MIT licensed.

<img src="docs/screenshots/deployments.webp" width="1280" alt="Unki Sling deployments dashboard showing three demo deployments">

## Install

Download the latest installers from
[GitHub Releases](https://github.com/unkistudio/unki-sling/releases/latest):

- **Windows:** `Unki.Sling_<version>_x64-setup.exe` (recommended) or
  `Unki.Sling_<version>_x64_en-US.msi`.
- **Linux:** `.deb`, `.rpm` or `.AppImage`.
- **macOS:** `Unki.Sling_<version>_universal.dmg` (macOS 10.15+, Apple Silicon
  and Intel).

The Windows installers are unsigned, so SmartScreen may show "Unknown publisher";
choose **More info → Run anyway**. For the AppImage, make it executable and run
it (`chmod +x Unki.Sling_*.AppImage`).

macOS may block the first launch of a downloaded app. Open **System Settings →
Privacy & Security** and choose **Open Anyway**. If macOS reports that the app is
damaged, run `xattr -dr com.apple.quarantine "/Applications/Unki Sling.app"`.

## Run requirements

No Rust or Node is needed to install and run a release build.

- **Windows:** Windows 10 or 11. WebView2 ships with current releases; if it is
  missing, the installer downloads and installs it.
- **Linux:** WebKitGTK 4.1. The `.deb` and `.rpm` install it automatically; the
  AppImage expects it on the system.
- **macOS:** macOS 10.15 or newer. The app is universal, so one download covers
  Apple Silicon and Intel Macs.
- `git` on the local machine for git-aware source detection and revision
  deploys. Plain-folder deployments do not need it.
- A remote POSIX shell with `tar`, `gzip`, `mktemp` and `sha256sum`.

## Build

Building from source needs Rust 1.100.1 (see `rust-toolchain.toml`) and, on
Windows, the Visual Studio C++ build tools. Linux build packages are listed in
[docs/QUICKSTART.md](docs/QUICKSTART.md).

```sh
cargo build --release -p unki-sling-app
```

The binary is `target/release/unki-sling-app`.

To produce an installer, install the Tauri CLI
(`cargo install tauri-cli --locked`) and run:

```sh
cargo tauri build
```

## First run

1. Open **New deployment**.
2. Choose a server or add one inline. Test the connection, verify the SHA-256
   host-key fingerprint out of band, then trust it.
3. Pick a folder. Git repositories are detected automatically and `.gitignore`
   is respected; no source-mode choice or ignore list is required.
4. Enter the remote path. Choose a permission preset (the default keeps the
   server's existing ownership and modes) and confirm the auto-detected lint
   checks.
5. Review, then **Deploy now** and optionally **Start watching**.

After setup, each deployment card has **Deploy**, **History**, **Edit** and an
**Auto-deploy** switch. A watch can also be paused from the sidebar or the tray.

The desktop app keeps running in the tray while watching. Use the tray menu to
show the window, pause watching or quit.

Secrets are stored in the OS keychain. If the keychain is unavailable, the app
falls back to the age vault and reads `UNKI_SLING_VAULT_PASSPHRASE` at startup.

## Design

The desktop interface follows [DESIGN.md](DESIGN.md): a near-black canvas, a
single cobalt primary, thin hairlines, 6 px buttons and Inter with tight display
tracking. Cards sit one step above the canvas; code and logs are darker still.
A light theme is available in Settings.

## How a deploy works

1. **Plan** — list files using `git ls-files` or a filtered walk, stage them,
   normalise newlines if configured, and hash exact upload bytes.
2. **Diff** — compare hashes with the SQLite manifest: added, changed, deleted.
3. **Upload** — create a remote `mktemp` directory and stream tar.gz into it.
4. **Guard** — hash changed files on the server and refuse to overwrite them if
   they no longer match the manifest, unless forced.
5. **Check** — run lint commands against the staging directory only.
6. **Apply** — copy staged files, restore executable bits, optionally set
   ownership/modes, run post-deploy commands, prune only manifest-tracked files.
7. **Record** — update the manifest and the run log.

A failed check aborts before the target path is touched. Cancelling before apply
is clean; cancelling during apply can leave a partial copy, and no automatic
rollback is attempted.

## Screenshots

Screenshots use demo data.

| Changes | Activity |
| --- | --- |
| <a href="docs/screenshots/deployment-changes.webp"><img src="docs/screenshots/deployment-changes.webp" width="100%" alt="Deployment changes view with added, changed and deleted files"></a> | <a href="docs/screenshots/activity.webp"><img src="docs/screenshots/activity.webp" width="100%" alt="Activity view with run history and a deploy log"></a> |
| Review the plan before anything touches the server. | Follow every deploy, check and revision. |

| Servers | New deployment |
| --- | --- |
| <a href="docs/screenshots/servers.webp"><img src="docs/screenshots/servers.webp" width="100%" alt="Servers view with trusted and untrusted SSH hosts"></a> | <a href="docs/screenshots/wizard-review.webp"><img src="docs/screenshots/wizard-review.webp" width="100%" alt="New deployment review step summarizing server, folder and destination"></a> |
| Pin host keys before the first deploy. | Confirm the setup once, then deploy and watch. |

## Repository layout

```
crates/unki-sling-core   engine: config, secrets, SSH, source, deploy, watch
src-tauri                desktop shell and commands
ui                       static HTML, CSS and vanilla JS
docs                     quickstart and security notes
```

## Security

See [docs/SECURITY.md](docs/SECURITY.md). In short: host keys are pinned, secrets
never enter SQLite or IPC responses, every remote path is validated and quoted,
and the app opens no TCP port.

## Licence

MIT. See [LICENSE](LICENSE).
