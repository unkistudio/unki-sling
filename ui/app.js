/* global window, document, confirm, setTimeout, clearTimeout */

const tauri = window.__TAURI__ || {};
const invoke = tauri.core?.invoke || tauri.invoke;
const listen = tauri.event?.listen;
const openDialog = tauri.dialog?.open;
const openExternal = tauri.opener?.openPath;

const CHECK_PRESETS = [
  {
    id: "php",
    label: "PHP syntax",
    command: "find . -type f -name '*.php' -print0 | xargs -0 -n1 php -l",
  },
  {
    id: "node",
    label: "Node syntax",
    command: "find . -type f -name '*.js' -print0 | xargs -0 -n1 node --check",
  },
  {
    id: "python",
    label: "Python compile",
    command: "python3 -m compileall -q .",
  },
  {
    id: "shell",
    label: "Shell syntax",
    command: "find . -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n",
  },
];

const AUTH_LABELS = {
  key_file: "Key file",
  key_text: "Pasted key",
  password: "Password",
  agent: "SSH agent",
};

const state = {
  view: "deploy",
  servers: [],
  projects: [],
  targets: [],
  settings: null,
  paths: null,
  vault: null,
  forms: { server: null, project: null, target: null },
  serverTest: null,
  selectedTargetId: null,
  plan: null,
  force: false,
  logs: [],
  running: false,
  runId: null,
  runStatus: null,
  history: { targetId: "", runs: [], revisions: [], runDetail: null },
};

const $ = (selector) => document.querySelector(selector);

function esc(value) {
  return String(value ?? "").replace(/[&<>"']/g, (character) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    '"': "&quot;",
    "'": "&#39;",
  })[character]);
}

let toastTimer = null;
function toast(message, kind = "") {
  const element = $("#toast");
  if (!element) return;
  element.textContent = String(message);
  element.className = `toast show ${kind}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => element.classList.remove("show"), 4600);
}

function toastError(error) {
  const message = typeof error === "string" ? error : error?.message || String(error);
  toast(message.replace(/^Error:\s*/, ""), "error");
}

function fmtDate(value) {
  if (!value) return "-";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

function fmtBytes(bytes) {
  const value = Number(bytes || 0);
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${(value / (1024 * 1024)).toFixed(2)} MiB`;
}

function statusBadge(status) {
  const kind = status === "ok" ? "ok" : status === "failed" ? "bad" : status === "running" ? "info" : "warn";
  return `<span class="badge ${kind}">${esc(status)}</span>`;
}

function selectedTarget() {
  return state.targets.find((target) => target.id === state.selectedTargetId) || null;
}

async function reloadAll() {
  const [servers, projects, targets, settings, paths, vault] = await Promise.all([
    invoke("list_servers"),
    invoke("list_projects"),
    invoke("list_targets", { projectId: null }),
    invoke("get_settings"),
    invoke("get_paths"),
    invoke("vault_status"),
  ]);
  state.servers = servers;
  state.projects = projects;
  state.targets = targets;
  state.settings = settings;
  state.paths = paths;
  state.vault = vault;
  if (!state.selectedTargetId || !targets.some((target) => target.id === state.selectedTargetId)) {
    state.selectedTargetId = targets[0]?.id || null;
  }
  if (!state.history.targetId || !targets.some((target) => target.id === state.history.targetId)) {
    state.history.targetId = targets[0]?.id || "";
  }
  updateWatchIndicator();
}

function updateWatchIndicator() {
  const watching = state.targets.filter((target) => target.watch).length;
  const dot = $("#watch-indicator");
  const label = $("#watch-label");
  if (dot) dot.classList.toggle("live", watching > 0);
  if (label) label.textContent = watching > 0 ? `Watching ${watching} target${watching === 1 ? "" : "s"}` : "Watch idle";
}

/* ------------------------------------------------------------------ render */

const TITLES = {
  deploy: ["Deploy", "Plan, apply and verify a target."],
  servers: ["Servers", "SSH endpoints and host-key trust."],
  projects: ["Projects", "Local trees, source mode and ignore rules."],
  targets: ["Targets", "Remote paths, checks and permissions."],
  history: ["History", "Past runs, logs and revisions."],
  settings: ["Settings", "Concurrency, retention and startup."],
};

function render() {
  const [title, subtitle] = TITLES[state.view] || TITLES.deploy;
  $("#view-title").textContent = title;
  $("#view-subtitle").textContent = subtitle;
  document.querySelectorAll(".nav-item").forEach((item) => {
    item.classList.toggle("active", item.dataset.view === state.view);
  });

  const view = $("#view");
  const renderers = {
    deploy: renderDeploy,
    servers: renderServers,
    projects: renderProjects,
    targets: renderTargets,
    history: renderHistory,
    settings: renderSettings,
  };
  view.innerHTML = renderers[state.view]();
  view.classList.toggle("deploy-view", state.view === "deploy");
  if (state.view === "deploy") {
    const log = $("#deploy-log");
    if (log) log.scrollTop = log.scrollHeight;
  }
}

function setupHint() {
  const missing = [];
  if (!state.servers.length) missing.push("Add a server");
  if (!state.projects.length) missing.push("Add a project");
  if (!state.targets.length) missing.push("Add a target");
  if (!missing.length) return "";
  return `
    <div class="setup">
      <h3>First run</h3>
      <ol>
        ${missing.map((item) => `<li>${esc(item)}</li>`).join("")}
      </ol>
      <p class="muted" style="margin:8px 0 0">Deploy will unlock once a target exists.</p>
    </div>`;
}

/* ------------------------------------------------------------------- deploy */

function renderDeploy() {
  if (!state.targets.length) {
    return `${setupHint()}
      <div class="empty">
        No target configured yet.
        <div class="form-actions" style="justify-content:center">
          <button data-action="server-new">Add server</button>
          <button data-action="project-new" class="ghost">Add project</button>
        </div>
      </div>`;
  }

  const target = selectedTarget();
  const server = state.servers.find((item) => item.id === target?.server_id);
  const running = state.running;
  const plan = state.plan;

  const options = state.targets
    .map((item) => `<option value="${esc(item.id)}" ${item.id === target?.id ? "selected" : ""}>${esc(item.name)}</option>`)
    .join("");

  return `
    ${setupHint()}
    <div class="toolbar">
      <label class="field" style="min-width:260px;margin:0">
        <span>Target</span>
        <select id="deploy-target">${options}</select>
      </label>
      <label class="checkline" style="margin-top:18px">
        <input type="checkbox" id="force-deploy" ${state.force ? "checked" : ""} />
        Force overwrite drifted files
      </label>
      <span class="spacer"></span>
      <button data-action="plan" class="ghost" ${running ? "disabled" : ""}>Preview changes</button>
      <button data-action="run-dry" class="ghost" ${running ? "disabled" : ""}>Dry run</button>
      <button data-action="verify" class="ghost" ${running ? "disabled" : ""}>Verify</button>
      <button data-action="run-apply" class="primary" ${running ? "disabled" : ""}>Deploy</button>
      ${running ? `<button data-action="cancel" class="danger">Cancel</button>` : ""}
    </div>

    <div class="split">
      <div>
        <div class="panel" style="margin-top:0">
          <div class="section-head">
            <h2>${esc(target?.name || "Target")}</h2>
            <div>
              ${target?.protected ? '<span class="badge warn">protected</span>' : ""}
              ${target?.watch ? '<span class="badge info">watching</span>' : ""}
              <span class="badge">${esc(server ? `${server.username}@${server.host}` : "no server")}</span>
            </div>
          </div>
          <p class="mono muted" style="margin:0">${esc(target?.remote_path || "")}</p>
          <div class="stat-row">
            <div class="stat"><b>${plan ? plan.added.length : "-"}</b><span>Added</span></div>
            <div class="stat"><b>${plan ? plan.changed.length : "-"}</b><span>Changed</span></div>
            <div class="stat"><b>${plan ? plan.deleted.length : "-"}</b><span>Deleted</span></div>
            <div class="stat"><b>${plan ? fmtBytes(plan.total_bytes) : "-"}</b><span>Upload</span></div>
            <div class="stat"><b>${state.runStatus ? esc(state.runStatus) : "idle"}</b><span>Run</span></div>
          </div>
          ${planTable(plan)}
          ${plan && plan.warnings.length ? `<h4 style="margin-top:16px">Warnings</h4><ul class="muted">${plan.warnings.map((warning) => `<li>${esc(warning)}</li>`).join("")}</ul>` : ""}
        </div>
      </div>
      <div>
        <div class="panel" style="margin-top:0">
          <div class="section-head">
            <h2>Run log</h2>
            <span class="mono muted">${state.runId ? esc(state.runId.slice(0, 8)) : "no run"}</span>
          </div>
          <div id="deploy-log" class="log">${state.logs.map(logLine).join("")}</div>
        </div>
      </div>
    </div>`;
}

function logLine(entry) {
  let kind = entry.stream === "stderr" ? "err" : entry.stream === "stdout" ? "out" : "info";
  if (kind === "info" && /^warning:/i.test(entry.line)) kind = "warn";
  return `<span class="line ${kind}">${esc(entry.line)}</span>`;
}

function planTable(plan) {
  if (!plan) {
    return '<p class="muted" style="margin-top:14px">Preview the target to see what will change.</p>';
  }
  const rows = [
    ...plan.added.map((file) => ["+", "added", file.rel_path, file.size]),
    ...plan.changed.map((file) => ["~", "changed", file.rel_path, file.size]),
    ...plan.deleted.map((path) => ["-", "deleted", path, 0]),
  ];
  if (!rows.length) {
    return '<div class="empty" style="margin-top:14px">No changes. The server matches the local tree.</div>';
  }
  return `
    <div class="table-wrap" style="margin-top:14px">
      <table>
        <thead><tr><th></th><th>Change</th><th>Path</th><th>Size</th></tr></thead>
        <tbody>
          ${rows
            .map(
              ([sign, kind, path, size]) => `
              <tr>
                <td class="mono" style="color:${kind === "added" ? "var(--ok)" : kind === "changed" ? "var(--warn)" : "var(--bad)"}">${sign}</td>
                <td><span class="badge ${kind === "added" ? "ok" : kind === "changed" ? "warn" : "bad"}">${kind}</span></td>
                <td class="mono">${esc(path)}</td>
                <td class="mono muted">${size ? fmtBytes(size) : ""}</td>
              </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>`;
}

/* ------------------------------------------------------------------ servers */

function renderServers() {
  const cards = state.servers.length
    ? `<div class="grid">${state.servers.map(serverCard).join("")}</div>`
    : '<div class="empty">No servers yet.</div>';

  return `
    <div class="section-head">
      <h2>Configured servers</h2>
      <button data-action="server-new">Add server</button>
    </div>
    ${cards}
    ${state.serverTest ? serverTestPanel() : ""}
    ${state.forms.server ? serverForm(state.forms.server.item) : ""}`;
}

function serverCard(server) {
  const tested = state.serverTest?.id === server.id ? state.serverTest.result : null;
  return `
    <article class="card">
      <h3>${esc(server.name)} ${server.username === "root" ? '<span class="badge warn">root</span>' : ""}</h3>
      <div class="meta mono">${esc(server.username)}@${esc(server.host)}:${server.port}</div>
      <p style="margin:0 0 10px">
        <span class="badge">${esc(AUTH_LABELS[server.auth_type] || server.auth_type)}</span>
        ${server.host_key_fingerprint ? '<span class="badge ok">trusted</span>' : '<span class="badge warn">untrusted</span>'}
      </p>
      <div class="card-actions">
        <button class="small ghost" data-action="server-test" data-id="${esc(server.id)}">Test</button>
        <button class="small ghost" data-action="server-edit" data-id="${esc(server.id)}">Edit</button>
        <button class="small danger" data-action="server-delete" data-id="${esc(server.id)}">Delete</button>
      </div>
      ${tested ? `<p class="muted" style="margin:10px 0 0;font-size:12px">Prerequisites ${tested.ok ? "OK" : "incomplete"} · ${esc(tested.fingerprint)}</p>` : ""}
    </article>`;
}

function serverTestPanel() {
  const result = state.serverTest.result;
  return `
    <div class="panel">
      <div class="section-head">
        <h2>Connection test</h2>
        <button class="small ghost" data-action="server-test-close">Dismiss</button>
      </div>
      <p><span class="badge ${result.ok ? "ok" : "bad"}">${result.ok ? "prerequisites ok" : "prerequisites missing"}</span></p>
      <p class="mono">${esc(result.algorithm)} ${esc(result.fingerprint)}</p>
      <pre class="mono">${esc(result.details || "")}</pre>
      ${
        result.trusted
          ? '<p class="muted">Host key matches the pinned fingerprint.</p>'
          : `<p><span class="badge warn">untrusted</span> Verify this fingerprint out of band before trusting it.</p>
             <button data-action="server-trust" data-id="${esc(state.serverTest.id)}" data-fingerprint="${esc(result.fingerprint)}">Trust this host key</button>`
      }
    </div>`;
}

function serverForm(existing) {
  const server = existing || {
    name: "",
    host: "",
    port: 22,
    username: "",
    auth_type: "key_file",
    key_path: "",
    sudo: "",
    host_key_fingerprint: null,
  };
  const requiresSecret = server.auth_type === "password" || server.auth_type === "key_text";
  return `
    <div class="panel">
      <h2>${existing ? "Edit server" : "Add server"}</h2>
      <form data-form="server">
        <div class="form-grid">
          <label class="field"><span>Name</span><input name="name" required value="${esc(server.name)}" placeholder="Production" /></label>
          <label class="field"><span>Host</span><input name="host" required value="${esc(server.host)}" placeholder="server.example.org" /></label>
          <label class="field"><span>Port</span><input name="port" type="number" min="1" max="65535" value="${esc(server.port)}" /></label>
          <label class="field"><span>Username</span><input name="username" required value="${esc(server.username)}" placeholder="deploy" /></label>
          <label class="field">
            <span>Authentication</span>
            <select name="auth_type">
              ${Object.entries(AUTH_LABELS)
                .filter(([value]) => value !== "agent" || server.auth_type === "agent")
                .map(([value, label]) => `<option value="${value}" ${server.auth_type === value ? "selected" : ""}>${label}${value === "agent" ? " (not enabled in this build)" : ""}</option>`)
                .join("")}
            </select>
          </label>
          <label class="field" id="server-key-path-field" style="${server.auth_type === "key_file" ? "" : "display:none"}"><span>Key file path</span><input name="key_path" value="${esc(server.key_path || "")}" placeholder="C:\\Users\\you\\.ssh\\id_ed25519" /></label>
          <label class="field full">
            <span id="server-secret-label">${requiresSecret ? "Password or private key" : "Key passphrase (optional)"}</span>
            <input id="server-secret-input" name="secret" type="password" autocomplete="new-password" placeholder="${server.secret_ref ? "Leave blank to keep the stored secret" : requiresSecret ? "Required" : "Only if the key is encrypted"}" />
          </label>
          <label class="field full"><span>sudo command (optional)</span><input name="sudo" value="${esc(server.sudo || "")}" placeholder="sudo" /></label>
        </div>
        <p class="muted" style="font-size:12px">Secrets are stored in the OS keychain, never in the database.</p>
        <div class="form-actions">
          <button type="submit" class="primary">Save server</button>
          <button type="button" class="ghost" data-action="server-cancel">Cancel</button>
        </div>
      </form>
    </div>`;
}

/* ----------------------------------------------------------------- projects */

function renderProjects() {
  const cards = state.projects.length
    ? `<div class="grid">${state.projects.map(projectCard).join("")}</div>`
    : '<div class="empty">No projects yet.</div>';
  return `
    <div class="section-head">
      <h2>Local projects</h2>
      <button data-action="project-new">Add project</button>
    </div>
    ${cards}
    ${state.forms.project ? projectForm(state.forms.project.item) : ""}`;
}

function projectCard(project) {
  return `
    <article class="card">
      <h3>${esc(project.name)}</h3>
      <div class="meta mono">${esc(project.local_path)}</div>
      <p style="margin:0 0 10px">
        <span class="badge">${esc(project.source_mode)}</span>
        <span class="badge ${project.newline === "lf" ? "accent" : ""}">${esc(project.newline)}</span>
        ${project.include.length ? `<span class="badge">${project.include.length} include</span>` : ""}
      </p>
      <div class="card-actions">
        <button class="small ghost" data-action="project-edit" data-id="${esc(project.id)}">Edit</button>
        <button class="small ghost" data-action="project-targets" data-id="${esc(project.id)}">Targets</button>
        <button class="small danger" data-action="project-delete" data-id="${esc(project.id)}">Delete</button>
      </div>
    </article>`;
}

function projectForm(existing) {
  const project = existing || {
    name: "",
    local_path: "",
    source_mode: "auto",
    include: [],
    exclude: [],
    newline: "preserve",
  };
  return `
    <div class="panel">
      <h2>${existing ? "Edit project" : "Add project"}</h2>
      <form data-form="project">
        <div class="form-grid">
          <label class="field"><span>Name</span><input name="name" required value="${esc(project.name)}" placeholder="Website" /></label>
          <label class="field"><span>Local path</span>
            <div style="display:flex;gap:6px">
              <input name="local_path" required value="${esc(project.local_path)}" placeholder="C:\\Projects\\site" />
              <button type="button" class="ghost small" data-action="browse-project">Browse</button>
            </div>
          </label>
          <label class="field">
            <span>Source mode</span>
            <select name="source_mode">
              <option value="auto" ${project.source_mode === "auto" ? "selected" : ""}>Auto</option>
              <option value="git" ${project.source_mode === "git" ? "selected" : ""}>Git</option>
              <option value="files" ${project.source_mode === "files" ? "selected" : ""}>Files</option>
            </select>
          </label>
          <label class="field">
            <span>Newline policy</span>
            <select name="newline">
              <option value="preserve" ${project.newline === "preserve" ? "selected" : ""}>Preserve bytes</option>
              <option value="lf" ${project.newline === "lf" ? "selected" : ""}>Convert CRLF to LF</option>
            </select>
          </label>
          <label class="field"><span>Include roots or globs (one per line)</span><textarea name="include">${esc(project.include.join("\n"))}</textarea></label>
          <label class="field"><span>Exclude globs (one per line)</span><textarea name="exclude">${esc(project.exclude.join("\n"))}</textarea></label>
        </div>
        <div class="form-actions">
          <button type="submit" class="primary">Save project</button>
          <button type="button" class="ghost" data-action="project-cancel">Cancel</button>
        </div>
      </form>
    </div>`;
}

/* ------------------------------------------------------------------ targets */

function renderTargets() {
  const cards = state.targets.length
    ? `<div class="grid">${state.targets.map(targetCard).join("")}</div>`
    : '<div class="empty">No targets yet. Add a project and a server first.</div>';
  return `
    <div class="section-head">
      <h2>Deploy targets</h2>
      <button data-action="target-new">Add target</button>
    </div>
    ${cards}
    ${state.forms.target ? targetForm(state.forms.target.item) : ""}`;
}

function targetCard(target) {
  const server = state.servers.find((item) => item.id === target.server_id);
  const project = state.projects.find((item) => item.id === target.project_id);
  return `
    <article class="card">
      <h3>${esc(target.name)}</h3>
      <div class="meta mono">${esc(target.remote_path)}</div>
      <p class="muted" style="font-size:12px;margin:0 0 10px">${esc(project?.name || "missing project")} · ${esc(server?.host || "missing server")}</p>
      <p style="margin:0 0 10px">
        ${target.protected ? '<span class="badge warn">protected</span>' : ""}
        ${target.apply_permissions ? '<span class="badge">permissions</span>' : ""}
        ${target.checks.length ? `<span class="badge info">${target.checks.length} checks</span>` : ""}
        ${target.watch ? '<span class="badge ok">watching</span>' : ""}
      </p>
      <div class="card-actions">
        <button class="small primary" data-action="target-deploy" data-id="${esc(target.id)}">Deploy</button>
        <button class="small ghost" data-action="target-edit" data-id="${esc(target.id)}">Edit</button>
        <button class="small ghost" data-action="target-watch" data-id="${esc(target.id)}">${target.watch ? "Unwatch" : "Watch"}</button>
        <button class="small danger" data-action="target-delete" data-id="${esc(target.id)}">Delete</button>
      </div>
    </article>`;
}

function targetForm(existing) {
  const target = existing || {
    project_id: state.projects[0]?.id || "",
    server_id: state.servers[0]?.id || "",
    name: "",
    remote_path: "",
    owner: "",
    group_name: "",
    dir_mode: "755",
    file_mode: "644",
    exec_mode: "755",
    apply_permissions: false,
    checks: [],
    post_commands: [],
    watch: false,
    protected: false,
    health: null,
  };
  const presetIds = new Set(
    target.checks.filter((check) => CHECK_PRESETS.some((preset) => preset.command === check.command)).map((check) => check.command),
  );
  const customChecks = target.checks.filter((check) => !CHECK_PRESETS.some((preset) => preset.command === check.command));
  const health = target.health || {};

  return `
    <div class="panel">
      <h2>${existing ? "Edit target" : "Add target"}</h2>
      <form data-form="target">
        <div class="form-grid">
          <label class="field"><span>Name</span><input name="name" required value="${esc(target.name)}" /></label>
          <label class="field"><span>Remote path</span><input name="remote_path" required value="${esc(target.remote_path)}" placeholder="/var/www/site" /></label>
          <label class="field">
            <span>Project</span>
            <select name="project_id">${state.projects.map((project) => `<option value="${esc(project.id)}" ${project.id === target.project_id ? "selected" : ""}>${esc(project.name)}</option>`).join("")}</select>
          </label>
          <label class="field">
            <span>Server</span>
            <select name="server_id">${state.servers.map((server) => `<option value="${esc(server.id)}" ${server.id === target.server_id ? "selected" : ""}>${esc(server.name)}</option>`).join("")}</select>
          </label>
          <label class="field"><span>Owner (optional)</span><input name="owner" value="${esc(target.owner || "")}" placeholder="www-data" /></label>
          <label class="field"><span>Group (optional)</span><input name="group_name" value="${esc(target.group_name || "")}" placeholder="www-data" /></label>
          <label class="field"><span>Directory mode</span><input name="dir_mode" value="${esc(target.dir_mode)}" /></label>
          <label class="field"><span>File mode</span><input name="file_mode" value="${esc(target.file_mode)}" /></label>
          <label class="field"><span>Executable mode</span><input name="exec_mode" value="${esc(target.exec_mode)}" /></label>
          <div class="field">
            <span>&nbsp;</span>
            <label class="checkline"><input type="checkbox" name="apply_permissions" ${target.apply_permissions ? "checked" : ""} /> Apply ownership and modes</label>
            <label class="checkline"><input type="checkbox" name="watch" ${target.watch ? "checked" : ""} /> Watch and redeploy on save</label>
            <label class="checkline"><input type="checkbox" name="protected" ${target.protected ? "checked" : ""} /> Protected target (extra confirmation)</label>
          </div>
          <div class="field full">
            <span>Lint checks</span>
            ${CHECK_PRESETS.map(
              (preset) => `<label class="checkline"><input type="checkbox" name="preset" value="${preset.id}" ${presetIds.has(preset.command) ? "checked" : ""} /> ${preset.label}</label>`,
            ).join("")}
          </div>
          <label class="field full"><span>Custom check commands (one per line, run from the staging directory)</span><textarea name="custom_checks">${esc(customChecks.map((check) => check.command).join("\n"))}</textarea></label>
          <label class="field full"><span>Post-deploy commands (one per line, run from the target)</span><textarea name="post_commands">${esc(target.post_commands.join("\n"))}</textarea></label>
          <label class="field"><span>Health check URL</span><input name="health_url" value="${esc(health.http_url || "")}" placeholder="https://example.org/" /></label>
          <label class="field"><span>Expected status</span><input name="expected_status" type="number" value="${esc(health.expected_status || "")}" placeholder="200" /></label>
          <label class="field full"><span>Remote health command (optional)</span><input name="health_command" value="${esc(health.remote_command || "")}" placeholder="test -f {remote_path}/index.php" /></label>
        </div>
        <div class="form-actions">
          <button type="submit" class="primary">Save target</button>
          <button type="button" class="ghost" data-action="target-cancel">Cancel</button>
        </div>
      </form>
    </div>`;
}

/* ------------------------------------------------------------------ history */

function renderHistory() {
  if (!state.targets.length) {
    return '<div class="empty">Add a target to see run history.</div>';
  }
  const history = state.history;
  const runs = history.runs.length
    ? `<div class="table-wrap"><table>
        <thead><tr><th>Started</th><th>Kind</th><th>Status</th><th>Added</th><th>Changed</th><th>Deleted</th><th>Pruned</th><th>Bytes</th></tr></thead>
        <tbody>${history.runs
          .map(
            (run) => `<tr class="clickable" data-action="run-view" data-id="${esc(run.id)}">
              <td>${esc(fmtDate(run.started_at))}</td>
              <td>${esc(run.kind)}</td>
              <td>${statusBadge(run.status)}</td>
              <td>${run.added}</td><td>${run.changed}</td><td>${run.deleted}</td><td>${run.pruned}</td>
              <td class="mono">${fmtBytes(run.bytes)}</td>
            </tr>`,
          )
          .join("")}</tbody></table></div>`
    : '<div class="empty">No runs yet.</div>';

  const revisions = history.revisions.length
    ? `<div class="panel">
        <h3>Deploy an older revision</h3>
        <div class="toolbar">
          <select id="revision-select">${history.revisions
            .map((revision) => `<option value="${esc(revision.sha)}">${esc(revision.short)} · ${esc(revision.subject)} · ${esc(fmtDate(revision.date))}</option>`)
            .join("")}</select>
          <button data-action="revision-deploy" class="primary">Deploy revision</button>
        </div>
        <p class="muted" style="font-size:12px">Builds the tree from git without touching your working directory.</p>
      </div>`
    : "";

  return `
    <div class="toolbar">
      <label class="field" style="min-width:260px;margin:0">
        <span>Target</span>
        <select id="history-target">${state.targets
          .map((target) => `<option value="${esc(target.id)}" ${target.id === history.targetId ? "selected" : ""}>${esc(target.name)}</option>`)
          .join("")}</select>
      </label>
      <span class="spacer"></span>
      <button data-action="history-refresh" class="ghost">Refresh</button>
    </div>
    ${runs}
    ${history.runDetail ? runDetailPanel(history.runDetail) : ""}
    ${revisions}`;
}

function runDetailPanel(detail) {
  return `
    <div class="panel">
      <div class="section-head">
        <h3 style="margin:0">Run ${esc(detail.run.id.slice(0, 8))} ${statusBadge(detail.run.status)}</h3>
        <button class="small ghost" data-action="run-close">Close</button>
      </div>
      <p class="muted">${esc(fmtDate(detail.run.started_at))} · ${esc(detail.run.kind)} · ${fmtBytes(detail.run.bytes)}</p>
      <pre class="log mono" style="height:260px">${esc(detail.log_tail || "No log recorded.")}</pre>
    </div>`;
}

/* ----------------------------------------------------------------- settings */

function renderSettings() {
  const settings = state.settings || {};
  const paths = state.paths || {};
  const vault = state.vault || {};
  const vaultBlock = vault.exists && vault.locked
    ? `<div class="panel">
        <h2>Secret vault is locked</h2>
        <p class="muted">Secrets are stored in an age-encrypted vault at <span class="mono">${esc(vault.path || "")}</span>. Enter the vault passphrase to unlock it for this session.</p>
        <form data-form="vault">
          <div class="form-grid">
            <label class="field full"><span>Vault passphrase</span><input name="passphrase" type="password" autocomplete="current-password" required /></label>
          </div>
          <div class="form-actions"><button type="submit" class="primary">Unlock vault</button></div>
        </form>
      </div>`
    : "";
  return `
    <div class="panel">
      <h2>Application settings</h2>
      <form data-form="settings">
        <div class="form-grid">
          <label class="field"><span>Max concurrent runs</span><input name="max_concurrent_runs" type="number" min="1" value="${esc(settings.max_concurrent_runs || 1)}" /></label>
          <label class="field"><span>Log retention (days)</span><input name="log_retention_days" type="number" min="1" value="${esc(settings.log_retention_days || 14)}" /></label>
          <label class="field"><span>Remote staging base</span><input name="remote_stage_base" value="${esc(settings.remote_stage_base || "/tmp")}" /></label>
          <label class="field"><span>Snapshot directory (optional)</span><input name="snapshot_path" value="${esc(settings.snapshot_path || "")}" /></label>
          <label class="field"><span>Snapshot retention</span><input name="snapshot_retention" type="number" min="1" value="${esc(settings.snapshot_retention || 3)}" /></label>
          <div class="field">
            <span>&nbsp;</span>
            <label class="checkline"><input type="checkbox" name="snapshots_enabled" ${settings.snapshots_enabled ? "checked" : ""} /> Take a server snapshot before apply</label>
            <label class="checkline"><input type="checkbox" name="autostart" ${settings.autostart ? "checked" : ""} /> Start with the operating system</label>
          </div>
        </div>
        <div class="form-actions">
          <button type="submit" class="primary">Save settings</button>
        </div>
      </form>
    </div>
    ${vaultBlock}
    <div class="panel">
      <h2>Local data</h2>
      <p class="mono muted">Config: ${esc(paths.config_dir || "")}</p>
      <p class="mono muted">Database: ${esc(paths.database || "")}</p>
      <p class="mono muted">Logs: ${esc(paths.logs_dir || "")}</p>
      <p class="muted">Automatic updates are not available in v0.1.</p>
      <div class="form-actions">
        <button class="ghost" data-action="open-logs">Open logs folder</button>
        <button class="danger" data-action="quit">Quit Unki Sling</button>
      </div>
    </div>`;
}

/* ----------------------------------------------------------------- actions */

async function go(view) {
  state.view = view;
  if (view === "history") await loadHistory();
  render();
}

async function loadHistory() {
  if (!state.history.targetId && state.targets.length) {
    state.history.targetId = state.targets[0].id;
  }
  if (!state.history.targetId) {
    state.history.runs = [];
    state.history.revisions = [];
    return;
  }
  const targetId = state.history.targetId;
  const [runs, revisions] = await Promise.all([
    invoke("list_runs", { targetId, page: 0 }).catch(() => []),
    invoke("list_revisions", { targetId }).catch(() => []),
  ]);
  state.history.runs = runs;
  state.history.revisions = revisions;
}

async function handleAction(element) {
  const action = element.dataset.action;
  const id = element.dataset.id;

  if (action === "refresh") {
    await reloadAll();
    render();
    return;
  }
  if (action === "server-new") {
    state.forms.server = { item: null };
    state.view = "servers";
    render();
    return;
  }
  if (action === "server-edit") {
    const server = state.servers.find((item) => item.id === id);
    state.forms.server = { item: { ...server } };
    render();
    return;
  }
  if (action === "server-cancel") {
    state.forms.server = null;
    render();
    return;
  }
  if (action === "server-delete") {
    const server = state.servers.find((item) => item.id === id);
    if (!confirm(`Delete server ${server?.name}? Targets using it must be removed first.`)) return;
    await invoke("delete_server", { id });
    await reloadAll();
    render();
    toast("Server deleted", "ok");
    return;
  }
  if (action === "server-test") {
    toast("Testing connection…");
    const result = await invoke("test_server", { id });
    state.serverTest = { id, result };
    state.view = "servers";
    render();
    toast(result.ok ? "Connection OK" : "Connected, but prerequisites are missing", result.ok ? "ok" : "");
    return;
  }
  if (action === "server-test-close") {
    state.serverTest = null;
    render();
    return;
  }
  if (action === "server-trust") {
    const fingerprint = element.dataset.fingerprint;
    if (!confirm(`Trust ${fingerprint} for this server?`)) return;
    await invoke("trust_host_key", { serverId: id, fingerprint });
    await reloadAll();
    render();
    toast("Host key pinned", "ok");
    return;
  }
  if (action === "project-new") {
    state.forms.project = { item: null };
    state.view = "projects";
    render();
    return;
  }
  if (action === "project-edit") {
    const project = state.projects.find((item) => item.id === id);
    state.forms.project = { item: { ...project } };
    render();
    return;
  }
  if (action === "project-cancel") {
    state.forms.project = null;
    render();
    return;
  }
  if (action === "project-delete") {
    const project = state.projects.find((item) => item.id === id);
    if (!confirm(`Delete project ${project?.name}? Its targets will also be deleted.`)) return;
    await invoke("delete_project", { id });
    await reloadAll();
    render();
    toast("Project deleted", "ok");
    return;
  }
  if (action === "project-targets") {
    state.view = "targets";
    render();
    return;
  }
  if (action === "browse-project") {
    if (!openDialog) {
      toast("Folder picker is unavailable", "error");
      return;
    }
    const selected = await openDialog({ directory: true, multiple: false, title: "Select project folder" });
    if (selected && !Array.isArray(selected)) {
      const input = document.querySelector('input[name="local_path"]');
      if (input) input.value = selected;
    }
    return;
  }
  if (action === "target-new") {
    state.forms.target = { item: null };
    state.view = "targets";
    render();
    return;
  }
  if (action === "target-edit") {
    const target = state.targets.find((item) => item.id === id);
    state.forms.target = { item: { ...target } };
    render();
    return;
  }
  if (action === "target-cancel") {
    state.forms.target = null;
    render();
    return;
  }
  if (action === "target-delete") {
    const target = state.targets.find((item) => item.id === id);
    if (!confirm(`Delete target ${target?.name}? The server files are left alone.`)) return;
    await invoke("delete_target", { id });
    await reloadAll();
    render();
    toast("Target deleted", "ok");
    return;
  }
  if (action === "target-deploy") {
    state.selectedTargetId = id;
    state.plan = null;
    state.view = "deploy";
    render();
    return;
  }
  if (action === "target-watch") {
    const target = state.targets.find((item) => item.id === id);
    await invoke("set_watch", { targetId: id, enabled: !target.watch });
    await reloadAll();
    render();
    toast(target.watch ? "Watch disabled" : "Watch enabled", "ok");
    return;
  }
  if (action === "plan") {
    await previewPlan();
    return;
  }
  if (action === "run-dry") {
    await startRun("dry");
    return;
  }
  if (action === "run-apply") {
    await startRun("apply");
    return;
  }
  if (action === "verify") {
    await verifySelected();
    return;
  }
  if (action === "cancel") {
    if (state.runId) {
      const cancelled = await invoke("cancel_run", { runId: state.runId });
      toast(cancelled ? "Cancelling…" : "Run is no longer active");
    }
    return;
  }
  if (action === "history-refresh") {
    await loadHistory();
    render();
    return;
  }
  if (action === "run-view") {
    state.history.runDetail = await invoke("get_run", { runId: id });
    render();
    return;
  }
  if (action === "run-close") {
    state.history.runDetail = null;
    render();
    return;
  }
  if (action === "revision-deploy") {
    const sha = $("#revision-select")?.value;
    const target = selectedTarget() || state.targets.find((item) => item.id === state.history.targetId);
    if (!sha || !target) return;
    if (target.protected && !confirm(`${target.name} is protected. Deploy revision ${sha.slice(0, 8)}?`)) return;
    state.selectedTargetId = target.id;
    state.logs = [];
    state.runStatus = "running";
    state.running = true;
    state.runId = null;
    state.view = "deploy";
    render();
    try {
      state.runId = await invoke("deploy_revision", { targetId: target.id, sha, allowProtected: true });
      render();
    } catch (error) {
      state.running = false;
      toastError(error);
    }
    return;
  }
  if (action === "open-logs") {
    if (openExternal && state.paths?.logs_dir) {
      await openExternal(state.paths.logs_dir);
    } else {
      toast("Could not open the logs folder", "error");
    }
    return;
  }
  if (action === "quit") {
    await invoke("quit_app");
    return;
  }
}

async function previewPlan() {
  const target = selectedTarget();
  if (!target) return;
  try {
    state.plan = await invoke("plan_deploy", { targetId: target.id, gitRef: null });
    render();
    const empty = !state.plan.added.length && !state.plan.changed.length && !state.plan.deleted.length;
    toast(empty ? "No changes" : "Plan ready", "ok");
  } catch (error) {
    toastError(error);
  }
}

async function startRun(mode) {
  const target = selectedTarget();
  if (!target) return;
  if (target.protected && mode === "apply" && !confirm(`${target.name} is protected. Deploy to ${target.remote_path}?`)) {
    return;
  }
  state.logs = [];
  state.running = true;
  state.runId = null;
  state.runStatus = "running";
  render();
  try {
    state.runId = await invoke("start_deploy", {
      targetId: target.id,
      mode,
      force: state.force,
      allowProtected: true,
    });
    render();
  } catch (error) {
    state.running = false;
    state.runStatus = null;
    toastError(error);
    render();
  }
}

async function verifySelected() {
  const target = selectedTarget();
  if (!target) return;
  try {
    const report = await invoke("verify_target", { targetId: target.id });
    toast(report.summary, report.ok ? "ok" : "error");
    if (!report.ok) {
      const detail = [
        ...report.missing.map((path) => `missing: ${path}`),
        ...report.modified.map((item) => `modified: ${item.path}`),
      ].join("\n");
      toast(detail || report.summary, "error");
    }
    if (state.view === "history") await loadHistory();
    render();
  } catch (error) {
    toastError(error);
  }
}

/* ------------------------------------------------------------------- forms */

async function handleSubmit(form) {
  const kind = form.dataset.form;
  const data = new FormData(form);
  const text = (name) => String(data.get(name) || "").trim();
  const lines = (name) =>
    String(data.get(name) || "")
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean);

  if (kind === "server") {
    const existing = state.forms.server?.item;
    const server = {
      ...(existing || {}),
      name: text("name"),
      host: text("host"),
      port: Number(text("port") || 22),
      username: text("username"),
      auth_type: text("auth_type"),
      key_path: text("key_path") || null,
      sudo: text("sudo") || null,
    };
    const secret = String(data.get("secret") || "");
    const saved = await invoke("save_server", { server, secret: secret || null });
    state.forms.server = null;
    state.serverTest = null;
    await reloadAll();
    state.selectedTargetId = state.selectedTargetId || null;
    render();
    toast(`Saved ${saved.name}`, "ok");
    return;
  }

  if (kind === "project") {
    const existing = state.forms.project?.item;
    const project = {
      ...(existing || {}),
      name: text("name"),
      local_path: text("local_path"),
      source_mode: text("source_mode"),
      newline: text("newline"),
      include: lines("include"),
      exclude: lines("exclude"),
    };
    const saved = await invoke("save_project", { project });
    state.forms.project = null;
    await reloadAll();
    render();
    toast(`Saved ${saved.name}`, "ok");
    return;
  }

  if (kind === "target") {
    const existing = state.forms.target?.item;
    const checks = [];
    for (const presetId of data.getAll("preset")) {
      const preset = CHECK_PRESETS.find((item) => item.id === presetId);
      if (preset) checks.push({ name: preset.label, command: preset.command, enabled: true });
    }
    for (const command of lines("custom_checks")) {
      checks.push({ name: "custom", command, enabled: true });
    }
    const healthUrl = text("health_url");
    const healthCommand = text("health_command");
    const expected = Number(text("expected_status"));
    const target = {
      ...(existing || {}),
      project_id: text("project_id"),
      server_id: text("server_id"),
      name: text("name"),
      remote_path: text("remote_path"),
      owner: text("owner") || null,
      group_name: text("group_name") || null,
      dir_mode: text("dir_mode"),
      file_mode: text("file_mode"),
      exec_mode: text("exec_mode"),
      apply_permissions: data.get("apply_permissions") === "on",
      checks,
      post_commands: lines("post_commands"),
      watch: data.get("watch") === "on",
      protected: data.get("protected") === "on",
      health: healthUrl || healthCommand
        ? {
            http_url: healthUrl || null,
            expected_status: expected || null,
            timeout_secs: 15,
            remote_command: healthCommand || null,
          }
        : null,
    };
    const saved = await invoke("save_target", { target });
    state.forms.target = null;
    await reloadAll();
    state.selectedTargetId = saved.id;
    render();
    toast(`Saved ${saved.name}`, "ok");
    return;
  }

  if (kind === "vault") {
    const passphrase = String(data.get("passphrase") || "");
    await invoke("unlock_vault", { passphrase });
    state.vault = await invoke("vault_status");
    render();
    toast("Secret vault unlocked", "ok");
    return;
  }

  if (kind === "settings") {
    const settings = {
      ...state.settings,
      max_concurrent_runs: Number(text("max_concurrent_runs") || 1),
      log_retention_days: Number(text("log_retention_days") || 14),
      remote_stage_base: text("remote_stage_base") || "/tmp",
      snapshot_path: text("snapshot_path"),
      snapshot_retention: Number(text("snapshot_retention") || 3),
      snapshots_enabled: data.get("snapshots_enabled") === "on",
      autostart: data.get("autostart") === "on",
    };
    state.settings = await invoke("save_settings", { settings });
    render();
    toast("Settings saved", "ok");
  }
}

/* ------------------------------------------------------------------ events */

function handleDeployLog(payload) {
  if (!payload) return;
  if (state.runId && payload.run_id !== state.runId) return;
  if (!state.runId) state.runId = payload.run_id;
  const entry = { stream: payload.stream, line: payload.line };
  state.logs.push(entry);
  if (state.logs.length > 3000) state.logs.splice(0, state.logs.length - 3000);
  const log = $("#deploy-log");
  if (!log) return;
  const wrapper = document.createElement("div");
  wrapper.innerHTML = logLine(entry);
  log.appendChild(wrapper.firstElementChild);
  while (log.childElementCount > 3000) log.removeChild(log.firstChild);
  log.scrollTop = log.scrollHeight;
}

function handleDeployState(payload) {
  if (!payload) return;
  if (state.runId && payload.run_id !== state.runId) return;
  if (!state.runId) state.runId = payload.run_id;
  state.runStatus = payload.status;
  state.running = payload.status === "running";
  const summary = payload.summary || {};
  if (payload.status !== "running") {
    toast(`${payload.status}: ${summary.message || ""}`, payload.status === "ok" ? "ok" : "error");
    if (state.view === "history") {
      loadHistory().then(render).catch(() => {});
    }
  }
  render();
}

async function setupEvents() {
  if (!listen) return;
  await listen("deploy:log", (event) => handleDeployLog(event.payload));
  await listen("deploy:state", (event) => handleDeployState(event.payload));
  await listen("watch:event", (event) => {
    const count = event.payload?.paths?.length || 0;
    toast(`Watch: ${count} file change${count === 1 ? "" : "s"} queued`, "ok");
  });
  await listen("watch:paused", (event) => {
    const paused = Boolean(event.payload);
    const dot = $("#watch-indicator");
    if (dot) dot.classList.toggle("live", !paused && state.targets.some((target) => target.watch));
    const label = $("#watch-label");
    if (label) {
      label.textContent = paused ? "Watch paused" : `${state.targets.filter((target) => target.watch).length} target(s) watched`;
    }
    toast(paused ? "Watching paused" : "Watching resumed", "ok");
  });
  await listen("hostkey:prompt", (event) => {
    toast(`Host key ${event.payload?.fingerprint || ""} needs confirmation`, "error");
  });
}

document.addEventListener("change", async (event) => {
  const element = event.target;
  if (element.name === "auth_type" && element.closest('form[data-form="server"]')) {
    const needsSecret = element.value === "password" || element.value === "key_text";
    const label = $("#server-secret-label");
    if (label) label.textContent = needsSecret ? "Password or private key" : "Key passphrase (optional)";
    const input = $("#server-secret-input");
    if (input) input.placeholder = needsSecret ? "Required" : "Only if the key is encrypted";
    const keyField = $("#server-key-path-field");
    if (keyField) keyField.style.display = element.value === "key_file" ? "" : "none";
  }
  if (element.id === "deploy-target") {
    state.selectedTargetId = element.value;
    state.plan = null;
    render();
  }
  if (element.id === "force-deploy") {
    state.force = element.checked;
  }
  if (element.id === "history-target") {
    state.history.targetId = element.value;
    state.history.runDetail = null;
    try {
      await loadHistory();
    } catch (error) {
      toastError(error);
    }
    render();
  }
});

document.addEventListener("submit", async (event) => {
  const form = event.target.closest("form[data-form]");
  if (!form) return;
  event.preventDefault();
  try {
    await handleSubmit(form);
  } catch (error) {
    toastError(error);
  }
});

document.addEventListener("click", async (event) => {
  const nav = event.target.closest("[data-view]");
  if (nav) {
    try {
      await go(nav.dataset.view);
    } catch (error) {
      toastError(error);
    }
    return;
  }
  const action = event.target.closest("[data-action]");
  if (!action) return;
  event.preventDefault();
  try {
    await handleAction(action);
  } catch (error) {
    toastError(error);
  }
});

async function boot() {
  if (!invoke) {
    $("#alert").textContent =
      "Unki Sling must run inside its desktop window. Start it with the unki-sling-app binary.";
    return;
  }
  try {
    await reloadAll();
    await setupEvents();
    render();
  } catch (error) {
    $("#alert").textContent = String(error?.message || error);
  }
}

boot();
