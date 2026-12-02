# Unki Sling — Build Plan

This document is self-contained. A fresh agent can start in this folder with no
other context. Read it fully before writing code, then follow "Build order".

---

## 1. What we are building

**Unki Sling** is a single-user desktop app for deploying local project files to
remote POSIX servers over SSH.

It replaces a set of PowerShell scripts that currently do this workflow for two
projects on a test web server. The app must implement the same semantics, with a
proper desktop UI, and must remain generic enough to deploy any directory tree to
any SSH server.

Core workflow:

1. Define a **server** (host, user, auth).
2. Define a **project** (local path, source mode, ignore rules, newline policy).
3. Define a **target** (project + server + remote path + permissions + checks).
4. Preview what will change.
5. Deploy: stage locally, stream a tarball over SSH, run checks on the staged
   tree, apply, set permissions, prune deleted files.
6. Watch the project and redeploy on save.
7. Verify drift, view history, deploy an older git revision when needed.

There are **no backups**. Rollback is a local git operation (`git reset --hard`,
then let the watcher redeploy) or "deploy revision <sha>" from the app.

No Example branding, hostnames, paths, PHP assumptions or internal identifiers may
appear in the product. The current environment is only a test fixture.

## 2. Locked decisions

| Item | Decision |
| --- | --- |
| Product name | Unki Sling |
| Binary | `unki-sling` (CLI); desktop binary `unki-sling-app` |
| App id | `com.unkisling.app` |
| Language | Rust (stable, edition 2021) |
| Desktop shell | Tauri v2, native window |
| Frontend | Static HTML + CSS + vanilla JS, no Node, no bundler |
| Platforms | Windows first; Linux also supported |
| Licence | MIT |
| Data | Local SQLite + OS keychain |
| Rollback | Local git revisions; optional server snapshots are off by default |
| Branding | Generic public tool |
| GitHub/CI | Out of scope for this phase; build and run locally |

## 3. Non-goals for v0.1

- Multi-user or server-hosted mode.
- LDAP/AD login.
- Auto-update.
- macOS builds (code should stay portable, but do not spend time on it).
- Windows remote targets (POSIX shell + tar first).
- Built-in editor, terminal or file browser.
- GitHub Actions / release automation.

## 4. Tech stack and crates

Workspace with three packages plus the Tauri app:

- `crates/unki-sling-core` — all logic, no Tauri dependency.
- `crates/unki-sling-cli` — `clap` binary named `unki-sling`.
- `src-tauri` — Tauri app, package `unki-sling-app`, depends on the core.
- `ui/` — static frontend.

Suggested crates:

| Concern | Crate |
| --- | --- |
| SSH | `russh` (pure Rust). Fallback if blocked: `ssh2`. |
| Tar/gzip | `tar`, `flate2` |
| Watch | `notify` |
| SQLite | `rusqlite` with `bundled` |
| Secrets | `keyring` (v3) + `age` fallback |
| CLI | `clap` |
| Async | `tokio`, `tokio-util` (CancellationToken) |
| Serialization | `serde`, `serde_json` |
| Hashing | `sha2` |
| Temp dirs | `tempfile` |
| Local walk | `walkdir`, `globset` |
| Paths | `directories` |
| Logging | `tracing`, `tracing-subscriber`, `tracing-appender` |
| Errors | `thiserror` in core, `anyhow` at app/CLI boundaries |
| IDs/time | `uuid`, `chrono` or `time` |
| HTTP checks | `reqwest` with `rustls-tls` |
| Open browser | `open` |
| Key parsing | `ssh-key` |
| Hash/secret hygiene | `zeroize`, `secrecy` |

Tauri plugins: `dialog`, `opener`, `single-instance`, `autostart`,
`notification`. Do **not** add the shell plugin.

Frontend: `Pico.css` for base styling, custom CSS for the app, plain JS using
`window.__TAURI__.invoke` and `window.__TAURI__.event`. Set
`app.withGlobalTauri: true`.

## 5. Workspace layout

```
unki-sling/
├── Cargo.toml                    # workspace
├── rust-toolchain.toml           # stable
├── crates/
│   ├── unki-sling-core/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── config/           # SQLite, migrations, models
│   │   │   ├── secret/           # keyring + age vault
│   │   │   ├── ssh/              # russh client, host keys, exec, tar stream
│   │   │   ├── source/           # git / filesystem planning
│   │   │   ├── deploy/           # stage, checks, apply, prune, manifest, drift
│   │   │   ├── watch/            # notify + debounce + queue
│   │   │   ├── check/            # presets + custom command rendering
│   │   │   ├── health/           # HTTP + remote command checks
│   │   │   └── jobs/             # queue, concurrency, cancellation, events
│   │   └── Cargo.toml
│   └── unki-sling-cli/
│       ├── src/main.rs           # clap subcommands
│       └── Cargo.toml
├── src-tauri/
│   ├── src/main.rs               # commands, events, tray, lifecycle
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   └── icons/
├── ui/
│   ├── index.html
│   ├── app.js
│   ├── styles.css
│   └── pico.min.css
├── docs/
│   ├── SECURITY.md
│   └── QUICKSTART.md
├── LICENSE                       # MIT
├── CHANGELOG.md
└── PLAN.md
```

Tauri config essentials:

```json
{
  "productName": "Unki Sling",
  "identifier": "com.unkisling.app",
  "build": { "frontendDist": "../ui" },
  "app": {
    "withGlobalTauri": true,
    "windows": [{ "title": "Unki Sling", "width": 1280, "height": 840 }],
    "security": {
      "csp": "default-src 'self'; img-src 'self' asset: data:; style-src 'self' 'unsafe-inline'"
    }
  }
}
```

No `devUrl` and no `beforeDevCommand`; the static `ui/` directory is the
frontend. Do not introduce `npm`.

## 6. Data model

SQLite in the app data directory. Use `PRAGMA user_version` for migrations.

```sql
CREATE TABLE servers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  host TEXT NOT NULL,
  port INTEGER NOT NULL DEFAULT 22,
  username TEXT NOT NULL,
  auth_type TEXT NOT NULL,          -- key_file | key_text | password | agent
  key_path TEXT,
  secret_ref TEXT,
  host_key_fingerprint TEXT,
  sudo TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  local_path TEXT NOT NULL,
  source_mode TEXT NOT NULL,        -- auto | git | files
  include_json TEXT,
  exclude_json TEXT,
  newline TEXT NOT NULL,            -- preserve | lf
  created_at TEXT NOT NULL
);

CREATE TABLE targets (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  server_id TEXT NOT NULL REFERENCES servers(id),
  name TEXT NOT NULL,
  remote_path TEXT NOT NULL,
  owner TEXT,
  group_name TEXT,
  dir_mode TEXT,
  file_mode TEXT,
  exec_mode TEXT,
  apply_permissions INTEGER NOT NULL DEFAULT 0,
  checks_json TEXT,
  post_commands_json TEXT,
  watch INTEGER NOT NULL DEFAULT 0,
  protected INTEGER NOT NULL DEFAULT 0,
  health_json TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE manifests (
  target_id TEXT NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
  path TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  size INTEGER NOT NULL,
  deployed_at TEXT NOT NULL,
  PRIMARY KEY (target_id, path)
);

CREATE TABLE runs (
  id TEXT PRIMARY KEY,
  target_id TEXT NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,               -- deploy | dry_run | verify | rollback
  mode TEXT NOT NULL,
  ref TEXT,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  status TEXT NOT NULL,             -- running | ok | failed | cancelled
  added INTEGER NOT NULL DEFAULT 0,
  changed INTEGER NOT NULL DEFAULT 0,
  deleted INTEGER NOT NULL DEFAULT 0,
  pruned INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0,
  log_path TEXT
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
```

Secrets are never stored in SQLite. `secret_ref` points to a keychain entry
(service `unki-sling`, account = UUID). On systems without a keyring, fall back
to an age-encrypted vault file in the app data directory.

App paths:

- Windows: `%APPDATA%\UnkiSling` (config/DB), `%LOCALAPPDATA%\UnkiSling` (logs/cache).
- Linux: `~/.config/unki-sling`, `~/.local/share/unki-sling`.
- Database: `unki-sling.db`.
- Logs: `logs/` with daily files; run logs capped (e.g. 2 MB each).

## 7. Core behaviour

### 7.1 Source planning

- `source_mode = git`: use the local `git` CLI:
  `git ls-files --cached --others --exclude-standard -- <roots>`.
  This includes tracked files (clean or modified) and untracked non-ignored
  files. Requires `git` only for this mode.
- `source_mode = files`: `walkdir` over the local path; include/exclude
  `globset` patterns; skip nothing by default except `.git` internals.
- `source_mode = auto`: use git if `<local_path>/.git` exists, else files.
- Map local relative paths to remote relative paths with `/` separators.
- Reject NUL, absolute remote paths, `..` components and symlinks that escape
  the root.
- Newline policy:
  - `preserve`: upload bytes exactly.
  - `lf`: convert CRLF -> LF for text extensions
    (`.php .js .css .html .htm .json .md .txt .sql .svg .xml .yml .yaml .sh .py
    .pl .conf .ini .inc .env .htaccess .bat .ps1 .csv .tsv`).
  - Detect binary files by extension; do not convert them.

### 7.2 Deploy pipeline

States, all cancellable:

1. **Plan** — compare source file hashes/sizes with the target manifest:
   added, changed, deleted, total bytes. Build a preview object.
2. **Stage** — copy files into a `tempfile` directory using remote relative
   paths; apply newline policy; compute SHA-256 for each.
3. **Upload** — create a tar.gz in memory on disk and stream it through an SSH
   `exec` of `mkdir -p <stage> && tar -xzf - -C <stage>`.
   Remote stage path: `mktemp -d /tmp/unki-sling.XXXXXX` (configurable base).
4. **Checks** — run configured commands against `<stage>` only. A non-zero exit
   aborts before apply. Capture stdout/stderr into the run log.
5. **Apply** — upload a generated shell script and run it:
   - copy staged files into `<remote_path>` with `cp -a`;
   - optionally `chown`/`chgrp` and `chmod` dirs/files;
   - restore executable bits for files whose manifest/plan marks them executable;
   - run post-deploy commands;
   - prune `deleted` paths only if they appear in the previous manifest and are
     inside `<remote_path>`;
   - never delete runtime/ignored files that were never deployed by the app.
6. **Record** — update manifests and the run row; write the run log.

The apply script must validate every path: no `..`, no absolute paths, no
backslashes, and only the allowed target root. Quote all paths.

### 7.3 Checks

Presets (stored as command templates):

- PHP: `find . -type f -name '*.php' -print0 | xargs -0 -n1 php -l`
- Node: `find . -type f -name '*.js' -print0 | xargs -0 -n1 node --check`
- Python: `python3 -m compileall -q .`
- Shell: `find . -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n`
- None.

Custom commands receive `{stage}` substituted with the shell-quoted staging
path. Commands run with `sh -lc` from the staging directory.

### 7.4 Permissions

- Default: do not change ownership or modes (`apply_permissions = false`).
- When enabled, use the target profile:
  - owner, group,
  - directory mode, file mode, executable mode.
- If the SSH user is not root and `sudo` is empty, warn and skip ownership.
- For the current fixture: site target uses `755/644`; example-site uses
  `750/640` with executables `750`.

### 7.5 Manifests and prune

- SQLite `manifests` is the source of truth; do not write manifest files on the
  server.
- On apply, update rows for deployed files and delete rows for pruned files.
- Prune only paths present in the old manifest and missing from the new plan.

### 7.6 Drift guard

Before overwriting a file that already exists on the server, compare its remote
SHA-256 with the stored manifest hash. If it differs, abort with a clear message
unless the run is forced (`--force` / "Deploy anyway" in the UI).

Use one remote command per deploy to hash candidate files (e.g.
`sha256sum` over a NUL-separated list) rather than one SSH call per file.

### 7.7 Watch

- `notify` recursive watcher per watched target.
- 500 ms debounce; coalesce all paths from one burst into one deploy.
- Ignore `.git`, the configured exclude globs, and any path that is not
  deployable per the source mode.
- One active run per target; queue additional triggers.
- Watch continues when the window is hidden to the tray; stops on Quit or when
  the target's watch toggle is off.

### 7.8 Rollback

- If the project is a git repo, list revisions
  (`git log --format=%H%x09%h%x09%cI%x09%s -n 50`).
- "Deploy revision" builds the source set from `git archive <sha>` into a temp
  directory, then runs the normal stage/checks/apply pipeline without touching
  the working tree.
- Optional server snapshots (`tar` of the target root before apply) are off by
  default, stored under the remote temp dir or a configured path, with a small
  retention count.

### 7.9 Health checks

- HTTP: URL, expected status, timeout; run from the local machine after apply.
- Remote command: optional, run on the server after apply.
- Failures mark the run `failed` but do not roll back automatically.

### 7.10 Jobs and concurrency

- In-memory job queue in the app; each run has a UUID and a
  `CancellationToken`.
- Max one active deploy per target; per-server concurrency setting (default 1).
- Events emitted to the UI for log lines and state changes.
- Cancellation closes the SSH session; remote staging is cleaned up on a
  best-effort basis.

## 8. SSH layer

Use `russh` (pure Rust). Required capabilities:

- Connect with password, key file, pasted key, or agent (agent can be phase 2 if
  it blocks progress; key/password are mandatory for v0.1).
- Host key callback:
  - If the server has no stored fingerprint, return the fingerprint to the UI
    and require explicit trust before saving.
  - If it differs from the stored value, block with a clear error.
- Execute commands with stdout/stderr capture and an exit status.
- Stream a tar.gz into a remote command's stdin.
- Cancellation and timeouts.
- Optional `sudo` prefix applied to privileged commands.

Remote prerequisites to document and check in "Test connection":

- POSIX shell, `tar`, `gzip`, `mktemp`, `sha256sum`.
- `chown`/`chmod` only when permissions are enabled.
- No `rsync` requirement. Do not shell out to local `ssh`, `scp`, `sshpass` or
  `tar`.

If `russh` blocks progress after a reasonable proof of concept, fall back to
`ssh2` (libssh2) and document the C build requirements.

## 9. Secrets

- `keyring` service name `unki-sling`; account is a UUID stored as `secret_ref`.
- Never return secret values over Tauri IPC. The UI only learns whether a secret
  is set.
- Redact secret-looking values from logs.
- Fallback: age-encrypted vault at `<config>/secrets.age`, unlocked with a
  passphrase at app start. Do not store the passphrase.
- Export/import of configuration must exclude secrets.

## 10. Tauri app

### Commands

```
list_servers
save_server(server)
delete_server(id)
test_server(id) -> { ok, fingerprint, prereqs }
trust_host_key(server_id, fingerprint)

list_projects
save_project(project)
delete_project(id)

list_targets(project_id?)
save_target(target)
delete_target(id)

plan_deploy(target_id) -> { added, changed, deleted, bytes, warnings }
start_deploy(target_id, mode) -> run_id        # mode: dry | apply | verify
cancel_run(run_id)

verify_target(target_id) -> drift report
list_runs(target_id?, page) -> runs
get_run(run_id) -> run + log tail
list_revisions(target_id) -> revisions
deploy_revision(target_id, sha) -> run_id

set_watch(target_id, enabled)
get_watch_status()

get_settings, save_settings
quit_app
```

All commands are thin wrappers around the core crate. Long work spawns on the
Tauri async runtime; commands return quickly.

### Events

```
deploy:log     { run_id, stream: "stdout"|"stderr"|"info", line }
deploy:state   { run_id, status, summary }
watch:event    { target_id, paths }
hostkey:prompt { server_id, host, algorithm, fingerprint }
```

### Tray and lifecycle

- Tray menu: Show Unki Sling, Pause watching, Quit.
- Closing the window hides to tray when watching is enabled; otherwise ask to
  quit.
- Single instance: focus the existing window.
- Autostart is an opt-in setting.

## 11. UI screens

1. **First run** — add server, test, add project, add target, preview.
2. **Servers** — list with status; edit form; auth method; test connection;
   fingerprint confirmation dialog.
3. **Projects** — list; project detail; targets list.
4. **Target** — local/remote paths, source mode, ignore rules, newline policy,
   permissions profile, checks, watch, health, protected.
5. **Deploy** — plan table (added/modified/deleted), size, warnings; buttons
   Dry run, Deploy, Verify, Cancel; live log; result summary.
6. **History** — runs table; log viewer; deploy a revision.
7. **Settings** — concurrency, log retention, snapshots, autostart, updates
   (disabled), quit.

UI rules:

- Protected targets require an extra confirmation before apply.
- Show host-key changes prominently and block deploy until re-trusted.
- Long operations never freeze the window.
- Errors are actionable: host, path, command, exit status.
- No secrets in DOM, logs or error messages.

## 12. Security

- No open HTTP port; Tauri IPC only.
- CSP as above; no remote content or navigation.
- Capabilities limited to the plugins in use.
- Host-key pinning is mandatory; no "ignore host key" option.
- Passwords are never passed on a command line.
- Validate all remote paths and manifest entries before building shell commands.
- Quote every path in generated scripts; reject newlines and NULs.
- Warn when using `root`; recommend a sudo-capable user.
- No telemetry.

## 13. Build order

Follow this order; do not start the UI before the engine works.

### Phase 0 — toolchain

- Check `rustc`, `cargo`; install stable if missing.
- Install `cargo install tauri-cli` (Rust CLI, no Node).
- Windows: WebView2 present. Linux: `webkit2gtk-4.1` and
  `libayatana-appindicator3` development packages.

### Phase 1 — workspace and data

- Create the workspace and crates; `cargo check` passes.
- Implement config paths, SQLite open/migrate, CRUD for servers/projects/targets.
- Implement keyring secret set/get/delete with an age fallback stub.
- Unit tests with a temp database.

### Phase 2 — SSH proof of concept (gate)

Do this before any UI or full deploy code:

- A small example binary in `unki-sling-core/examples/ssh_poc.rs`.
- Connect to the test server with the existing key, run `hostname`, `id`.
- Run a command that exits non-zero and report the code.
- Stream a small tar.gz into a temp dir and list the result.
- Capture and print a host-key fingerprint.
- Test cancellation.

Test fixture (only for development):

- Host `198.51.100.10`, user `root`, key `~/.ssh/id_deploy`.
- AlmaLinux 8.10, Apache + PHP-FPM 8.2, `tar`/`gzip` available.
- Do not hardcode this in the app.

If the PoC fails after a reasonable effort, switch the SSH backend to `ssh2`
and record the change here.

### Phase 3 — deploy engine and CLI

- Implement source planning (git/files/auto).
- Implement staging, tar streaming, remote checks, apply script, prune, hashes,
  drift guard, cancellation.
- Implement the CLI:
  `deploy`, `verify`, `watch`, `revisions`, `deploy --ref`.
- Prove parity against the current PowerShell implementation:
  - `site` target: local `Documents/site-8`, remote `/var/www/html`,
    roots `assets styles shared shared-styles index`, modes `755/644`.
  - `example-site` target: local `Documents/example-site`, remote
    `/var/www/html/example-site`, modes `750/640`, executables `750`.
- Single-file deploy, deletion prune, dry run and lint failure must all behave.

### Phase 4 — Tauri shell and UI

- Create `src-tauri` and the static `ui/`.
- Wire commands/events to the core.
- Implement Servers, Projects, Targets, Deploy and History views.
- Implement the tray, hide-to-tray, single instance, file pickers and dialogs.
- Verify a real deploy from the UI against the test server.

### Phase 5 — watch, rollback, drift, health

- `notify` watcher, debounce, queue, status events.
- Revision listing and deploy-by-revision.
- Drift guard and forced deploys.
- Health checks and post-deploy commands.
- Optional snapshots (off by default).

### Phase 6 — packaging and docs

- `cargo tauri build` on Windows; record the exact command.
- Linux build instructions (WebKitGTK dependency).
- `docs/QUICKSTART.md`, `docs/SECURITY.md`, README, MIT license.
- `CHANGELOG.md` with `v0.1.0`.

## 14. Testing

- Unit:
  - source planning in git and files modes;
  - ignore patterns;
  - newline conversion and binary detection;
  - manifest diff/prune;
  - path validation and shell quoting;
  - permission profile formatting;
  - check command rendering.
- Integration:
  - in-process `russh` SSH server with a temp directory;
  - deploy -> verify -> modify -> deploy -> prune;
  - checks failure does not apply;
  - drift guard blocks;
  - cancellation.
- Manual:
  - the two fixture targets;
  - host-key change warning;
  - watch on save;
  - rollback by revision;
  - secrets absent from DB and logs.
- Run `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`.

## 15. Acceptance criteria for v0.1

- Add a server, project and target entirely through the UI.
- Preview correctly lists added/modified/deleted files.
- A lint failure aborts before the remote path is touched.
- A successful deploy matches the current PowerShell result byte for byte
  (excluding intentionally normalised line endings).
- Deleting a deployed file locally and deploying prunes it remotely.
- Watch mode redeploys within ~2 seconds of a save.
- `git reset --hard` in the project is picked up by watch and redeployed.
- Deploying an older revision works without modifying the working tree.
- Drift guard blocks an overwrite when the server file changed.
- No secret appears in SQLite, logs, IPC payloads or error text.
- Host-key change blocks deployment until re-trusted.
- The app runs without a browser, without Node, and without an open HTTP port.

## 16. Current environment and reference implementation

This section exists only to validate parity. None of it belongs in the product.

Server and auth:

- `root@198.51.100.10`, key `C:\Users\you\.ssh\id_deploy`.
- AlmaLinux 8.10, Apache, PHP-FPM 8.2, SELinux disabled.
- `/var/www/html` is the webroot. `example-site` is a plain directory now; its
  server-side `.git` was removed on purpose.

Fixture targets:

| Target | Local path | Remote path | Roots | Modes |
| --- | --- | --- | --- | --- |
| site | `Documents/site-8` | `/var/www/html` | `assets`, `styles`, `shared`, `shared-styles`, `index` | dirs 755, files 644 |
| example-site | `Documents/example-site` | `/var/www/html/example-site` | whole repo | dirs 750, files 640, exec 750 |

Behaviour reference (do not copy code, port the semantics):

- `C:\Users\you\deploy-site.ps1` — stage, LF conversion, remote lint,
  tar over SSH, apply, per-project permissions, manifest prune, watch.
- `C:\Users\you\verify-site.ps1` — CRLF-normalised SHA/MD5 comparison,
  ignored/runtime file classification.
- `C:\Users\you\ssh-server.ps1` — connection conventions.

Facts learned from the current setup:

- `rsync` from this Windows machine is broken with `plink`; do not rely on it.
- Tar streaming over SSH works.
- php lint is fast and catches most breakage; it must run on the staged tree.
- Some repositories store CRLF in blobs; therefore newline policy must be
  configurable, not automatic.
- The server has runtime files under ignored paths; the app must never prune
  them.
- The current manifests live in `/var/lib/site-deploy`; the app will keep its
  own manifests locally in SQLite. Those server files can be ignored.

## 17. Known risks and fallbacks

- `russh` API churn: prove it first (Phase 2). Fallback: `ssh2` (C dependency).
- Tauri on Linux: WebKitGTK 4.1 requirement; document it. Keep the frontend
  static and simple to avoid bundler issues.
- Keyring on headless Linux may be unavailable: age vault fallback must work.
- Git mode depends on the `git` CLI; files mode must work without it.
- Very large deployments: stream, do not buffer the whole tree in memory; cap
  log output in SQLite and keep full logs on disk.
- Windows path quirks: always convert remote paths to `/`, reject drive letters
  and backslashes in remote relative paths.
- Partial apply on cancellation: document that apply is per-file; cancellation
  before apply is clean, during apply may leave a partial copy. Do not attempt
  automatic rollback.

## 18. Conventions

- Rust 2021, `cargo fmt`, `clippy -D warnings`.
- Core returns typed errors (`thiserror`); CLI/app add context (`anyhow`).
- No panics in core paths; no `unwrap()` on user input or I/O.
- All user-facing strings in English.
- Log at `info` for run milestones, `debug` for file lists, `warn` for drift and
  skipped ownership, `error` for failures.
- Never log secrets or full command lines containing secrets.
- New code goes in `unki-sling-core` unless it is Tauri-specific.
- Keep the app generic: no hardcoded hosts, paths, usernames or project names.

---

Start with Phase 0 and Phase 1. Do not begin the UI until the SSH proof of
concept in Phase 2 passes against the fixture server.
