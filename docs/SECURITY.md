# Security

Unki Sling deploys code, so it is treated as a privileged local tool.

## Scope and trust model

- Single-user desktop application. There is no server mode, multi-user login or
  network listener.
- The local account and its OS keychain are trusted.
- The remote host is trusted only after its SSH host key has been pinned in the
  local database.
- The local project tree is trusted input. Paths are still validated because a
  repository can contain hostile file names.

## Process and network surface

- The desktop app communicates with the frontend over Tauri IPC only. It opens
  no HTTP port.
- The window loads a static local bundle. The CSP is
  `default-src 'self'; img-src 'self' asset: data:; style-src 'self' 'unsafe-inline'; script-src 'self'`.
- No remote content or navigation is allowed.
- Tauri capabilities are limited to the plugins the app uses: dialog,
  notification, autostart and core. The opener plugin is only invoked from Rust
  to reveal the app's own logs directory.
- No telemetry, crash reporting or update checks.

## Host keys

- Every deploy, verify and revision deploy requires a pinned SHA-256 fingerprint.
  There is no "ignore host key" option.
- "Test connection" may connect without a pinned key only to display the
  fingerprint for explicit trust.
- `server trust` reconnects with the supplied fingerprint and saves it only if
  the connection succeeds.
- If the fingerprint differs from the stored value, the SSH client refuses the
  connection and the run fails before authentication or file transfer.

## Secrets

- Passwords, pasted private keys and key passphrases are stored in the OS
  keychain under service `unki-sling`, account = a generated UUID.
- SQLite stores only the UUID in `servers.secret_ref`.
- On systems without a usable keychain, values go to an age-encrypted vault at
  `<config>/secrets.age`. The passphrase is held in memory only; it is supplied
  through `UNKI_SLING_VAULT_PASSPHRASE` or a future unlock prompt and is never
  written to disk.
- Tauri commands return only whether a secret exists. Secret values are never
  returned over IPC.
- Logs pass through exact-secret replacement and `key=value` masking before they
  reach the UI, disk or an error message.
- Secrets are never passed on a command line. The CLI reads them from stdin.
- Configuration export, when added, must exclude `secret_ref` and all secrets.

## Remote path and command safety

- Local relative paths are normalised to `/` separators and validated:
  no NUL, newline, backslash, absolute paths, empty components, `.` or `..`.
- Remote roots must be absolute POSIX paths and cannot be `/`.
- A file's remote destination is always the joined root plus a validated
  relative path.
- Every path inserted into a generated shell script is single-quoted; embedded
  single quotes are escaped.
- Ownership names and sudo prefixes are restricted to safe characters.
- Checks and post-deploy commands are placed in quoted `sh -lc` invocations.
- Pruning only removes paths recorded in the manifest for that target, and only
  after re-validating them.
- No local `ssh`, `scp`, `sshpass`, `rsync` or `tar` process is invoked; transport
  is `russh` and archives are built in-process.

## Privileges

- Deploys run as the SSH user. Using `root` is allowed but the UI marks it.
- Ownership changes require root or a configured sudo prefix. Otherwise the run
  warns and skips ownership.
- Applying to a "protected" target requires an explicit confirmation in the UI
  (or `--yes-protected` on the CLI) and is refused in watch mode.

## Logs and data

- Per-run logs are capped at 2 MiB; the UI reads only a tail.
- Run logs live in the platform data directory (`%LOCALAPPDATA%\UnkiSling\logs`
  on Windows, `~/.local/share/unki-sling/logs` on Linux).
- The database contains no secret values.
- There are no backups. Snapshots are opt-in and stored on the remote host under
  a configured path with a retention count.

## Failure behaviour

- A failed lint check aborts before the apply script runs.
- A drift guard failure aborts before any file is copied.
- Cancellation before apply leaves the remote staging directory cleaned up on a
  best-effort basis.
- Cancellation during apply may leave a partial copy. This is documented and
  never rolled back automatically.
- Health-check failures mark the run failed after apply; they do not roll back.
