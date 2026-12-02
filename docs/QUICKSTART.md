# Quickstart

## Install dependencies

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
```

`rusqlite` is built with the bundled SQLite, so no system SQLite package is
required.

## Build

```sh
cargo build --release -p unki-sling-cli
cargo build --release -p unki-sling-app
```

With Tauri CLI:

```sh
cargo tauri build
```

On Windows this produces an MSI and an NSIS installer under
`target/release/bundle/`, plus the release binary at
`target/release/unki-sling-app.exe`.

## Configure a deployment

The desktop app and CLI share the same SQLite database in the platform config
directory:

- Windows: `%APPDATA%\UnkiSling\unki-sling.db`
- Linux: `~/.config/unki-sling/unki-sling.db`

### Desktop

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

### CLI

```sh
export UNKI_SLING_CONFIG_DIR="$HOME/.config/unki-sling"
export UNKI_SLING_DATA_DIR="$HOME/.local/share/unki-sling"

unki-sling server add --name prod --host example.org --user deploy \
  --auth key_file --key-path ~/.ssh/id_ed25519

unki-sling server test prod
unki-sling server trust prod SHA256:replace-with-the-observed-fingerprint

unki-sling project add --name site --path ~/code/site \
  --mode auto --newline lf --exclude '*.log' --exclude node_modules

unki-sling target add --name web --project site --server prod \
  --remote /var/www/site --check php --post 'php artisan cache:clear'
```

Password or pasted-key authentication reads the secret from stdin:

```sh
printf '%s' "$PASSWORD" | unki-sling server add --name prod --host example.org \
  --user deploy --auth password --secret-stdin
```

## Deploy and verify

```sh
unki-sling deploy web --dry-run     # plan only
unki-sling deploy web               # apply
unki-sling verify web               # compare server with manifest
unki-sling runs --target web        # recent runs
unki-sling revisions web            # recent git revisions
unki-sling deploy web --ref <sha>   # deploy without touching the worktree
unki-sling watch web                # redeploy on save
```

A run aborts before touching the remote path if a lint check fails. A run aborts
if a file changed on the server since the manifest was recorded; use `--force`
only after inspecting the difference.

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

**Host key is not trusted.** Run `server test`, verify the fingerprint, then
`server trust`. A changed fingerprint blocks deploys until re-trusted.

**`git ls-files` fails.** Confirm the local path is a git working tree and `git`
is on `PATH`, or switch the project to files mode.

**Apply fails with a permission error.** Enable `sudo` on the server entry, or
deploy as a user that owns the target tree.

**A check command is missing.** The check runs on the server, not locally.
Install the interpreter (PHP, Node, Python, bash) or remove the check.

**Secrets unavailable on a headless Linux box.** The OS keychain may be absent.
Set `UNKI_SLING_VAULT_PASSPHRASE`, then re-enter and save the secret; it is
written to the age vault at `<config>/secrets.age`.

**A deploy was cancelled mid-apply.** Apply is per-file. Inspect the target and
run a dry run followed by a normal deploy. No automatic rollback is attempted.
