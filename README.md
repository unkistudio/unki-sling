# Unki Sling

Deploy local project files to remote POSIX servers over SSH.

Unki Sling is a single-user desktop application and CLI. It plans a deployment
from a local directory (git-aware or plain files), stages it with your newline
policy, streams a tar.gz over SSH, lints the staged tree, applies it atomically
per file, prunes files it previously deployed, and records a manifest so drift
can be detected later.

- Native desktop window (Tauri v2) and a `unki-sling` CLI.
- No Node, no bundler, no local web server.
- Secrets in the OS keychain, with an age-encrypted vault fallback.
- Mandatory SSH host-key pinning.
- No backups: rollback is a git operation or "deploy revision".
- MIT licensed.

## Requirements

- Rust 1.100.1 (see `rust-toolchain.toml`).
- `git` on the local machine only for git source mode and revision deploys.
- A remote POSIX shell with `tar`, `gzip`, `mktemp` and `sha256sum`.
- Windows: WebView2 (installed with current Windows releases).
- Linux desktop build: WebKitGTK 4.1 and libayatana-appindicator development
  packages.

## Build

```sh
cargo build --release -p unki-sling-cli
cargo build --release -p unki-sling-app
```

The binaries are `target/release/unki-sling` and
`target/release/unki-sling-app`.

To produce an installer, install Tauri CLI and run:

```sh
cargo tauri build
```

Linux notes and the exact package list are in [docs/QUICKSTART.md](docs/QUICKSTART.md).

## First run

1. Add a server, choose key-file, pasted-key or password authentication.
2. Test the connection and verify the SHA-256 host-key fingerprint out of band.
3. Trust the fingerprint.
4. Add a project: local path, source mode (`auto`, `git`, `files`), include and
   exclude rules, newline policy.
5. Add a target: project, server, remote path, checks, optional permissions.
6. Preview the changes, dry-run, then deploy.

The desktop app keeps running in the tray while watching. Use the tray menu to
show the window, pause watching or quit.

## CLI

```sh
unki-sling server add --name prod --host example.org --user deploy \
  --auth key_file --key-path ~/.ssh/id_ed25519
unki-sling server test prod
unki-sling server trust prod SHA256:...
unki-sling project add --name site --path ~/code/site --mode auto --newline lf
unki-sling target add --name web --project site --server prod \
  --remote /var/www/site --check php --apply-permissions \
  --owner www-data --group www-data --dir-mode 755 --file-mode 644
unki-sling deploy web --dry-run
unki-sling deploy web
unki-sling verify web
unki-sling revisions web
unki-sling deploy web --ref <sha>
unki-sling watch web
```

Secrets are read from stdin (`--secret-stdin`, `--passphrase-stdin`), never from
a command-line value. For the age vault fallback, set
`UNKI_SLING_VAULT_PASSPHRASE` before starting the CLI or app.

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

## Repository layout

```
crates/unki-sling-core   engine: config, secrets, SSH, source, deploy, watch
crates/unki-sling-cli    clap binary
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
