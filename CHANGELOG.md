# Changelog

All notable changes to Unki Sling are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
semantic versioning.

## [0.3.2] - 2026-12-08

### Changed

- The interface is now dark by default, with a light theme available in
  Settings.
- README screenshots use the dark theme and demo data.

## [0.3.1] - 2026-12-05

### Fixed

- The app, installer and tray icons now use the final Unki Sling mark.
- Linux (KDE Wayland) shows the correct titlebar and taskbar icon by matching
  the desktop entry to the application id.
- The tray icon no longer crashes startup when AppIndicator is missing;
  close-to-tray is skipped when no tray is available.
- AppImage builds again with the Linux desktop entry in place.

## [0.3.0] - 2026-12-04

### Added

- **Reset & repush** in deployment settings. Deletes only the files this
  deployment tracks on the server, clears the manifest and uploads the whole
  folder again, so a fresh start no longer means deleting and rebuilding the
  deployment. A snapshot is taken first when snapshots are enabled.
- Deployment history shows the latest ten runs with a "Show all" button, and
  uses the same single Changes column as Activity.

### Fixed

- Large deploys could hang indefinitely with no log output, and Cancel did
  nothing. Uploads now log progress every 5 MiB, abort with a clear "upload
  stalled" error after 60 seconds without progress, and stop immediately when
  cancelled. The underlying SSH deadlock is gone.
- "Check server" now runs like a normal deploy: live log, real status, a run id
  and a working Cancel button.
- Runs interrupted by a crash or forced quit no longer sit at "Running" forever;
  they are marked cancelled the next time the app starts.
- Reset & repush no longer fails when leftover empty folders cannot be pruned;
  that cleanup is cosmetic and no longer aborts the reset.

## [0.2.0] - 2026-12-03

### Added

- macOS builds: a universal `.dmg` for Apple Silicon and Intel Macs, with
  native window, menu bar and Dock behaviour.

## [0.1.1] - 2026-12-03

### Fixed

- Deployment cards now refresh when a watch or background run finishes, so the
  last deploy counts, bytes and status are current and "Deploying" no longer
  sticks.
- Local git commands no longer flash a console window in release builds.
- The Windows installer publisher is "Unki Studio" instead of "unkisling".

## [0.1.0] - 2026-12-02

### Added

- Edition-2024 Rust workspace with a core library and Tauri desktop app.
- SQLite storage with `user_version` migrations for servers, projects, targets,
  manifests, runs and settings.
- OS keychain secret storage with an age-encrypted vault fallback and log
  redaction.
- SSH transport on `russh` with key-file, pasted-key and password auth,
  SHA-256 host-key pinning, command execution, tar.gz streaming, cancellation
  and prerequisite checks.
- Source planning for git, filesystem and auto modes, with include/exclude
  globs, symlink escape rejection and executable detection.
- Newline-aware staging that hashes the exact bytes uploaded.
- Deploy pipeline: plan, stage, upload, drift guard, lint checks, generated apply
  and prune script, permission profiles, snapshots, health checks and manifest
  tracking.
- Git revision listing and deploy-by-revision without touching the working tree.
- Tauri v2 desktop shell with servers, projects, targets, deploy, history and
  settings views, tray icon, single instance and autostart.
- Filesystem watcher with 500 ms debounce, per-target queueing and watch events.
- Unit tests across planning, staging, manifest diffing, path validation, shell
  quoting, redaction, revisions and job bookkeeping.
- Quickstart and security documentation, MIT licence.
- Deployment-first desktop UI: one card per folder/server/remote path, a
  four-step wizard, inline server testing and trust, and no source-mode or glob
  fields in the main flow.
- Auto-deploy is a first-class toggle on every deployment card and detail
  header, with pause/resume from the sidebar and tray.
- Source preview and automatic check detection before creating a deployment.
- White-canvas cobalt design system with locally vendored Inter, replacing
  Pico.css.

### Fixed

- Password inputs keep their value while testing or trusting a server instead
  of being cleared by a re-render.
- Password and pasted-key servers hide the key-file path field, and key-file
  fields have a native file picker in both the wizard and the server form.
- A host key can be pinned after a successful key exchange even when the
  supplied credentials fail, so the server can be trusted before the password is
  corrected.
- Test connection now probes the live host key and reports when it differs from
  the pinned value, so a changed key can be reviewed and re-trusted. Editing a
  server's host or port clears the old pinned key automatically.
- Creating a server, project or target through the desktop UI now returns the
  generated id instead of failing with `not found` after the row was inserted.
- Password and pasted-key secrets now use the real OS keychain. `keyring` 3.x
  has no default store, so the earlier build silently used its in-memory mock
  store and lost secrets on restart.
- The server form updates its secret label, placeholder and key-path visibility
  when password or pasted-key authentication is selected.
- History and Edit open immediately with a loading state; the expensive file
  preview now runs only for the Changes tab and is cached until refreshed.
- Confirmation prompts use the app's own dialog, and toasts are centred at the
  bottom in a dark surface.
- The permissions warning links directly to the owner/group fields.
- Large change lists collapse to twelve rows with a show-all control.
- Wizard chips keep the Advanced section open, and completed steps can be
  clicked to go back.

[0.3.0]: https://github.com/unkistudio/unki-sling/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/unkistudio/unki-sling/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/unkistudio/unki-sling/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/unkistudio/unki-sling/releases/tag/v0.1.0
