# Unki Sling — UX Refactor Plan

> This document supersedes the previous `PLAN.md`. The deploy engine, SSH
> transport, SQLite layer, CLI and Tauri shell already exist and pass their
> tests. This plan is about making the product understandable and pleasant for
> a regular user, not rebuilding the engine. Keep the existing security and
> deploy semantics intact.

## 1. The problem

The current UI exposes the implementation model:

- Servers, Projects and Targets are three separate things.
- Users must choose a source mode (`auto` / `git` / `files`).
- Users see raw include/exclude globs and a newline policy.
- Watch is a checkbox buried inside a long target form.
- Advanced settings (permissions, checks, health, post commands) are mixed in
  with the basic path fields.
- The visual design is a dense dashboard of forms and tables.

A regular user thinks: **“I want to put this folder on that server.”**
The app should ask for exactly that and infer the rest.

## 2. Product goal

A new user can go from zero to a working deployment in under two minutes
without seeing the words *target*, *project*, *glob*, *source mode*, *newline
policy*, *manifest*, *SHA* or *drift*.

The daily workflow is:

1. Open the app.
2. Pick a deployment.
3. Press **Deploy**, or leave **Auto-deploy on save** running.
4. See a clear result.

Advanced users can still reach every existing control, but behind an explicit
**Advanced** section.

## 3. UX principles

1. **One object: Deployment.** A deployment is a folder, a server and a remote
   path. Projects and targets become implementation details.
2. **Zero-config defaults.** Detect git, respect `.gitignore`, choose sane
   permissions and lint checks automatically.
3. **Progressive disclosure.** The wizard asks four simple questions. Everything
   else lives under Advanced.
4. **One primary action per screen.** Deploy is always the most prominent
   button. Watch is a visible toggle, not a hidden field.
5. **Show state, not jargon.** “3 files will change · 12.4 KB”, “Watching since
   14:02”, “Server file changed — review before overwriting”.
6. **Safety without noise.** Host-key trust and protected targets remain, but
   explained in plain language at the moment they matter.

## 4. Vocabulary changes

| Internal concept | UI label |
| --- | --- |
| Server | **Server** |
| Project | *hidden* — shown as “Folder” inside a deployment |
| Target | **Deployment** |
| Source mode | *hidden* — “Detected automatically” |
| Include / exclude globs | **Files to deploy** (advanced) |
| Newline policy | **Line endings** (advanced) |
| Checks | **Lint before deploy** |
| Watch | **Auto-deploy on save** |
| Protected target | **Ask before deploying** |
| Dry run | **Preview only** |
| Verify | **Check server** |
| Manifest / drift | “Server changes” / “Changed on the server” |

## 5. Information architecture

Sidebar:

1. **Deployments** (home)
2. **Servers**
3. **Activity**
4. **Settings**

Remove the separate Projects and Targets views. Existing data remains valid;
each target renders as a deployment.

### 5.1 Deployments (home)

```
┌ Deployments                              [+ New deployment] ┐
│                                                              │
│  ┌────────────────────────────────────────────────────────┐  │
│  │  Website                         ● Watching            │  │
│  │  ~/code/site  →  prod:/var/www/site                    │  │
│  │  Last deploy: 2 minutes ago · 4 files · 18 KB          │  │
│  │  [ Deploy ]   [ History ]   [ Edit ]        [Pause]    │  │
│  └────────────────────────────────────────────────────────┘  │
│                                                              │
│  ┌────────────────────────────────────────────────────────┐  │
│  │  API                             Idle                  │  │
│  │  ~/code/api   →  prod:/srv/api                         │  │
│  │  Never deployed                                        │  │
│  │  [ Deploy ]   [ History ]   [ Edit ]        [Watch]    │  │
│  └────────────────────────────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────┘
```

- Each card shows name, folder → server:path, watch state, last deploy.
- **Deploy** is the primary button.
- Watch toggle is directly on the card.
- Empty state: a single large “Deploy your first folder” CTA with three bullets
  explaining what will happen.
- No tables on the home screen.

### 5.2 New deployment wizard

A centred four-step wizard (max 880 px) with a sticky summary panel on the
right at desktop width.

**Step 1 — Server**

- Choose an existing server or “Add a server”.
- Fields: host, port (default 22), username, authentication.
- Authentication options: key file, password, pasted key. (Agent remains
  deferred and hidden.)
- “Test connection” shows:
  - success or a plain-language failure
  - the host-key fingerprint
  - “Trust this server” button
- The server is only saved when the wizard finishes, so cancelling leaves no
  orphan rows. The secret is held in memory until save.
- If the server is already trusted, this step is one click.

**Step 2 — Folder**

- Native folder picker.
- Automatic detection card:
  - “Git repository · `.gitignore` respected”
  - “143 files · 2.1 MB”
  - “First deploy will upload everything”
- Link: “See files” opens a scrollable sample list (first 200 paths).
- Optional: “Only deploy these folders” (multi-select of top-level folders,
  advanced).
- If not a git repository: “Not a git repository. Common junk like
  `node_modules`, `.venv` and `.DS_Store` will be skipped.” This uses sensible
  default excludes, editable under Advanced.

**Step 3 — Destination**

- Remote path, with a clear placeholder such as `/var/www/my-site`.
- Permission preset:
  - **Keep server permissions** (default)
  - **Web server** — directories 755, files 644, executables 755
  - **Custom** — owner, group and modes
- “Lint before deploy” toggle, on by default when a language is detected:
  - PHP if `*.php` / `composer.json`
  - Node if `package.json`
  - Python if `*.py`
  - Shell if `*.sh`
- Advanced disclosure:
  - line endings (default **Unix**, option **Keep exactly as-is**)
  - extra ignore chips
  - post-deploy commands
  - health check URL
  - ask-before-deploy
- No raw glob textarea in the main flow.

**Step 4 — Review**

- Summary: folder, server, remote path, file count, size, detected checks,
  permission preset.
- Two actions:
  - **Deploy now**
  - **Start watching after deploy** (checkbox, default on for first setup)
- “Finish” creates the deployment atomically and runs the selected actions.
- If the target is protected, ask once, clearly.

### 5.3 Deployment detail

Header:

```
Website
~/code/site → prod:/var/www/site
[ Deploy ]  [ ● Watching ]  [ Check server ]  [⋯]
```

Tabs:

1. **Changes** — plan table, warnings, live log. Preview runs automatically on
   open; the Deploy button is disabled while a run is active.
2. **History** — runs, log viewer, deploy an older revision.
3. **Settings** — the same form as the wizard’s advanced section, plus rename,
   delete, protected, watch defaults.

The watch toggle is always visible in the header. States:
`Off`, `Watching`, `Paused`, `Deploying`, `Error`.

### 5.4 Servers

A secondary library:

- Cards: name, user@host, trusted/untrusted, last test result.
- Actions: Test, Trust, Edit, Delete.
- “Add server” uses the same Step 1 form as the wizard.
- Deployments can share servers; deleting a server with deployments is blocked
  with a clear message.

### 5.5 Activity

- All runs across deployments, newest first.
- Filters: deployment, status, kind.
- Row expands into the log tail.
- Global “Check all” is out of scope.

### 5.6 Settings

Simple sections:

- Deployments: concurrency, log retention.
- Watching: pause all, startup behaviour.
- Advanced: remote staging base, snapshots, autostart.
- Data: open logs, database path, quit.

## 6. Watch controls

Watch must be a first-class action.

- Toggle on every deployment card and in the detail header.
- Label: **Auto-deploy on save**, with a live dot.
- Enabling watch:
  1. Shows the current plan inline (“4 files will change”).
  2. Offers “Deploy pending changes now” (default on).
  3. Starts the watcher and shows `Watching`.
- Disabling watch stops the watcher immediately.
- Pause/resume all is available in the sidebar footer and the tray.
- Status is persisted per deployment and resumed on app start.
- The tray menu shows the same state: Show, Pause/Resume watching, Quit.
- A watched deploy shows a notification and updates the card without leaving the
  current screen.
- If a watched deploy fails, the card shows an error badge and the last log link;
  it does not retry indefinitely.

## 7. Visual design

Full tokens, component specs and do/don’t rules: **[DESIGN.md](DESIGN.md)**.

The interface borrows the clarity of the Supabase design language — white
canvas, a calibrated grey ladder, a single chromatic primary, thin hairlines and
product UI as the only decoration — but uses **cobalt `#2b4bff`** instead of
emerald, and a desktop-product layout instead of a marketing page.

- **Light-only for v0.1.** White canvas, no gradients, photography or
  illustrations. Code and log panes are the only dark surfaces.
- **One chromatic event:** cobalt for the filled primary action, active wizard
  step, watch dot and focus ring. Success, warning and danger are the only other
  hues and appear as dots, icons or text.
- **Type:** Inter vendored locally; display at weight 500 with negative
  tracking (−1.92 px at 64 px); body at 400; system mono for logs.
- **Shape:** 6 px buttons (square-ish, never pills), 12 px cards, 16 px dialogs,
  1 px hairlines, almost no shadow.
- **Layout:** 240 px sidebar, 1120 px content, 880 px wizard, 320 px sticky
  summary rail on detail pages.
- **Product UI is the visual:** live deployment cards, plan tables and log panes.
  The first-run screen uses a composited pair of real panes, not artwork.
- **No Pico.css.** A purpose-built local stylesheet and a small set of inline SVG
  icons. No remote fonts or assets.

Components: primary/secondary/ghost/danger buttons, inputs with hints and inline
errors, switches, chips, status badges and live dots, cards, stepper, plan table,
dark log console, empty states, native dialogs, toasts and skeleton rows.

## 8. Data and API changes

The database schema can stay as-is. Add a compatibility layer, not a rewrite.

### 8.1 Core types

```rust
struct DeploymentDraft {
    id: Option<String>,          // existing target id for edits
    name: String,
    server: ServerChoice,        // Existing(id) | New(ServerDraft)
    local_path: String,
    remote_path: String,
    newline: NewlinePolicy,      // UI default: Lf
    include: Vec<String>,        // advanced
    exclude: Vec<String>,        // advanced
    checks: Vec<CheckSpec>,
    permissions: PermissionPreset,
    post_commands: Vec<String>,
    health: Option<HealthSpec>,
    protected: bool,
    start_watching: bool,
    deploy_now: bool,
}
```

```rust
struct DeploymentSummary {
    id: String,
    name: String,
    local_path: String,
    remote_path: String,
    server_name: String,
    server_host: String,
    watching: bool,
    last_run: Option<RunLite>,
    status: DeploymentStatus,    // ok | failed | never | running | drifted
}
```

```rust
struct SourcePreview {
    mode: String,                // "git" | "files"
    file_count: usize,
    total_bytes: u64,
    sample: Vec<String>,
    uses_gitignore: bool,
    detected_checks: Vec<String>,
    warnings: Vec<String>,
}
```

### 8.2 Store additions

- `Store::create_deployment(draft, secret) -> DeploymentSummary`
  - validates the folder and remote path
  - creates or reuses the server
  - creates the hidden project row (`name = folder basename`)
  - creates the target row
  - one SQLite transaction for rows
  - if the keychain write succeeds but the transaction fails, delete the secret
- `Store::update_deployment(id, draft) -> DeploymentSummary`
- `Store::list_deployments() -> Vec<DeploymentSummary>`
  - joins targets, projects and servers
  - subquery for the latest run
  - watch state from the service
- `Store::delete_deployment(id)`
- `Store::detect_project(path) -> SourcePreview`
- `Store::detect_checks(path, sample) -> Vec<CheckPreset>`

Do not rename the existing tables or columns. A target is a deployment.

### 8.3 Tauri commands

Keep the existing commands for the CLI and compatibility. Add:

```
list_deployments() -> DeploymentSummary[]
get_deployment(id) -> { summary, target, project, server }
save_deployment(draft) -> DeploymentSummary
delete_deployment(id)
preview_sources(draft) -> SourcePreview
test_server_draft(draft, secret) -> { ok, fingerprint, algorithm, prereqs }
preview_deployment(id) -> DeployPlan
watch_status() -> { items, paused }
set_watching_paused(paused)
```

`start_deploy`, `cancel_run`, `set_watch`, `verify_target`, `list_runs`,
`get_run`, `list_revisions`, `deploy_revision`, settings commands stay.

`save_deployment` must be used by the new UI instead of calling save_server,
save_project and save_target separately.

### 8.4 Detection rules

- Git: `<path>/.git` exists → git mode, `.gitignore` respected.
- Files: otherwise.
- Default excludes for files mode (UI preset, not hardcoded engine policy):
  `node_modules`, `.venv`, `__pycache__`, `.DS_Store`, `Thumbs.db`, `dist`,
  `build`.
- Checks:
  - `composer.json` or any `*.php` → PHP
  - `package.json` or any `*.js` → Node
  - any `*.py` → Python
  - any `*.sh` → Shell
- Permissions: default Keep; “Web server” sets 755/644/755.
- Line endings: default Unix (LF) for new deployments; “Keep exactly as-is”
  remains available. Binaries are never converted.

## 9. Source and ignore simplification

This directly answers the most confusing part of the current UI.

- Normal users never choose a source mode.
- In a git repository:
  - tracked files and untracked, non-ignored files are deployed
  - `.gitignore` is respected automatically
  - UI says “Git repository · `.gitignore` respected”
  - no include/exclude fields are shown unless the user opens Advanced
- Outside git:
  - the folder is walked
  - common junk presets are skipped by default
  - UI says “Folder · common junk skipped”
- Advanced “Files to deploy”:
  - “Only deploy these folders” — chips selected from top-level folders
  - “Never deploy” — chips with common presets, plus “Add pattern”
  - raw globs are a last-resort input, not the default
- Tracked files that are also in `.gitignore` are still deployed; the UI must
  not hide this. Advanced help states it and offers a “Stop deploying this file”
  action that adds an exclude rule.
- A sample file list makes the behaviour visible before the first deploy.

## 10. Migration and compatibility

- Existing targets become deployments; no destructive migration.
- Existing projects stay hidden and are reused.
- Existing servers stay in the library.
- If a project has custom include/exclude rules, preserve them and show them in
  Advanced, not in the main flow.
- Existing watch flags resume on start.
- The CLI keeps its current commands; it does not need the wizard.
- The old Projects/Targets views are removed from the UI, not the database.
- New columns are avoided unless necessary; derive summaries with joins.
- A database with no rows shows the first-run state, not an empty table.

## 11. Implementation order

### Phase A — design foundation

- Replace `ui/pico.min.css` usage with the local design system.
- Vendor Inter locally with its OFL licence; no remote font request.
- Build the app shell, sidebar, type scale, tokens, buttons, inputs, cards,
  badges, toggles, chips, stepper, log console, empty states.
- Add a static mock of the home and wizard using fixture data in JS.
- Capture light-canvas screenshots at 1280×840 and 960×640 for review.
- Do not wire backend behaviour yet.

### Phase B — deployment core and API

- Add `DeploymentDraft`, `DeploymentSummary`, `SourcePreview`.
- Add atomic create/update/list/delete and detection in core.
- Add Tauri commands and tests.
- Keep all existing commands working.
- Implement watch status aggregation and pause-all.

### Phase C — first-run and wizard

- Replace the empty Deploy view with the first-run CTA.
- Build the four-step wizard.
- Inline server test/trust.
- Folder picker and source preview.
- Permission presets and auto-detected checks.
- Review step and finish actions.
- Remove Projects and Targets from navigation.

### Phase D — home, detail and watch

- Deployment cards with Deploy and Watch toggles.
- Deployment detail with Changes / History / Settings.
- Watch start/stop/pause, live status and notifications.
- Activity view.
- Server library using the same server form.

### Phase E — advanced and polish

- Advanced editors for files, line endings, checks, permissions, health,
  post commands, snapshots.
- Editable deployment settings.
- Error, empty, loading and offline states.
- Keyboard navigation, focus rings, ARIA for logs and wizard steps.
- Update `docs/QUICKSTART.md` with screenshots/flow.
- Migration check with pre-existing targets.
- Full e2e and visual pass.

## 12. Testing and acceptance

### Automated

- Existing engine tests stay green (`cargo test`, clippy, fmt).
- New core tests:
  - atomic deployment create returns ids and does not duplicate
  - rollback removes a secret when the DB transaction fails
  - detection of git vs files and check presets
  - deployment summaries include the latest run and watch state
  - pause-all affects the watcher state
- Tauri/CDP e2e:
  - first-run wizard creates server + deployment
  - preview shows counts and sample files
  - deploy completes and the card updates
  - watch starts, a save redeploys within ~2 s, pause stops it
  - restart resumes watching
  - host-key trust and a changed fingerprint behave as before

### Visual

- Screenshots of home, wizard, detail, servers and activity on the white canvas.
- Review at 1280×840 and 960×640.
- No raw JSON, no raw glob textarea in the default flow.
- One obvious primary action per screen.

### Acceptance

- A new user can deploy a folder without explaining source modes, projects,
  targets or globs.
- The white canvas, grey ladder, single cobalt accent and 6 px button geometry
  are consistent across every screen; no gradients or extra accent colours.
- Adding a server happens inside the deployment flow.
- Watch can be started and stopped from the home card, detail header and tray.
- Watch state is always visible and survives restart.
- Advanced users can still reach every previous control.
- No regression in host-key pinning, secret handling, path validation, drift
  guard, checks, prune or revision deploys.
- The app still runs without Node, a browser or an open HTTP port.

## 13. Security invariants (unchanged)

- Host keys pinned; no ignore option.
- Secrets only in the OS keychain or age vault; never in SQLite, logs, DOM or
  IPC responses.
- Passwords never on a command line.
- Validate and quote every remote path.
- Prune only manifest-tracked files.
- CSP and Tauri capabilities unchanged.
- Protected deployments still require explicit confirmation.
- No telemetry.

## 14. Non-goals

- Multi-user or hosted mode.
- macOS packaging.
- Auto-update.
- A built-in editor, terminal or file browser.
- Rebuilding the deploy engine or CLI.
- New SSH features beyond what exists.

## 15. Current baseline

- Rust 1.100.1, edition 2024, Tauri 2.13.
- Core engine, CLI, watcher, drift guard, revisions, health checks, snapshots.
- 75 core tests passing; clippy and fmt clean.
- SQLite schema: servers, projects, targets, manifests, runs, settings.
- Real OS keyring enabled per platform; in-memory mock removed.
- Creation commands return saved ids; no duplicate rows on retry.

## 16. Development fixture (reference only)

Never hardcode this in the product.

- Development host `198.51.100.10`, user `root`, key `~/.ssh/id_deploy`.
- Two validation targets: a webroot tree with 755/644 permissions and a
  directory tree with 750/640/750 permissions.
- The fixture is only used to prove deploys, pruning, drift, revisions and watch
  behaviour after the UX refactor.
