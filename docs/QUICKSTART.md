# Quickstart

## Install

Download the latest installers from
[GitHub Releases](https://github.com/unkistudio/unki-sling/releases/latest):

- **Windows:** `Unki.Sling_<version>_x64-setup.exe` (recommended) or
  `Unki.Sling_<version>_x64_en-US.msi`.
- **Linux:** `.deb`, `.rpm` or `.AppImage`.
- **macOS:** `Unki.Sling_<version>_universal.dmg` (macOS 10.15+, Apple Silicon
  and Intel).

The Windows installers are unsigned, so SmartScreen may show "Unknown publisher";
choose **More info → Run anyway**. For the AppImage, run
`chmod +x Unki.Sling_*.AppImage` first.

macOS may block the first launch of a downloaded app. Open **System Settings →
Privacy & Security** and choose **Open Anyway**. If macOS reports that the app is
damaged, run `xattr -dr com.apple.quarantine "/Applications/Unki Sling.app"`.

Installing does not require Rust or Node; those are only needed for source
builds.

## Build dependencies

### Windows

1. Install Rust stable (1.100.1) with `rustup`.
2. Install the Visual Studio C++ build tools if `rustup` has not already
   configured a linker.
3. WebView2 is present on current Windows 10 and 11 installations. If the app
   window is blank, install the Evergreen WebView2 Runtime.
4. Optional, for installers: `cargo install tauri-cli --locked`. Daily builds do
   not need it.

### Linux

```sh
# Debian / Ubuntu
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev librsvg2-dev libgtk-3-dev

# Fedora
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config webkit2gtk4.1-devel \
  libappindicator-gtk3-devel librsvg2-devel gtk3-devel

# Arch / CachyOS
sudo pacman -S --needed base-devel pkgconf webkit2gtk-4.1 gtk3 \
  libayatana-appindicator librsvg
```

On GNOME, install `gnome-shell-extension-appindicator` as well; without it the
app runs but the tray icon is not shown.

`rusqlite` is built with the bundled SQLite, so no system SQLite package is
required.

### macOS

1. Install the command line tools so `git` and a linker are available:
   `xcode-select --install`.
2. Install Rust stable (1.100.1) with `rustup`.
3. For a universal build, add both architectures:
   `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

No Homebrew packages are required. Xcode is not needed, only the command line
tools.

## Build

```sh
cargo build --release -p unki-sling-app
```

With Tauri CLI:

```sh
cargo tauri build
```

On Windows this produces an MSI and an NSIS installer under
`target/release/bundle/`, plus the release binary at
`target/release/unki-sling-app.exe`.

On macOS, add the architecture target to produce a universal bundle:

```sh
cargo tauri build --target universal-apple-darwin
```

That writes a `.app` and a `.dmg` under
`target/universal-apple-darwin/release/bundle/`.

## Configure a deployment

The desktop app stores its SQLite database in the platform config directory:

- Windows: `%APPDATA%\UnkiSling\unki-sling.db`
- Linux: `~/.config/unki-sling/unki-sling.db`
- macOS: `~/Library/Application Support/unki-sling/unki-sling.db`

Open the app and:

1. **New deployment** starts a four-step wizard: Server, Folder, Destination,
   Review.
2. On the server step, choose an existing server or add one. **Test connection**
   prints the SHA-256 host-key fingerprint and checks for `tar`, `gzip`,
   `mktemp` and `sha256sum`. Trust the fingerprint to continue.
3. On the folder step, pick the local directory. Git repositories are detected
   automatically and `.gitignore` is respected. A plain folder skips common junk
   such as `node_modules`, `.venv`, `.DS_Store` and `dist` by default. All of
   this is visible in the preview and editable under Advanced.
4. On the destination step, enter the absolute remote path, choose a permission
   preset and confirm the detected lint checks.
5. On Review, choose **Deploy now** and/or **Start watching**, then **Finish**.
6. From the deployment card or detail page, use **Deploy**, **History**,
   **Check server**, **Edit** or the **Auto-deploy** switch.

The separate Projects and Targets pages are gone; a deployment is the single
user-facing object.

## Deploy and verify

Use **Deploy** on a deployment card or detail page to apply the current files.
**Check server** compares the remote tree with the stored manifest. **History**
lists past runs, opens their logs, and can deploy a previous git revision.

A run aborts before touching the remote path if a lint check fails. A run aborts
if a file changed on the server since the manifest was recorded; review the
difference and confirm before forcing it.

## Permissions

Permissions are off by default. When enabled:

- The SSH user must be root or have a `sudo` command configured on the server.
- Directory, file and executable modes are applied to deployed paths only.
- Ownership is skipped with a warning when the user is neither root nor sudo
  capable.
- Executable files come from git mode bits, or from `.sh`, `.bash`, `.pl`, `.py`
  and `.rb` extensions for untracked files.

## Watching

Watch mode uses `notify`, debounces bursts for 500 ms, ignores `.git` and the
deployment's exclude rules, and runs one deploy at a time per deployment.
Additional changes during a run wait for the next burst. Toggle **Auto-deploy**
on a deployment card or its detail header, or pause all watching from the
sidebar or tray. The desktop app keeps watching when the window is hidden.

`git reset --hard` changes files on disk, so watch picks it up and redeploys.

## Troubleshooting

**Host key is not trusted.** Use **Test connection**, verify the fingerprint,
then trust it. A changed fingerprint blocks deploys until re-trusted.

**`git ls-files` fails.** Confirm the local path is a git working tree and `git`
is on `PATH`, or switch the project to files mode.

**Apply fails with a permission error.** Enable `sudo` on the server entry, or
deploy as a user that owns the target tree.

**A check command is missing.** The check runs on the server, not locally.
Install the interpreter (PHP, Node, Python, bash) or remove the check.

**Secrets unavailable.** The OS keychain may be absent. Set
`UNKI_SLING_VAULT_PASSPHRASE`, then re-enter and save the secret; it is written
to the age vault at `<config>/secrets.age`.

**macOS asks for the login keychain after an update.** The app is signed per
build, so macOS treats each update as a new app. Approve the prompt once for the
current version; the stored secrets remain valid.

**A deploy was cancelled mid-apply.** Apply is per-file. Inspect the target and
run a dry run followed by a normal deploy. No automatic rollback is attempted.
