/* Unki Sling desktop UI. Static, no bundler. */

const tauri = window.__TAURI__ || {};
const invoke = tauri.core?.invoke || tauri.invoke;
const listen = tauri.event?.listen;
const openDialog = tauri.dialog?.open;

const PRESET_CHECKS = [
  { id: "php", label: "PHP syntax", command: "find . -type f -name '*.php' -print0 | xargs -0 -n1 php -l" },
  { id: "node", label: "Node syntax", command: "find . -type f -name '*.js' -print0 | xargs -0 -n1 node --check" },
  { id: "python", label: "Python compile", command: "python3 -m compileall -q ." },
  { id: "shell", label: "Shell syntax", command: "find . -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n" },
];

const COMMON_EXCLUDES = ["node_modules", ".venv", "__pycache__", ".DS_Store", "Thumbs.db", "dist", "build"];
const ACTIVITY_LIMIT = 10;

const AUTH_LABELS = {
  key_file: "Key file",
  key_text: "Pasted key",
  password: "Password",
};

const SOURCE_LABELS = { auto: "Automatic", git: "Git", files: "Folder" };

const state = {
  route: { name: "deployments" },
  deployments: [],
  servers: [],
  settings: null,
  paths: null,
  vault: null,
  watch: { items: [], paused: false },
  wizard: null,
  detail: null,
  detailTab: "changes",
  detailPlan: null,
  detailPlanLoading: false,
  detailPlanFor: null,
  detailRuns: [],
  detailRevisions: [],
  historyLoading: false,
  historyFor: null,
  detailLoading: false,
  detailError: "",
  detailRun: null,
  planExpanded: false,
  historyExpanded: false,
  logs: [],
  running: false,
  runId: null,
  runStatus: null,
  followId: null,
  serverForm: null,
  serverTest: null,
  serverTestError: "",
  activity: { runs: [], run: null, filter: "", showAll: false },
  loading: false,
};

const $ = (selector) => document.querySelector(selector);
const watchBusy = new Set();

/* ---------------------------------------------------------------- helpers */

function esc(value) {
  return String(value ?? "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  })[c]);
}

function currentTheme() {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark";
}

function applyTheme(theme) {
  const next = theme === "light" ? "light" : "dark";
  document.documentElement.dataset.theme = next;
  try {
    localStorage.setItem("unki-theme", next);
  } catch {
    /* localStorage can be unavailable; the in-memory theme still applies. */
  }
}

function setPath(object, path, value) {
  const parts = path.split(".");
  let current = object;
  for (let i = 0; i < parts.length - 1; i += 1) current = current[parts[i]];
  current[parts[parts.length - 1]] = value;
}

function icon(name, size = 18) {
  const paths = {
    plus: '<path d="M12 5v14M5 12h14"/>',
    arrow: '<path d="M5 12h14M13 6l6 6-6 6"/>',
    arrowLeft: '<path d="M19 12H5M11 18l-6-6 6-6"/>',
    server: '<rect x="3" y="4" width="18" height="6" rx="1.5"/><rect x="3" y="14" width="18" height="6" rx="1.5"/><path d="M7 7h.01M7 17h.01"/>',
    folder: '<path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>',
    play: '<path d="m8 5 11 7-11 7Z"/>',
    pause: '<path d="M9 5v14M15 5v14"/>',
    check: '<path d="m5 12 4 4L19 6"/>',
    alert: '<path d="M12 9v4M12 17h.01"/><path d="M10.3 3.9 2.4 18a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/>',
    clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    refresh: '<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/>',
    terminal: '<path d="m5 7 5 5-5 5"/><path d="M13 17h6"/>',
    shield: '<path d="M12 3 5 6v5c0 4.4 3 8.4 7 10 4-1.6 7-5.6 7-10V6Z"/>',
    edit: '<path d="M4 20h4l10-10-4-4L4 16Z"/><path d="m13 7 4 4"/>',
    trash: '<path d="M4 7h16M9 7V5h6v2M7 7l1 13h8l1-13"/>',
    close: '<path d="M6 6l12 12M18 6 6 18"/>',
    chevron: '<path d="m6 9 6 6 6-6"/>',
    external: '<path d="M14 4h6v6M20 4l-9 9"/><path d="M19 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1h5"/>',
    key: '<circle cx="8" cy="15" r="4"/><path d="m11 12 9-9M17 3l4 4-2 2-4-4"/>',
    more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
    dot: '<circle cx="12" cy="12" r="4" fill="currentColor" stroke="none"/>',
  };
  return `<svg viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name] || ""}</svg>`;
}

let toastTimer = null;
function toast(message, kind = "") {
  const element = $("#toast");
  element.textContent = String(message);
  element.className = `toast show ${kind}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => element.classList.remove("show"), 4600);
}

function askConfirm({
  title,
  message,
  confirmLabel = "Continue",
  cancelLabel = "Cancel",
  danger = false,
}) {
  return new Promise((resolve) => {
    const root = $("#dialog-root");
    root.innerHTML = `
      <div class="dialog-backdrop">
        <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
          <h2 id="dialog-title">${esc(title)}</h2>
          <p>${esc(message)}</p>
          <div class="dialog-actions">
            <button class="btn btn-secondary" type="button" data-dialog="cancel">${esc(cancelLabel)}</button>
            <button class="btn ${danger ? "btn-danger" : "btn-primary"}" type="button" data-dialog="confirm">${esc(confirmLabel)}</button>
          </div>
        </div>
      </div>`;
    const finish = (value) => {
      root.innerHTML = "";
      document.removeEventListener("keydown", onKey, true);
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        finish(false);
      }
    };
    root.querySelector('[data-dialog="cancel"]').addEventListener("click", () => finish(false));
    root.querySelector('[data-dialog="confirm"]').addEventListener("click", () => finish(true));
    root.querySelector(".dialog-backdrop").addEventListener("click", (event) => {
      if (event.target.classList.contains("dialog-backdrop")) finish(false);
    });
    document.addEventListener("keydown", onKey, true);
    requestAnimationFrame(() => {
      const target = root.querySelector(danger ? '[data-dialog="cancel"]' : '[data-dialog="confirm"]');
      target?.focus();
    });
  });
}

function toastError(error) {
  const message = typeof error === "string" ? error : error?.message || String(error);
  toast(message.replace(/^Error:\s*/, ""), "error");
}

function fmtDate(value) {
  if (!value) return "—";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

function fmtRelative(value) {
  if (!value) return "never";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const seconds = Math.round((Date.now() - date.getTime()) / 1000);
  if (seconds < 45) return "just now";
  if (seconds < 3600) return `${Math.round(seconds / 60)} min ago`;
  if (seconds < 86400) return `${Math.round(seconds / 3600)} h ago`;
  return date.toLocaleDateString();
}

function fmtBytes(bytes) {
  const value = Number(bytes || 0);
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

function basename(path) {
  return String(path || "").replace(/[\\/]+$/, "").split(/[\\/]/).pop() || "";
}

function deploymentById(id) {
  return state.deployments.find((item) => item.id === id) || null;
}

function watchStateFor(id) {
  return state.watch.items.find((item) => item.target_id === id)?.watching ?? false;
}

function isWatching(deployment) {
  const entry = state.watch.items.find((item) => item.target_id === deployment.id);
  return entry ? entry.watching : Boolean(deployment.watch);
}

function statusPill(deployment) {
  if (deployment.status === "running") return '<span class="pill pill-primary"><span class="dot live"></span>Deploying</span>';
  if (deployment.status === "failed") return '<span class="pill pill-bad">Failed</span>';
  if (deployment.status === "never") return '<span class="pill">Not deployed</span>';
  if (deployment.status === "cancelled") return '<span class="pill pill-warn">Cancelled</span>';
  return '<span class="pill pill-ok">Deployed</span>';
}

function runPill(status) {
  if (status === "running") return '<span class="pill pill-primary"><span class="dot live"></span>Running</span>';
  if (status === "failed") return '<span class="pill pill-bad">Failed</span>';
  if (status === "cancelled") return '<span class="pill pill-warn">Cancelled</span>';
  return '<span class="pill pill-ok">OK</span>';
}

function statusText(deployment) {
  if (!deployment.last_run) return "Never deployed";
  return `Last deploy ${fmtRelative(deployment.last_run.started_at)} · ${deployment.last_run.changed + deployment.last_run.added} file(s) · ${fmtBytes(deployment.last_run.bytes)}`;
}

function checkSpecFromPreset(preset) {
  return { name: preset.label, command: preset.command, enabled: true };
}

function checksForPresetSelection(selected) {
  return PRESET_CHECKS.filter((preset) => selected.has(preset.command)).map(checkSpecFromPreset);
}

function hasPreset(checks, command) {
  return checks.some((check) => check.command === command && check.enabled !== false);
}

/* ---------------------------------------------------------------- loading */

async function loadAll() {
  const [deployments, servers, settings, paths, vault, watch] = await Promise.all([
    invoke("list_deployments"),
    invoke("list_servers"),
    invoke("get_settings"),
    invoke("get_paths"),
    invoke("vault_status"),
    invoke("watch_status"),
  ]);
  state.deployments = deployments;
  state.servers = servers;
  state.settings = settings;
  state.paths = paths;
  state.vault = vault;
  state.watch = watch;
  updateWatchFooter();
}

function updateWatchFooter() {
  const active = state.watch.items.filter((item) => item.watching).length;
  const label = $("#watch-label");
  const dot = $("#watch-dot");
  const pause = $("#watch-pause");
  if (state.watch.paused) {
    label.textContent = "Watch paused";
    dot.className = "dot warn";
    pause.textContent = "Resume";
  } else {
    label.textContent = active > 0 ? `Watching ${active}` : "Watch idle";
    dot.className = active > 0 ? "dot live" : "dot";
    pause.textContent = "Pause";
  }
}

async function refreshDeployments() {
  state.deployments = await invoke("list_deployments");
  state.watch = await invoke("watch_status");
  updateWatchFooter();
}

/* ---------------------------------------------------------------- routing */

const PAGE_META = {
  deployments: ["Deployments", "Put a folder on a server and keep it in sync."],
  servers: ["Servers", "SSH endpoints and host-key trust."],
  activity: ["Activity", "Every deploy, check and revision."],
  settings: ["Settings", "Concurrency, retention and local data."],
};

async function navigate(route) {
  const previousId = state.route.id;
  state.route = route;
  state.detailRun = null;
  if (route.name === "deployment") {
    state.detailTab = route.tab || "changes";
    if (route.id !== previousId && !state.running) {
      state.logs = [];
      state.runId = null;
      state.runStatus = null;
    }
    if (route.id !== previousId) {
      state.planExpanded = false;
      state.historyExpanded = false;
    }
    await loadDeployment(route.id);
  }
  if (route.name === "activity") {
    await loadActivity();
  }
  render();
}

function go(route) {
  navigate(route).catch(toastError);
}

function render() {
  const app = $("#app");
  const isWizard = state.route.name === "wizard";
  app.classList.toggle("wizard-mode", isWizard);
  app.classList.toggle("detail-mode", state.route.name === "deployment");

  if (!isWizard) {
    const meta = PAGE_META[state.route.name === "deployment" ? "deployments" : state.route.name] || PAGE_META.deployments;
    $("#page-title").textContent = state.route.name === "deployment" ? state.detail?.summary.name || "Deployment" : meta[0];
    $("#page-subtitle").textContent = state.route.name === "deployment"
      ? "Plan, deploy and watch this folder."
      : meta[1];
  }

  document.querySelectorAll(".nav-item").forEach((item) => {
    const name = state.route.name === "deployment" || state.route.name === "wizard" ? "deployments" : state.route.name;
    item.classList.toggle("active", item.dataset.nav === name);
  });

  $("#top-actions").innerHTML = topActions();

  const views = {
    deployments: renderDeployments,
    deployment: renderDeployment,
    wizard: renderWizard,
    servers: renderServers,
    activity: renderActivity,
    settings: renderSettings,
  };
  $("#view").innerHTML = (views[state.route.name] || renderDeployments)();
  document.querySelectorAll("#view .log").forEach((element) => {
    element.scrollTop = element.scrollHeight;
  });
  if (state.route.name === "deployment") {
    const log = $("#detail-log");
    if (log) log.scrollTop = log.scrollHeight;
  }
}

function topActions() {
  if (state.route.name === "deployments") {
    if (!state.deployments.length) return "";
    return `<button class="btn btn-primary" data-action="new-deployment">${icon("plus", 16)} New deployment</button>`;
  }
  if (state.route.name === "servers") {
    return `<button class="btn btn-primary" data-action="add-server">${icon("plus", 16)} Add server</button>`;
  }
  if (state.route.name === "activity") {
    return `<button class="btn btn-secondary" data-action="refresh-activity">${icon("refresh", 16)} Refresh</button>`;
  }
  return "";
}

/* ---------------------------------------------------------------- home */

function renderDeployments() {
  if (!state.deployments.length) {
    return renderHero();
  }
  return `
    <div class="section-head">
      <h2>${state.deployments.length} deployment${state.deployments.length === 1 ? "" : "s"}</h2>
    </div>
    <div class="deployments">${state.deployments.map(renderDeploymentCard).join("")}</div>`;
}

function renderHero() {
  return `
    <section class="hero">
      <div>
        <span class="eyebrow"><span class="dot live"></span> Ready when you are</span>
        <h1>Deploy a folder.<br/>Keep it in sync.</h1>
        <p>Pick a folder, connect a server, and Unki Sling handles the rest. No scripts, no source-mode settings, no file lists to maintain.</p>
        <div class="hero-actions">
          <button class="btn btn-primary" data-action="new-deployment">${icon("plus", 16)} New deployment</button>
          <button class="btn btn-secondary" data-action="add-server">${icon("server", 16)} Add a server</button>
        </div>
        <ul class="hero-list">
          <li>.gitignore is respected automatically</li>
          <li>Auto-deploy on save is one toggle away</li>
          <li>Lint, permissions and drift checks run before apply</li>
        </ul>
      </div>
      <div class="hero-visual" aria-hidden="true">
        <div class="mock-card">
          <div class="mock-card-top"><span class="mock-title">Website</span><span class="pill pill-primary"><span class="dot live"></span>Watching</span></div>
          <div class="mock-route">~/code/site → prod:/var/www/site</div>
          <div class="mock-bar"></div><div class="mock-bar short"></div><div class="mock-bar tiny"></div>
        </div>
        <div class="mock-log">
          <div class="muted-line">deploy: Website → prod</div>
          <div>plan: 4 changed, 1 added</div>
          <div class="ok-line">check passed: PHP syntax</div>
          <div class="ok-line">apply completed in 1.0s</div>
          <div class="muted-line">watching for changes…</div>
        </div>
      </div>
    </section>`;
}

function renderDeploymentCard(deployment) {
  const watching = isWatching(deployment);
  return `
    <article class="deployment-card">
      <div class="deployment-top">
        <div>
          <button class="deployment-title" data-action="open-deployment" data-id="${esc(deployment.id)}">${esc(deployment.name)}</button>
          <div class="deployment-route">
            <span>${esc(deployment.local_path)}</span>
            <span class="route-arrow">${icon("arrow", 14)}</span>
            <span class="route-server">${esc(deployment.server_name)}:${esc(deployment.remote_path)}</span>
          </div>
        </div>
        <div class="deployment-badges">
          ${statusPill(deployment)}
          ${watching ? '<span class="pill pill-primary"><span class="dot live"></span>Watching</span>' : ""}
          ${deployment.protected ? '<span class="pill pill-warn">Ask first</span>' : ""}
        </div>
      </div>
      <div class="deployment-meta">${statusText(deployment)}</div>
      <div class="deployment-actions">
        <button class="btn btn-primary btn-sm" data-action="deploy" data-id="${esc(deployment.id)}">${icon("play", 14)} Deploy</button>
        <button class="btn btn-secondary btn-sm" data-action="history" data-id="${esc(deployment.id)}">History</button>
        <button class="btn btn-ghost btn-sm" data-action="edit-deployment" data-id="${esc(deployment.id)}">Edit</button>
        <label class="switch">
          <input type="checkbox" data-action="watch-toggle" data-id="${esc(deployment.id)}" ${watching ? "checked" : ""} />
          <span class="switch-track"></span>
          Auto-deploy
        </label>
      </div>
    </article>`;
}

/* ---------------------------------------------------------------- wizard */

function newWizard() {
  const trusted = state.servers.find((server) => server.host_key_fingerprint);
  const initial = trusted || state.servers[0] || null;
  return {
    step: 1,
    serverMode: initial ? "existing" : "new",
    serverId: initial?.id || "",
    server: {
      name: "", host: "", port: 22, username: "", auth_type: "key_file",
      key_path: "", sudo: "", secret: "", host_key_fingerprint: null,
    },
    serverTest: null,
    serverTrusted: Boolean(initial?.host_key_fingerprint),
    folder: "",
    preview: null,
    previewError: "",
    previewFor: "",
    defaultsApplied: false,
    showFiles: false,
    name: "",
    remotePath: "",
    permission: "keep",
    owner: "",
    group_name: "",
    dirMode: "755",
    fileMode: "644",
    execMode: "755",
    checks: [],
    customChecks: "",
    lineEndings: "lf",
    exclude: [],
    include: [],
    excludeInput: "",
    includeInput: "",
    postCommands: "",
    healthUrl: "",
    healthStatus: "",
    healthCommand: "",
    protected: false,
    deployNow: true,
    startWatching: true,
    advancedOpen: false,
    busy: false,
    error: "",
  };
}

function selectedServer() {
  return state.servers.find((server) => server.id === state.wizard?.serverId) || null;
}

function secretLabel(auth) {
  if (auth === "password") return "Password";
  if (auth === "key_text") return "Private key";
  return "Key passphrase (optional)";
}

function renderWizard() {
  const wizard = state.wizard;
  if (!wizard) return "";
  const steps = ["Server", "Folder", "Destination", "Review"];
  const stepper = steps
    .map((label, index) => {
      const number = index + 1;
      const className = number === wizard.step ? "active" : number < wizard.step ? "done" : "";
      return `${index ? '<span class="step-line"></span>' : ""}<button class="step ${className}" data-action="wizard-step" data-step="${number}" ${number > wizard.step ? "disabled" : ""}><span class="step-circle">${number < wizard.step ? icon("check", 12) : number}</span><span>${label}</span></button>`;
    })
    .join("");

  return `
    <div class="wizard">
      <div class="wizard-head">
        <button class="btn btn-ghost btn-sm wizard-back" data-action="wizard-cancel">${icon("arrowLeft", 16)} Deployments</button>
        <div class="wizard-brand"><span class="brand-mark"><img src="brand.svg" width="20" height="20" alt="" /></span> Unki Sling</div>
      </div>
      <div class="stepper">${stepper}</div>
      ${wizard.error ? `<div class="notice notice-error" style="margin-bottom:18px">${esc(wizard.error)}</div>` : ""}
      <div class="wizard-grid">
        <div class="wizard-main">${wizardStepBody(wizard)}</div>
        <aside class="wizard-rail" id="wizard-summary">${renderWizardSummary(wizard)}</aside>
      </div>
    </div>`;
}

function wizardStepBody(wizard) {
  if (wizard.step === 1) return wizardServerStep(wizard);
  if (wizard.step === 2) return wizardFolderStep(wizard);
  if (wizard.step === 3) return wizardDestinationStep(wizard);
  return wizardReviewStep(wizard);
}

function wizardActions(back, next, nextLabel = "Continue", disabled = false) {
  return `
    <div class="wizard-actions">
      <div>${back ? `<button class="btn btn-ghost" data-action="wizard-back">Back</button>` : ""}</div>
      <div>${next ? `<button class="btn btn-primary" data-action="${next}" ${disabled ? "disabled" : ""}>${nextLabel} ${icon("arrow", 16)}</button>` : ""}</div>
    </div>`;
}

function wizardServerStep(wizard) {
  const existing = wizard.serverMode === "existing";
  return `
    <div class="wizard-panel">
      <h2>Where should this go?</h2>
      <p>Choose a server you already use, or connect a new one.</p>
      <div class="tabs tabs-form" role="tablist" aria-label="How to pick a server">
        <button class="tab ${existing ? "active" : ""}" role="tab" aria-selected="${existing}" data-action="wizard-server-mode" data-mode="existing" ${state.servers.length ? "" : "disabled"}>Use existing</button>
        <button class="tab ${existing ? "" : "active"}" role="tab" aria-selected="${!existing}" data-action="wizard-server-mode" data-mode="new">Add a server</button>
      </div>
      <div class="wizard-fields">
        ${existing ? wizardExistingServer(wizard) : wizardNewServer(wizard)}
      </div>
      ${wizard.serverTest ? wizardTestResult(wizard) : ""}
      ${wizardActions(false, "wizard-next", "Continue", !wizard.serverTrusted)}
    </div>`;
}

function wizardExistingServer(wizard) {
  if (!state.servers.length) return '<div class="notice">No servers yet. Switch to “Add a server”.</div>';
  return `
    <div class="field">
      <label for="wizard-server">Server</label>
      <select id="wizard-server" data-wfield="serverId" data-rerender="true">
        ${state.servers.map((server) => `<option value="${esc(server.id)}" ${server.id === wizard.serverId ? "selected" : ""}>${esc(server.name)} — ${esc(server.username)}@${esc(server.host)}</option>`).join("")}
      </select>
      <span class="hint">${wizard.serverTrusted ? "Host key is already trusted." : "This server still needs its host key trusted."}</span>
    </div>
    <div class="toolbar" style="margin-top:12px">
      <button class="btn btn-secondary btn-sm" data-action="wizard-test">${icon("server", 14)} Test connection</button>
      ${!wizard.serverTrusted && wizard.serverTest ? `<button class="btn btn-primary btn-sm" data-action="wizard-trust">${icon("shield", 14)} Trust and continue</button>` : ""}
    </div>`;
}

function wizardNewServer(wizard) {
  const auth = wizard.server.auth_type || "key_file";
  return `
    <div class="form-grid">
      <div class="field"><label for="w-server-name">Name</label><input id="w-server-name" data-wfield="server.name" value="${esc(wizard.server.name)}" placeholder="Production" /></div>
      <div class="field"><label for="w-server-host">Host</label><input id="w-server-host" data-wfield="server.host" value="${esc(wizard.server.host)}" placeholder="server.example.org" /></div>
      <div class="field"><label for="w-server-user">Username</label><input id="w-server-user" data-wfield="server.username" value="${esc(wizard.server.username)}" placeholder="deploy" /></div>
      <div class="field"><label for="w-server-port">Port</label><input id="w-server-port" type="number" min="1" max="65535" data-wfield="server.port" value="${esc(wizard.server.port)}" /></div>
      <div class="field"><label for="w-server-auth">Authentication</label>
        <select id="w-server-auth" data-wfield="server.auth_type" data-rerender="true">
          <option value="key_file" ${auth === "key_file" ? "selected" : ""}>Key file</option>
          <option value="password" ${auth === "password" ? "selected" : ""}>Password</option>
          <option value="key_text" ${auth === "key_text" ? "selected" : ""}>Pasted key</option>
        </select>
      </div>
      <div class="field" ${auth === "key_file" ? "" : 'style="display:none"'}>
        <label for="w-server-key">Key file path</label>
        <div class="input-row">
          <input id="w-server-key" data-wfield="server.key_path" value="${esc(wizard.server.key_path)}" placeholder="C:\\Users\\you\\.ssh\\id_ed25519" />
          <button class="btn btn-secondary" type="button" data-action="wizard-browse-key">${icon("folder", 15)} Browse</button>
        </div>
      </div>
      <div class="field full">
        <label for="w-server-secret">${secretLabel(auth)}</label>
        <input id="w-server-secret" type="password" autocomplete="new-password" data-wfield="server.secret" value="${esc(wizard.server.secret)}" placeholder="${auth === "key_file" ? "Only if the key is encrypted" : "Required"}" />
        <span class="hint">Stored in the OS keychain, never in the database.</span>
      </div>
      <div class="field full"><label for="w-server-sudo">sudo command (optional)</label><input id="w-server-sudo" data-wfield="server.sudo" value="${esc(wizard.server.sudo)}" placeholder="sudo" /></div>
    </div>
    <div class="toolbar" style="margin-top:12px">
      <button class="btn btn-secondary btn-sm" data-action="wizard-test">${icon("server", 14)} Test connection</button>
      ${!wizard.serverTrusted && wizard.serverTest ? `<button class="btn btn-primary btn-sm" data-action="wizard-trust">${icon("shield", 14)} Trust and continue</button>` : ""}
    </div>`;
}

function wizardTestResult(wizard) {
  const result = wizard.serverTest;
  return `
    <div class="notice ${result.ok ? "" : "notice-warn"}" style="margin-top:18px">
      <div><strong>${result.ok ? "Connected." : "Connected, but prerequisites are missing."}</strong></div>
      <div class="mono" style="margin-top:6px">${esc(result.algorithm)} ${esc(result.fingerprint)}</div>
      ${result.changed && !wizard.serverTrusted ? '<div style="margin-top:6px">This host presented a different key. Verify the new fingerprint out of band, then trust it.</div>' : ""}
      ${result.trusted || wizard.serverTrusted ? '<div style="margin-top:6px">Host key trusted.</div>' : '<div style="margin-top:6px">Verify this fingerprint out of band before trusting it.</div>'}
      ${result.prereqs?.missing?.length ? `<div style="margin-top:6px">Missing tools: ${esc(result.prereqs.missing.join(", "))}</div>` : ""}
    </div>`;
}

function wizardFolderStep(wizard) {
  return `
    <div class="wizard-panel">
      <h2>Which folder?</h2>
      <p>Unki Sling detects git and uses <span class="mono">.gitignore</span> automatically.</p>
      <div class="wizard-fields stack">
        <div class="field">
          <label for="w-folder">Local folder</label>
          <div class="input-row">
            <input id="w-folder" data-wfield="folder" data-preview="true" value="${esc(wizard.folder)}" placeholder="C:\\Projects\\site" />
            <button class="btn btn-secondary" type="button" data-action="wizard-browse">${icon("folder", 16)} Browse</button>
          </div>
        </div>
        <div class="field">
          <label for="w-name">Deployment name</label>
          <input id="w-name" data-wfield="name" value="${esc(wizard.name)}" placeholder="Website" />
          <span class="hint">Only used inside Unki Sling.</span>
        </div>
        ${wizard.previewError ? `<div class="notice notice-error">${esc(wizard.previewError)}</div>` : ""}
        ${wizard.preview ? wizardPreviewPanel(wizard) : `<div class="notice">Choose a folder to see what will be deployed.</div>`}
        <div class="field">
          <label>Only deploy these folders (optional)</label>
          <div class="chips">${wizard.include.map((entry, index) => `<span class="chip">${esc(entry)}<button type="button" data-action="wizard-chip-remove" data-kind="include" data-index="${index}">×</button></span>`).join("")}</div>
          <div class="chip-input" style="margin-top:8px">
            <input data-wfield="includeInput" value="${esc(wizard.includeInput)}" placeholder="src" />
            <button class="btn btn-secondary" type="button" data-action="wizard-chip-add" data-kind="include">Add</button>
          </div>
          <span class="hint">Leave empty to deploy the whole folder.</span>
        </div>
      </div>
      ${wizardActions(true, "wizard-next", "Continue", !wizard.preview)}
    </div>`;
}

function wizardPreviewPanel(wizard) {
  const preview = wizard.preview;
  const git = preview.mode === "git";
  return `
    <div class="detection">
      <span class="detection-icon">${icon(git ? "terminal" : "folder", 16)}</span>
      <div>
        <strong>${git ? "Git repository" : "Folder"}</strong>
        <span>${git ? ".gitignore is respected automatically." : "Common junk is skipped by default."}</span>
        <span>${preview.file_count} file(s) · ${fmtBytes(preview.total_bytes)}</span>
      </div>
    </div>
    ${preview.warnings.length ? `<div class="notice notice-warn" style="margin-top:12px">${preview.warnings.map(esc).join("<br/>")}</div>` : ""}
    <div style="margin-top:12px">
      <button class="btn btn-ghost btn-sm" data-action="wizard-toggle-files">${wizard.showFiles ? "Hide" : "See"} files</button>
    </div>
    ${wizard.showFiles ? `<div class="file-list">${preview.sample.map((path) => esc(path)).join("<br/>")}${preview.file_count > preview.sample.length ? `<br/><span class="muted">…and ${preview.file_count - preview.sample.length} more</span>` : ""}</div>` : ""}`;
}

function wizardDestinationStep(wizard) {
  const permission = wizard.permission;
  return `
    <div class="wizard-panel">
      <h2>Where on the server?</h2>
      <p>This is the folder that will be kept in sync.</p>
      <div class="wizard-fields stack">
        <div class="field"><label for="w-remote">Remote path</label><input id="w-remote" data-wfield="remotePath" value="${esc(wizard.remotePath)}" placeholder="/var/www/my-site" /><span class="hint">Must be an absolute POSIX path. It is created if missing.</span></div>
        <div class="field">
          <span class="field-label">Permissions</span>
          <div class="choice-grid">
            <button class="choice ${permission === "keep" ? "selected" : ""}" data-action="wizard-permission" data-value="keep"><strong>Keep server permissions</strong><span>Recommended. Do not change owner or modes.</span></button>
            <button class="choice ${permission === "web" ? "selected" : ""}" data-action="wizard-permission" data-value="web"><strong>Web server</strong><span>Directories 755, files 644, executables 755.</span></button>
            <button class="choice ${permission === "custom" ? "selected" : ""}" data-action="wizard-permission" data-value="custom"><strong>Custom</strong><span>Set owner, group and modes yourself.</span></button>
          </div>
        </div>
        ${permission === "custom" ? `
          <div class="form-grid">
            <div class="field"><label>Owner</label><input data-wfield="owner" value="${esc(wizard.owner)}" placeholder="www-data" /></div>
            <div class="field"><label>Group</label><input data-wfield="group_name" value="${esc(wizard.group_name)}" placeholder="www-data" /></div>
            <div class="field"><label>Directory mode</label><input data-wfield="dirMode" value="${esc(wizard.dirMode)}" /></div>
            <div class="field"><label>File mode</label><input data-wfield="fileMode" value="${esc(wizard.fileMode)}" /></div>
            <div class="field"><label>Executable mode</label><input data-wfield="execMode" value="${esc(wizard.execMode)}" /></div>
          </div>` : ""}
        <div class="field">
          <span class="field-label">Lint before deploy</span>
          ${wizard.checks.length ? wizard.checks.map((check, index) => `
            <label class="checkline"><input type="checkbox" data-action="wizard-check" data-index="${index}" ${check.enabled ? "checked" : ""} /> <span>${esc(check.name || "Check")}<small class="mono">${esc(check.command)}</small></span></label>`).join("") : '<p class="hint">No language checks detected. You can add one under Advanced.</p>'}
        </div>
        <details class="advanced" ${wizard.advancedOpen ? "open" : ""} data-wizard-advanced>
          <summary>Advanced</summary>
          <div class="advanced-body stack">
            <div class="field"><label>Line endings</label>
              <select data-wfield="lineEndings" data-rerender="true">
                <option value="lf" ${wizard.lineEndings === "lf" ? "selected" : ""}>Unix (convert CRLF to LF)</option>
                <option value="preserve" ${wizard.lineEndings === "preserve" ? "selected" : ""}>Keep exactly as-is</option>
              </select>
            </div>
            <div class="field">
              <label>Never deploy</label>
              <div class="chips">${wizard.exclude.map((entry, index) => `<span class="chip">${esc(entry)}<button type="button" data-action="wizard-chip-remove" data-kind="exclude" data-index="${index}">×</button></span>`).join("")}</div>
              <div class="chip-input" style="margin-top:8px"><input data-wfield="excludeInput" value="${esc(wizard.excludeInput)}" placeholder="*.log" /><button class="btn btn-secondary" type="button" data-action="wizard-chip-add" data-kind="exclude">Add</button></div>
            </div>
            <div class="field"><label>Post-deploy commands (one per line)</label><textarea data-wfield="postCommands">${esc(wizard.postCommands)}</textarea></div>
            <div class="field"><label>Custom check commands (one per line)</label><textarea data-wfield="customChecks">${esc(wizard.customChecks)}</textarea></div>
            <div class="form-grid">
              <div class="field"><label>Health check URL</label><input data-wfield="healthUrl" value="${esc(wizard.healthUrl)}" placeholder="https://example.org/" /></div>
              <div class="field"><label>Expected status</label><input type="number" data-wfield="healthStatus" value="${esc(wizard.healthStatus)}" placeholder="200" /></div>
              <div class="field full"><label>Remote health command</label><input data-wfield="healthCommand" value="${esc(wizard.healthCommand)}" placeholder="test -f {remote_path}/index.php" /></div>
            </div>
            <label class="checkline"><input type="checkbox" data-wfield="protected" data-rerender="true" ${wizard.protected ? "checked" : ""} /> <span>Ask before deploying<small>Requires an extra confirmation every time.</small></span></label>
          </div>
        </details>
      </div>
      ${wizardActions(true, "wizard-next", "Continue", !wizard.remotePath.startsWith("/"))}
    </div>`;
}

function wizardReviewStep(wizard) {
  const server = wizard.serverMode === "existing" ? selectedServer() : wizard.server;
  return `
    <div class="wizard-panel">
      <h2>Ready to deploy</h2>
      <p>Review the setup. You can change any of this later.</p>
      <div class="wizard-fields stack">
        <div class="summary-list">
          ${summaryRow("Deployment", wizard.name || basename(wizard.folder))}
          ${summaryRow("Server", `${server?.username || ""}@${server?.host || ""}`)}
          ${summaryRow("Folder", wizard.folder)}
          ${summaryRow("Remote path", wizard.remotePath)}
          ${summaryRow("Files", `${wizard.preview?.file_count || 0} · ${fmtBytes(wizard.preview?.total_bytes || 0)}`)}
          ${summaryRow("Checks", wizardCheckList(wizard).join(", ") || "None")}
          ${summaryRow("Permissions", wizard.permission === "keep" ? "Keep server permissions" : wizard.permission === "web" ? "Web server 755/644" : "Custom")}
        </div>
        ${wizard.protected ? '<div class="notice notice-warn"><strong>Protected.</strong> You will be asked to confirm the first deploy.</div>' : ""}
        <label class="checkline"><input type="checkbox" data-wfield="deployNow" ${wizard.deployNow ? "checked" : ""} /> <span>Deploy now<small>Run a deploy as soon as the deployment is created.</small></span></label>
        <label class="checkline"><input type="checkbox" data-wfield="startWatching" ${wizard.startWatching && !wizard.protected ? "checked" : ""} ${wizard.protected ? "disabled" : ""} /> <span>Start watching<small>${wizard.protected ? "Protected deployments are deployed manually." : "Deploy automatically when files change."}</small></span></label>
      </div>
      ${wizardActions(true, "wizard-finish", wizard.busy ? "Creating…" : "Finish", wizard.busy)}
    </div>`;
}

function renderWizardSummary(wizard) {
  const server = wizard.serverMode === "existing" ? selectedServer() : wizard.server;
  const rows = [
    ["Server", server ? `${server.username}@${server.host}` : "Not selected"],
    ["Folder", wizard.folder ? basename(wizard.folder) : "Not selected"],
    ["Remote", wizard.remotePath || "Not set"],
    ["Files", wizard.preview ? `${wizard.preview.file_count} · ${fmtBytes(wizard.preview.total_bytes)}` : "—"],
    ["Checks", wizardCheckList(wizard).length || "None"],
  ];
  return `<h3>Summary</h3><div class="summary-list">${rows.map(([label, value]) => summaryRow(label, value)).join("")}</div>`;
}

function summaryRow(label, value) {
  return `<div class="summary-row"><span>${esc(label)}</span><span>${esc(value)}</span></div>`;
}

function wizardCheckList(wizard) {
  const presets = wizard.checks.filter((check) => check.enabled).map((check) => check.name);
  const custom = wizard.customChecks.split("\n").map((line) => line.trim()).filter(Boolean);
  return [...presets, ...custom.map(() => "custom")];
}

async function loadPreview() {
  const wizard = state.wizard;
  if (!wizard?.folder) return;
  wizard.previewError = "";
  try {
    const draft = {
      local_path: wizard.folder,
      source_mode: "auto",
      include: wizard.include,
      exclude: wizard.exclude,
      newline: wizard.lineEndings,
      remote_path: wizard.remotePath || "/tmp/preview",
    };
    const preview = await invoke("preview_sources", { draft });
    const folderChanged = wizard.previewFor !== wizard.folder;
    wizard.preview = preview;
    if (!wizard.name) wizard.name = basename(wizard.folder);
    if (folderChanged) {
      wizard.previewFor = wizard.folder;
      wizard.checks = preview.detected_checks.map((check) => ({ ...check, enabled: true }));
    }
    if (preview.mode === "files" && !wizard.defaultsApplied && wizard.exclude.length === 0) {
      wizard.defaultsApplied = true;
      wizard.exclude = [...COMMON_EXCLUDES];
      return loadPreview();
    }
    render();
  } catch (error) {
    wizard.preview = null;
    wizard.previewError = String(error?.message || error);
    render();
  }
}

function wizardServerInput(wizard) {
  if (wizard.serverMode === "existing") {
    return { kind: "existing", id: wizard.serverId };
  }
  return {
    kind: "new",
    name: wizard.server.name,
    host: wizard.server.host,
    port: Number(wizard.server.port || 22),
    username: wizard.server.username,
    auth_type: wizard.server.auth_type,
    key_path: wizard.server.key_path || null,
    sudo: wizard.server.sudo || null,
    secret: wizard.server.secret || null,
    host_key_fingerprint: wizard.server.host_key_fingerprint || null,
  };
}

async function testWizardServer() {
  const wizard = state.wizard;
  wizard.error = "";
  try {
    const result = await invoke("test_server_draft", { server: wizardServerInput(wizard) });
    wizard.serverTest = result;
    if (result.trusted) wizard.serverTrusted = true;
    render();
    toast(result.ok ? "Connection OK" : "Connected, prerequisites missing", result.ok ? "ok" : "");
  } catch (error) {
    wizard.error = String(error?.message || error);
    render();
    toastError(error);
  }
}

async function trustWizardServer() {
  const wizard = state.wizard;
  if (!wizard?.serverTest) return;
  try {
    if (wizard.serverMode === "existing") {
      await invoke("trust_host_key", { serverId: wizard.serverId, fingerprint: wizard.serverTest.fingerprint });
      await loadAll();
    } else {
      wizard.server.host_key_fingerprint = wizard.serverTest.fingerprint;
    }
    wizard.serverTrusted = true;
    wizard.error = "";
    toast("Host key trusted", "ok");
    render();
  } catch (error) {
    wizard.error = String(error?.message || error);
    render();
    toastError(error);
  }
}

async function finishWizard() {
  const wizard = state.wizard;
  wizard.error = "";
  if (!wizard.serverTrusted) {
    wizard.error = "Trust the server host key before continuing.";
    render();
    return;
  }
  if (!wizard.remotePath.startsWith("/")) {
    wizard.error = "The remote path must be absolute.";
    render();
    return;
  }
  wizard.busy = true;
  render();
  try {
    const permissions = wizard.permission === "keep"
      ? { apply_permissions: false, owner: null, group_name: null, dir_mode: "755", file_mode: "644", exec_mode: "755" }
      : wizard.permission === "web"
        ? { apply_permissions: true, owner: null, group_name: null, dir_mode: "755", file_mode: "644", exec_mode: "755" }
        : { apply_permissions: true, owner: wizard.owner || null, group_name: wizard.group_name || null, dir_mode: wizard.dirMode, file_mode: wizard.fileMode, exec_mode: wizard.execMode };
    const health = wizard.healthUrl || wizard.healthCommand
      ? {
          http_url: wizard.healthUrl || null,
          expected_status: wizard.healthStatus ? Number(wizard.healthStatus) : null,
          timeout_secs: 15,
          remote_command: wizard.healthCommand || null,
        }
      : null;
    const request = {
      server: wizardServerInput(wizard),
      deployment: {
        id: null,
        name: wizard.name || basename(wizard.folder),
        local_path: wizard.folder,
        remote_path: wizard.remotePath,
        source_mode: "auto",
        include: wizard.include,
        exclude: wizard.exclude,
        newline: wizard.lineEndings,
        checks: [
          ...wizard.checks.filter((check) => check.enabled),
          ...wizard.customChecks.split("\n").map((line) => line.trim()).filter(Boolean).map((command) => ({ name: "custom", command, enabled: true })),
        ],
        apply_permissions: permissions.apply_permissions,
        owner: permissions.owner,
        group_name: permissions.group_name,
        dir_mode: permissions.dir_mode,
        file_mode: permissions.file_mode,
        exec_mode: permissions.exec_mode,
        post_commands: wizard.postCommands.split("\n").map((line) => line.trim()).filter(Boolean),
        health,
        protected: wizard.protected,
        watch: wizard.startWatching && !wizard.protected,
      },
    };
    if (wizard.protected && wizard.deployNow) {
      const proceed = await askConfirm({
        title: "Deploy protected deployment?",
        message: `Deploy to ${wizard.remotePath} now? This deployment is marked protected.`,
        confirmLabel: "Deploy",
      });
      if (!proceed) wizard.deployNow = false;
    }
    const summary = await invoke("save_deployment", { request });
    state.wizard = null;
    await loadAll();
    await navigate({ name: "deployment", id: summary.id });
    if (wizard.startWatching && !wizard.protected) {
      await invoke("set_watch", { targetId: summary.id, enabled: true }).catch(toastError);
    }
    if (wizard.deployNow) {
      await startDeployment(summary.id, "apply", true);
    } else {
      toast("Deployment created", "ok");
    }
  } catch (error) {
    wizard.busy = false;
    wizard.error = String(error?.message || error);
    render();
    toastError(error);
  }
}

/* ---------------------------------------------------------------- detail */

async function loadDeployment(id) {
  const same = state.detail?.summary.id === id;
  if (!same) {
    state.detail = null;
    state.detailLoading = true;
    state.detailError = "";
    state.detailPlan = null;
    state.detailPlanLoading = false;
    state.detailPlanFor = null;
    state.detailRuns = [];
    state.detailRevisions = [];
    state.historyLoading = false;
    state.historyFor = null;
    render();
  }
  try {
    state.detail = await invoke("get_deployment", { id });
  } catch (error) {
    state.detailLoading = false;
    state.detailError = String(error?.message || error);
    render();
    throw error;
  }
  state.detailLoading = false;
  render();
  if (state.detailTab === "changes") loadPlan(id);
  if (state.detailTab === "history") loadDetailHistory(id);
}

async function loadPlan(id, force = false) {
  if (!force && state.detailPlanFor === id) return;
  if (state.detailPlanLoading) return;
  if (force) state.detailPlanFor = null;
  state.detailPlanLoading = true;
  render();
  try {
    const plan = await invoke("preview_deployment", { id });
    if (state.route.name === "deployment" && state.route.id === id) {
      state.detailPlan = plan;
      state.detailPlanFor = id;
    }
  } catch {
    if (state.route.name === "deployment" && state.route.id === id) {
      state.detailPlan = null;
      state.detailPlanFor = null;
    }
  } finally {
    state.detailPlanLoading = false;
    render();
  }
}

async function loadDetailHistory(id, force = false) {
  if (!force && state.historyFor === id) return;
  if (state.historyLoading) return;
  if (force) state.historyFor = null;
  state.historyLoading = true;
  render();
  try {
    const [runs, revisions] = await Promise.all([
      invoke("list_runs", { targetId: id, page: 0 }).catch(() => []),
      invoke("list_revisions", { targetId: id }).catch(() => []),
    ]);
    if (state.route.name === "deployment" && state.route.id === id) {
      state.detailRuns = runs;
      state.detailRevisions = revisions;
      state.historyFor = id;
    }
  } finally {
    state.historyLoading = false;
    render();
  }
}

async function refreshDetail() {
  if (!state.detail) return;
  const id = state.detail.summary.id;
  state.detail = await invoke("get_deployment", { id });
  state.detailPlanFor = null;
  state.historyFor = null;
  render();
  if (state.detailTab === "changes") loadPlan(id);
  if (state.detailTab === "history") loadDetailHistory(id);
}

function renderDeployment() {
  const detail = state.detail;
  if (!detail) {
    return state.detailError
      ? `<div class="empty-state"><h2>Could not open deployment</h2><p>${esc(state.detailError)}</p><div class="empty-actions"><button class="btn btn-secondary" data-nav="deployments">Back to deployments</button></div></div>`
      : '<div class="loading-state"><span class="spinner"></span> Loading deployment…</div>';
  }
  const summary = detail.summary;
  const watching = isWatching(summary);
  return `
    <div class="detail-head">
      <div class="detail-head-main">
        <span class="eyebrow">Deployment</span>
        <div class="detail-title-row">
          <h1>${esc(summary.name)}</h1>
          ${statusPill(summary)}
          ${summary.protected ? '<span class="pill pill-warn">Ask first</span>' : ""}
        </div>
        <div class="detail-route">
          <span>${esc(summary.local_path)}</span>
          <span class="route-arrow">${icon("arrow", 14)}</span>
          <span>${esc(summary.server_name)}:${esc(summary.remote_path)}</span>
        </div>
        <div class="detail-meta">${statusText(summary)}</div>
      </div>
      <div class="detail-actions">
        ${state.detailTab === "changes"
          ? '<span class="detail-hint">Deploy controls are below the change list.</span>'
          : '<button class="link-button detail-hint" data-action="detail-tab" data-tab="changes">Open Changes to deploy</button>'}
        <label class="switch">
          <input type="checkbox" data-action="watch-toggle" data-id="${esc(summary.id)}" ${watching ? "checked" : ""} />
          <span class="switch-track"></span>
          Auto-deploy
        </label>
        <button class="btn btn-secondary" data-action="verify" data-id="${esc(summary.id)}" ${state.running ? "disabled" : ""}>Check server</button>
      </div>
    </div>
    <div class="tabs">
      <button class="tab ${state.detailTab === "changes" ? "active" : ""}" data-action="detail-tab" data-tab="changes">Changes</button>
      <button class="tab ${state.detailTab === "history" ? "active" : ""}" data-action="detail-tab" data-tab="history">History</button>
      <button class="tab ${state.detailTab === "settings" ? "active" : ""}" data-action="detail-tab" data-tab="settings">Settings</button>
    </div>
    ${state.detailTab === "changes" ? renderChangesTab() : state.detailTab === "history" ? renderHistoryTab() : renderDeploymentSettings()}`;
}

function renderChangesTab() {
  const plan = state.detailPlan;
  const loading = state.detailPlanLoading;
  return `
    <div class="stat-row">
      <div class="stat"><div class="stat-value">${plan ? plan.added.length : "—"}</div><div class="stat-label">Added</div></div>
      <div class="stat"><div class="stat-value">${plan ? plan.changed.length : "—"}</div><div class="stat-label">Changed</div></div>
      <div class="stat"><div class="stat-value">${plan ? plan.deleted.length : "—"}</div><div class="stat-label">Deleted</div></div>
      <div class="stat"><div class="stat-value">${plan ? fmtBytes(plan.total_bytes) : "—"}</div><div class="stat-label">Upload</div></div>
    </div>
    <div class="detail-grid">
      <div>
        <div class="panel">
          <div class="panel-head"><h2>What will change</h2><button class="btn btn-ghost btn-sm" data-action="refresh-plan" ${loading ? "disabled" : ""}>${icon("refresh", 14)} Refresh</button></div>
          ${loading ? '<div class="loading-inline"><span class="spinner"></span> Checking what will change…</div>' : planTable(plan)}
          ${!loading && plan?.warnings?.length ? renderPlanWarnings(plan.warnings) : ""}
        </div>
        <div class="panel">
          <div class="panel-head"><h2>Run log</h2><span class="mono muted">${state.runId ? esc(state.runId.slice(0, 8)) : "no run"}</span></div>
          <div id="detail-log" class="log">${state.logs.map(logLine).join("")}</div>
          <div class="toolbar" style="margin-top:12px">
            <button class="btn btn-secondary btn-sm" data-action="deploy-mode" data-mode="dry" ${state.running ? "disabled" : ""}>Dry run</button>
            <button class="btn btn-primary btn-sm" data-action="deploy-mode" data-mode="apply" ${state.running ? "disabled" : ""}>${icon("play", 14)} Deploy</button>
            ${state.running ? '<button class="btn btn-danger btn-sm" data-action="cancel">Cancel</button>' : ""}
            <span class="spacer"></span>
            <span class="caption">${state.runStatus ? esc(state.runStatus) : "idle"}</span>
          </div>
        </div>
      </div>
      <div>
        <div class="panel">
          <h2>Server</h2>
          <div class="summary-list" style="margin-top:14px">
            ${summaryRow("Name", state.detail.summary.server_name)}
            ${summaryRow("Host", state.detail.summary.server_host)}
            ${summaryRow("User", state.detail.summary.server_username)}
            ${summaryRow("Remote path", state.detail.summary.remote_path)}
          </div>
        </div>
        <div class="panel">
          <h2>Deployment</h2>
          <div class="summary-list" style="margin-top:14px">
            ${summaryRow("Source", SOURCE_LABELS[state.detail.summary.source_mode] || state.detail.summary.source_mode)}
            ${summaryRow("Checks", state.detail.target.checks.length || "None")}
            ${summaryRow("Permissions", state.detail.target.apply_permissions ? "Managed" : "Keep as-is")}
            ${summaryRow("Protected", state.detail.target.protected ? "Yes" : "No")}
          </div>
        </div>
      </div>
    </div>`;
}

function renderPlanWarnings(warnings) {
  return `<div class="notice notice-warn" style="margin-top:14px">${warnings
    .map((warning) => {
      const needsOwner = /owner or group/i.test(warning);
      return `<div class="warning-row"><span>${esc(warning)}</span>${needsOwner ? '<button class="btn btn-secondary btn-sm" data-action="fix-permissions">Add owner / group</button>' : ""}</div>`;
    })
    .join("")}</div>`;
}

function planTable(plan) {  if (!plan) return '<div class="notice">Preview unavailable. Check the connection and try again.</div>';
  const rows = [
    ...plan.added.map((file) => ["+", "added", file.rel_path, file.size]),
    ...plan.changed.map((file) => ["~", "changed", file.rel_path, file.size]),
    ...plan.deleted.map((path) => ["−", "deleted", path, 0]),
  ];
  if (!rows.length) return '<div class="notice">No changes. The server matches this folder.</div>';
  const limit = 12;
  const expanded = state.planExpanded;
  const visible = expanded ? rows : rows.slice(0, limit);
  const footer = rows.length > limit
    ? `<div class="plan-foot"><span class="caption">Showing ${visible.length} of ${rows.length} changes</span><button class="btn btn-ghost btn-sm" data-action="toggle-plan">${expanded ? "Show less" : `Show all ${rows.length}`}</button></div>`
    : "";
  return `<div class="table-wrap"><table>
    <thead><tr><th></th><th>Path</th><th>Change</th><th>Size</th></tr></thead>
    <tbody>${visible.map(([sign, kind, path, size]) => `<tr>
      <td class="change-sign change-${kind}">${sign}</td>
      <td class="mono">${esc(path)}</td>
      <td><span class="pill ${kind === "added" ? "pill-ok" : kind === "changed" ? "pill-warn" : "pill-bad"}">${kind}</span></td>
      <td class="mono muted">${size ? fmtBytes(size) : ""}</td>
    </tr>`).join("")}</tbody>
  </table></div>${footer}`;
}

function renderHistoryTab() {
  if (state.historyLoading) {
    return '<div class="loading-inline"><span class="spinner"></span> Loading runs and revisions…</div>';
  }
  const shown = state.historyExpanded ? state.detailRuns : state.detailRuns.slice(0, ACTIVITY_LIMIT);
  const runs = state.detailRuns.length
    ? `<div class="table-wrap"><table>
        <thead><tr><th>Started</th><th>Kind</th><th>Status</th><th>Changes</th></tr></thead>
        <tbody>${shown.map((run) => `<tr class="clickable" data-action="activity-run" data-id="${esc(run.id)}">
          <td>${esc(fmtDate(run.started_at))}</td><td>${esc(run.kind)}</td><td>${runPill(run.status)}</td>
          <td class="mono muted">+${run.added} ~${run.changed} −${run.deleted}</td>
        </tr>`).join("")}</tbody></table></div>
        ${state.detailRuns.length > ACTIVITY_LIMIT ? `<div style="margin-top:12px"><button class="btn btn-ghost btn-sm" data-action="history-more">${state.historyExpanded ? "Show less" : `Show all ${state.detailRuns.length}`}</button></div>` : ""}`
    : '<div class="notice">No runs yet.</div>';

  const revisions = state.detailRevisions.length
    ? `<div class="panel"><div class="panel-head"><h2>Deploy an older revision</h2></div>
        <div class="toolbar"><select id="revision-select" class="input">${state.detailRevisions.map((revision) => `<option value="${esc(revision.sha)}">${esc(revision.short)} · ${esc(revision.subject)} · ${esc(fmtDate(revision.date))}</option>`).join("")}</select>
        <button class="btn btn-primary btn-sm" data-action="deploy-revision">Deploy revision</button></div>
        <p class="caption">Builds from git without touching your working folder.</p></div>`
    : "";

  return `<div class="history-runs">${runs}</div>
    ${state.detailRun ? `<div class="panel"><div class="panel-head"><h2>Run ${esc(state.detailRun.run.id.slice(0, 8))}</h2><button class="btn btn-ghost btn-sm" data-action="close-run">Close</button></div><pre class="log" style="height:260px">${esc(state.detailRun.log_tail || "No log recorded.")}</pre></div>` : ""}
    ${revisions}`;
}

function renderDeploymentSettings() {
  const detail = state.detail;
  const target = detail.target;
  const project = detail.project;
  const checks = target.checks;
  return `
    <form data-form="deployment-settings">
      <div class="panel">
        <div class="panel-head"><h2>Deployment</h2></div>
        <div class="form-grid">
          <div class="field"><label>Name</label><input name="name" required value="${esc(target.name)}" /></div>
          <div class="field"><label>Remote path</label><input name="remote_path" required value="${esc(target.remote_path)}" /></div>
          <div class="field full"><label>Local folder</label><input name="local_path" required value="${esc(project.local_path)}" /></div>
          <div class="field"><label>Line endings</label><select name="newline"><option value="lf" ${project.newline === "lf" ? "selected" : ""}>Unix (convert CRLF to LF)</option><option value="preserve" ${project.newline === "preserve" ? "selected" : ""}>Keep exactly as-is</option></select></div>
          <label class="checkline" style="margin-top:26px"><input type="checkbox" name="protected" ${target.protected ? "checked" : ""} /> Ask before deploying</label>
          <label class="checkline full"><input type="checkbox" name="watch" ${target.watch ? "checked" : ""} /> Auto-deploy on save</label>
        </div>
      </div>
      <div class="panel">
        <div class="panel-head"><h2>Files</h2></div>
        <div class="form-grid">
          <div class="field"><label>Only deploy these folders (one per line)</label><textarea name="include">${esc(project.include.join("\n"))}</textarea></div>
          <div class="field"><label>Never deploy (one per line)</label><textarea name="exclude">${esc(project.exclude.join("\n"))}</textarea></div>
        </div>
        <p class="caption" style="margin-top:8px">In a git repository, .gitignore is respected automatically. Add rules here only for extra exclusions.</p>
      </div>
      <div class="panel">
        <div class="panel-head"><h2>Lint checks</h2></div>
        ${PRESET_CHECKS.map((preset) => `<label class="checkline"><input type="checkbox" name="check" value="${preset.id}" ${hasPreset(checks, preset.command) ? "checked" : ""} /> <span>${preset.label}<small class="mono">${esc(preset.command)}</small></span></label>`).join("")}
        <div class="field" style="margin-top:14px"><label>Custom check commands (one per line)</label><textarea name="custom_checks">${esc(checks.filter((check) => !PRESET_CHECKS.some((preset) => preset.command === check.command)).map((check) => check.command).join("\n"))}</textarea></div>
      </div>
      <div class="panel">
        <div class="panel-head"><h2>Permissions</h2></div>
        <label class="checkline"><input type="checkbox" name="apply_permissions" ${target.apply_permissions ? "checked" : ""} /> <span>Manage ownership and modes</span></label>
        <div class="form-grid" style="margin-top:14px">
          <div class="field"><label>Owner</label><input name="owner" value="${esc(target.owner || "")}" /></div>
          <div class="field"><label>Group</label><input name="group_name" value="${esc(target.group_name || "")}" /></div>
          <div class="field"><label>Directory mode</label><input name="dir_mode" value="${esc(target.dir_mode)}" /></div>
          <div class="field"><label>File mode</label><input name="file_mode" value="${esc(target.file_mode)}" /></div>
          <div class="field"><label>Executable mode</label><input name="exec_mode" value="${esc(target.exec_mode)}" /></div>
        </div>
      </div>
      <div class="panel">
        <div class="panel-head"><h2>After deploy</h2></div>
        <div class="field"><label>Post-deploy commands (one per line)</label><textarea name="post_commands">${esc(target.post_commands.join("\n"))}</textarea></div>
        <div class="form-grid" style="margin-top:14px">
          <div class="field"><label>Health check URL</label><input name="health_url" value="${esc(target.health?.http_url || "")}" /></div>
          <div class="field"><label>Expected status</label><input name="health_status" type="number" value="${esc(target.health?.expected_status || "")}" /></div>
          <div class="field full"><label>Remote health command</label><input name="health_command" value="${esc(target.health?.remote_command || "")}" /></div>
        </div>
      </div>
      <div class="panel">
        <div class="panel-head"><h2>Reset &amp; repush</h2></div>
        <p class="caption">Deletes every file this deployment tracks on the server, forgets the deploy manifest, then uploads the whole folder again. A snapshot is taken first when snapshots are enabled.</p>
        <div class="toolbar" style="margin-top:12px">
          <button class="btn btn-secondary" type="button" data-action="reset-deployment" ${state.running ? "disabled" : ""}>${icon("refresh", 15)} Reset &amp; repush</button>
        </div>
      </div>
      <div class="toolbar settings-actions">
        <button class="btn btn-primary" type="submit">Save changes</button>
        <span class="spacer"></span>
        <button class="btn btn-danger" type="button" data-action="delete-deployment">${icon("trash", 15)} Delete deployment</button>
      </div>
    </form>`;
}

/* ---------------------------------------------------------------- servers */

function renderServers() {
  const cards = state.servers.length
    ? state.servers.map(renderServerCard).join("")
    : '<div class="empty-state"><h2>No servers yet</h2><p>Add a server to use it in a deployment, or create one directly inside the deployment wizard.</p><div class="empty-actions"><button class="btn btn-primary" data-action="add-server">Add server</button></div></div>';
  return `${state.serverForm ? renderServerForm(state.serverForm) : ""}${state.serverTestError ? `<div class="notice notice-error" style="margin-bottom:14px">${esc(state.serverTestError)}</div>` : ""}${state.serverTest ? renderServerTest() : ""}<div class="list">${cards}</div>`;
}

function renderServerCard(server) {
  return `
    <div class="server-card">
      <div class="server-main">
        <div class="server-name">${esc(server.name)} ${server.username === "root" ? '<span class="pill pill-warn">root</span>' : ""}</div>
        <div class="server-address">${esc(server.username)}@${esc(server.host)}:${server.port}</div>
        <div style="margin-top:8px">${server.host_key_fingerprint ? '<span class="pill pill-ok">Trusted</span>' : '<span class="pill pill-warn">Host key not trusted</span>'}</div>
      </div>
      <div class="server-actions">
        <button class="btn btn-secondary btn-sm" data-action="test-server" data-id="${esc(server.id)}">Test</button>
        <button class="btn btn-ghost btn-sm" data-action="edit-server" data-id="${esc(server.id)}">Edit</button>
        <button class="btn btn-ghost btn-icon" data-action="delete-server" data-id="${esc(server.id)}" title="Delete">${icon("trash", 16)}</button>
      </div>
    </div>`;
}

function renderServerForm(existing) {
  const server = existing.id ? state.servers.find((item) => item.id === existing.id) : null;
  const data = server || {
    name: "", host: "", port: 22, username: "", auth_type: existing.auth_type || "key_file",
    key_path: existing.key_path || "", sudo: "",
  };
  const auth = data.auth_type || "key_file";
  const secretValue = existing.secret || "";
  return `
    <div class="modal-backdrop">
      <div class="modal" role="dialog" aria-modal="true" aria-label="${server ? "Edit server" : "Add server"}">
        <div class="panel-head"><h2>${server ? "Edit server" : "Add server"}</h2><button class="btn btn-ghost btn-sm" data-action="close-server-form">Close</button></div>
        <form data-form="server">
          <input type="hidden" name="id" value="${esc(server?.id || "")}" />
          <div class="form-grid">
            <div class="field"><label>Name</label><input name="name" required value="${esc(data.name)}" /></div>
            <div class="field"><label>Host</label><input name="host" required value="${esc(data.host)}" /></div>
            <div class="field"><label>Username</label><input name="username" required value="${esc(data.username)}" /></div>
            <div class="field"><label>Port</label><input name="port" type="number" value="${esc(data.port)}" /></div>
            <div class="field"><label>Authentication</label><select name="auth_type">${Object.entries(AUTH_LABELS).map(([value, label]) => `<option value="${value}" ${auth === value ? "selected" : ""}>${label}</option>`).join("")}</select></div>
            <div class="field" id="server-key-field" ${auth === "key_file" ? "" : 'style="display:none"'}>
              <label>Key file path</label>
              <div class="input-row">
                <input name="key_path" value="${esc(data.key_path || "")}" />
                <button class="btn btn-secondary" type="button" data-action="browse-server-key">${icon("folder", 15)} Browse</button>
              </div>
            </div>
            <div class="field full">
              <label id="server-secret-label">${secretLabel(auth)} ${server ? "(leave blank to keep)" : ""}</label>
              <input id="server-secret-input" name="secret" type="password" autocomplete="new-password" value="${esc(secretValue)}" placeholder="${auth === "key_file" ? "Only if the key is encrypted" : "Required"}" />
            </div>
            <div class="field full"><label>sudo command</label><input name="sudo" value="${esc(data.sudo || "")}" /></div>
          </div>
          <div class="toolbar" style="margin-top:20px"><button class="btn btn-primary" type="submit">Save server</button></div>
        </form>
      </div>
    </div>`;
}

function renderServerTest() {
  const { server, result } = state.serverTest;
  return `
    <div class="panel" style="margin-bottom:18px">
      <div class="panel-head"><h2>Connection test</h2><button class="btn btn-ghost btn-sm" data-action="close-server-test">Close</button></div>
      <p class="mono muted">${esc(result.algorithm)} ${esc(result.fingerprint)}</p>
      ${result.changed ? '<p class="notice notice-warn" style="margin-top:10px">This host presented a different key. Verify the new fingerprint out of band, then trust it.</p>' : ""}
      <p style="margin-top:8px"><span class="pill ${result.ok ? "pill-ok" : "pill-warn"}">${result.ok ? "Prerequisites OK" : "Prerequisites missing"}</span></p>
      <pre class="log" style="height:150px;margin-top:12px">${esc(result.details || "")}</pre>
      ${!result.trusted ? `<div class="toolbar" style="margin-top:12px"><button class="btn btn-primary btn-sm" data-action="trust-server" data-id="${esc(server.id)}" data-fingerprint="${esc(result.fingerprint)}">${icon("shield", 14)} Trust this host key</button></div>` : ""}
    </div>`;
}

/* ---------------------------------------------------------------- activity */

async function loadActivity() {
  state.activity.runs = await invoke("list_runs", { targetId: state.activity.filter || null, page: 0 });
}

function renderActivity() {
  const runs = state.activity.runs.length
    ? `<div class="table-wrap"><table>
        <thead><tr><th>Started</th><th>Deployment</th><th>Kind</th><th>Status</th><th>Changes</th></tr></thead>
        <tbody>${(state.activity.showAll ? state.activity.runs : state.activity.runs.slice(0, ACTIVITY_LIMIT)).map((run) => {
          const deployment = state.deployments.find((item) => item.id === run.target_id);
          return `<tr class="clickable" data-action="activity-run" data-id="${esc(run.id)}">
            <td>${esc(fmtDate(run.started_at))}</td>
            <td>${esc(deployment?.name || run.target_id.slice(0, 8))}</td>
            <td>${esc(run.kind)}</td>
            <td>${runPill(run.status)}</td>
            <td class="mono muted">+${run.added} ~${run.changed} −${run.deleted}</td>
          </tr>`;
        }).join("")}</tbody></table></div>
        ${state.activity.runs.length > ACTIVITY_LIMIT ? `<div style="margin-top:12px"><button class="btn btn-ghost btn-sm" data-action="activity-more">${state.activity.showAll ? "Show less" : `Show all ${state.activity.runs.length}`}</button></div>` : ""}`
    : '<div class="notice">No runs yet.</div>';
  return `
    <div class="toolbar">
      <div class="field" style="min-width:240px"><label>Deployment</label><select id="activity-filter" class="input"><option value="">All deployments</option>${state.deployments.map((deployment) => `<option value="${esc(deployment.id)}" ${state.activity.filter === deployment.id ? "selected" : ""}>${esc(deployment.name)}</option>`).join("")}</select></div>
    </div>
    ${runs}
    ${state.activity.run ? `<div class="panel" style="margin-top:18px"><div class="panel-head"><h2>Run log</h2><button class="btn btn-ghost btn-sm" data-action="close-activity-run">Close</button></div><pre class="log" style="height:300px">${esc(state.activity.run.log_tail || "No log recorded.")}</pre></div>` : ""}`;
}

/* ---------------------------------------------------------------- settings */

function renderSettings() {
  const settings = state.settings || {};
  const paths = state.paths || {};
  return `
    <div class="settings-stack">
    ${state.vault?.exists && state.vault.locked ? `<div class="panel" style="margin-bottom:16px"><div class="panel-head"><h2>Secret vault locked</h2></div><p class="caption">Enter the vault passphrase to unlock secrets for this session.</p><form data-form="vault" class="toolbar" style="margin-top:12px"><input name="passphrase" type="password" class="input" style="max-width:320px" required /><button class="btn btn-primary" type="submit">Unlock</button></form></div>` : ""}
    <form data-form="settings">
      <div class="panel"><div class="panel-head"><h2>Deployments</h2></div><div class="form-grid">
        <div class="field"><label>Max concurrent runs</label><input name="max_concurrent_runs" type="number" min="1" value="${esc(settings.max_concurrent_runs || 1)}" /></div>
        <div class="field"><label>Log retention (days)</label><input name="log_retention_days" type="number" min="1" value="${esc(settings.log_retention_days || 14)}" /></div>
        <div class="field"><label>Remote staging base</label><input name="remote_stage_base" value="${esc(settings.remote_stage_base || "/tmp")}" /></div>
        <div class="field"><label>Snapshot folder</label><input name="snapshot_path" value="${esc(settings.snapshot_path || "")}" /></div>
        <div class="field"><label>Snapshot retention</label><input name="snapshot_retention" type="number" min="1" value="${esc(settings.snapshot_retention || 3)}" /></div>
        <div class="field"><label>&nbsp;</label><label class="checkline"><input type="checkbox" name="snapshots_enabled" ${settings.snapshots_enabled ? "checked" : ""} /> Snapshot before apply</label><label class="checkline"><input type="checkbox" name="autostart" ${settings.autostart ? "checked" : ""} /> Start with the operating system</label></div>
      </div><div class="toolbar" style="margin-top:16px"><button class="btn btn-primary" type="submit">Save settings</button></div></div>
    </form>
    <div class="panel"><div class="panel-head"><h2>Appearance</h2></div>
      <div class="field" style="max-width:280px">
        <label for="theme-select">Theme</label>
        <select id="theme-select" class="input">
          <option value="dark" ${currentTheme() === "dark" ? "selected" : ""}>Dark</option>
          <option value="light" ${currentTheme() === "light" ? "selected" : ""}>Light</option>
        </select>
        <span class="hint">Dark is the default. The choice is saved on this device.</span>
      </div>
    </div>
    <div class="panel"><div class="panel-head"><h2>Watching</h2></div><p class="caption">${state.watch.paused ? "Watching is paused." : "Watching is active for enabled deployments."}</p><div class="toolbar" style="margin-top:12px"><button class="btn btn-secondary" data-action="toggle-pause-watch">${state.watch.paused ? "Resume watching" : "Pause all watching"}</button></div></div>
    <div class="panel"><div class="panel-head"><h2>Local data</h2></div><p class="mono muted">Config: ${esc(paths.config_dir || "")}</p><p class="mono muted">Database: ${esc(paths.database || "")}</p><p class="mono muted">Logs: ${esc(paths.logs_dir || "")}</p><div class="toolbar" style="margin-top:12px"><button class="btn btn-secondary" data-action="open-logs">Open logs</button><button class="btn btn-danger" data-action="quit">Quit Unki Sling</button></div></div>
    </div>`;
}

/* ---------------------------------------------------------------- actions */

async function startDeployment(id, mode, allowProtected = false) {
  const deployment = deploymentById(id) || state.detail?.summary;
  if (!deployment) return;
  if (mode === "apply" && deployment.protected && !allowProtected) {
    const proceed = await askConfirm({
      title: "Deploy protected deployment?",
      message: `${deployment.name} is marked protected. Deploy to ${deployment.remote_path}?`,
      confirmLabel: "Deploy",
    });
    if (!proceed) return;
    allowProtected = true;
  }
  state.logs = [];
  state.running = true;
  state.runId = null;
  state.runStatus = "running";
  state.followId = id;
  if (state.route.name !== "deployment" || state.route.id !== id) {
    await navigate({ name: "deployment", id });
  } else {
    render();
  }
  try {
    state.runId = await invoke("start_deploy", {
      targetId: id,
      mode,
      force: false,
      allowProtected,
    });
    render();
  } catch (error) {
    state.running = false;
    state.runStatus = null;
    toastError(error);
    render();
  }
}

function setWatchLocal(id, watching) {
  const item = state.watch.items.find((entry) => entry.target_id === id);
  if (item) {
    item.watching = watching;
  } else {
    state.watch.items.push({ target_id: id, name: deploymentById(id)?.name || "", watching });
  }
  const deployment = deploymentById(id);
  if (deployment) deployment.watch = watching;
  if (state.detail?.summary.id === id) {
    state.detail.summary.watch = watching;
    state.detail.target.watch = watching;
  }
  updateWatchFooter();
}

async function toggleWatch(deployment, enabled) {
  if (!deployment) return;
  if (watchBusy.has(deployment.id)) {
    render();
    return;
  }
  if (enabled && deployment.protected) {
    toast("Protected deployments cannot be watched. Deploy them manually.", "error");
    render();
    return;
  }

  const id = deployment.id;
  watchBusy.add(id);
  setWatchLocal(id, enabled);
  render();

  try {
    await invoke("set_watch", { targetId: id, enabled });
    toast(enabled ? "Watching for changes" : "Watching stopped", "ok");
    refreshDeployments().then(() => render()).catch(() => {});
  } catch (error) {
    setWatchLocal(id, !enabled);
    render();
    toastError(error);
  } finally {
    watchBusy.delete(id);
  }
}

async function verifyDeployment(id) {
  state.logs = [];
  state.running = true;
  state.runId = null;
  state.runStatus = "running";
  state.followId = id;
  render();
  try {
    state.runId = await invoke("verify_target", { targetId: id });
    render();
  } catch (error) {
    state.running = false;
    state.runStatus = null;
    render();
    toastError(error);
  }
}

async function handleAction(element) {
  const action = element.dataset.action;
  const id = element.dataset.id;
  switch (action) {
    case "new-deployment":
      state.wizard = newWizard();
      state.route = { name: "wizard" };
      render();
      return;
    case "add-server":
      state.serverForm = {};
      state.route = { name: "servers" };
      render();
      return;
    case "open-deployment":
      await navigate({ name: "deployment", id });
      return;
    case "deploy":
      await startDeployment(id, "apply");
      return;
    case "deploy-mode":
      await startDeployment(state.detail.summary.id, element.dataset.mode, false);
      return;
    case "history":
      state.detailTab = "history";
      await navigate({ name: "deployment", id, tab: "history" });
      return;
    case "edit-deployment":
      await navigate({ name: "deployment", id, tab: "settings" });
      return;
    case "watch-toggle":
      await toggleWatch(deploymentById(id) || state.detail?.summary, element.checked);
      return;
    case "verify":
      await verifyDeployment(id);
      return;
    case "detail-tab": {
      const tab = element.dataset.tab;
      state.detailTab = tab;
      render();
      const id = state.detail?.summary.id;
      if (id && tab === "changes") loadPlan(id);
      if (id && tab === "history") loadDetailHistory(id);
      return;
    }
    case "refresh-plan": {
      const id = state.detail?.summary.id;
      if (id) await loadPlan(id, true);
      return;
    }
    case "toggle-plan":
      state.planExpanded = !state.planExpanded;
      render();
      return;
    case "fix-permissions":
      state.detailTab = "settings";
      render();
      requestAnimationFrame(() => {
        const input = document.querySelector('form[data-form="deployment-settings"] input[name="owner"]');
        if (input) {
          input.scrollIntoView({ block: "center", behavior: "smooth" });
          input.focus();
        }
      });
      return;
    case "delete-deployment": {
      const summary = state.detail?.summary;
      if (!summary) return;
      const proceed = await askConfirm({
        title: "Delete deployment?",
        message: `Delete ${summary.name}? Server files are left alone.`,
        confirmLabel: "Delete deployment",
        danger: true,
      });
      if (!proceed) return;
      await invoke("delete_deployment", { id: summary.id });
      state.detail = null;
      await loadAll();
      await navigate({ name: "deployments" });
      toast("Deployment deleted", "ok");
      return;
    }
    case "reset-deployment": {
      const summary = state.detail?.summary;
      if (!summary) return;
      const proceed = await askConfirm({
        title: "Reset manifest and repush?",
        message: `Delete the files ${summary.name} tracks on ${summary.remote_path}, forget the deploy manifest, and upload everything again?`,
        confirmLabel: "Reset and repush",
        danger: true,
      });
      if (!proceed) return;
      try {
        const result = await invoke("reset_deployment", { targetId: summary.id, purgeRemote: true });
        toast(result.removed ? `Removed ${result.removed} tracked file(s); repushing` : "Manifest cleared; repushing", "ok");
        state.detailTab = "changes";
        await startDeployment(summary.id, "apply");
      } catch (error) {
        toastError(error);
      }
      return;
    }
    case "cancel":
      if (state.runId) {
        const cancelled = await invoke("cancel_run", { runId: state.runId });
        toast(cancelled ? "Cancelling…" : "Run is no longer active");
      }
      return;
    case "deploy-revision": {
      const sha = $("#revision-select")?.value;
      const summary = state.detail?.summary;
      if (!sha || !summary) return;
      if (summary.protected) {
        const proceed = await askConfirm({
          title: "Deploy protected revision?",
          message: `${summary.name} is protected. Deploy revision ${sha.slice(0, 8)}?`,
          confirmLabel: "Deploy revision",
        });
        if (!proceed) return;
      }
      state.logs = [];
      state.running = true;
      state.runStatus = "running";
      state.detailTab = "changes";
      try {
        state.runId = await invoke("deploy_revision", { targetId: summary.id, sha, allowProtected: true });
        render();
      } catch (error) {
        state.running = false;
        state.runStatus = null;
        render();
        toastError(error);
      }
      return;
    }
    case "refresh-activity":
      await loadActivity();
      render();
      return;
    case "activity-more":
      state.activity.showAll = !state.activity.showAll;
      render();
      return;
    case "history-more":
      state.historyExpanded = !state.historyExpanded;
      render();
      return;
    case "activity-run": {
      const run = await invoke("get_run", { runId: id });
      if (state.route.name === "deployment") {
        state.detailRun = run;
      } else {
        state.activity.run = run;
      }
      render();
      return;
    }
    case "close-activity-run":
      state.activity.run = null;
      render();
      return;
    case "close-run":
      state.detailRun = null;
      render();
      return;
    case "toggle-pause-watch": {
      const paused = await invoke("set_watching_paused", { paused: !state.watch.paused });
      state.watch.paused = paused;
      updateWatchFooter();
      render();
      return;
    }
    case "open-logs":
      await invoke("open_logs_dir");
      return;
    case "quit":
      await invoke("quit_app");
      return;
    case "wizard-cancel": {
      const proceed = await askConfirm({
        title: "Discard deployment setup?",
        message: "The server, folder and destination details entered so far will be lost.",
        confirmLabel: "Discard setup",
        danger: true,
      });
      if (proceed) {
        state.wizard = null;
        await navigate({ name: "deployments" });
      }
      return;
    }
    case "wizard-server-mode":
      state.wizard.serverMode = element.dataset.mode;
      state.wizard.serverTest = null;
      state.wizard.serverTrusted = state.wizard.serverMode === "existing" ? Boolean(selectedServer()?.host_key_fingerprint) : false;
      render();
      return;
    case "wizard-test":
      await testWizardServer();
      return;
    case "wizard-trust":
      await trustWizardServer();
      return;
    case "wizard-back":
      state.wizard.step = Math.max(1, state.wizard.step - 1);
      render();
      return;
    case "wizard-step": {
      const step = Number(element.dataset.step);
      if (Number.isFinite(step) && step < state.wizard.step) {
        state.wizard.step = step;
        render();
      }
      return;
    }
    case "wizard-next":
      await wizardNext();
      return;
    case "wizard-finish":
      await finishWizard();
      return;
    case "wizard-browse":
      if (!openDialog) return;
      {
        const selected = await openDialog({ directory: true, multiple: false, title: "Select project folder" });
        if (selected && !Array.isArray(selected)) {
          state.wizard.folder = selected;
          state.wizard.name = basename(selected);
          await loadPreview();
        }
      }
      return;
    case "wizard-toggle-files":
      state.wizard.showFiles = !state.wizard.showFiles;
      render();
      return;
    case "wizard-permission":
      state.wizard.permission = element.dataset.value;
      render();
      return;
    case "wizard-browse-key": {
      if (!openDialog) return;
      const selected = await openDialog({ multiple: false, directory: false, title: "Choose SSH private key" });
      if (selected && !Array.isArray(selected)) {
        state.wizard.server.key_path = selected;
        const input = $("#w-server-key");
        if (input) input.value = selected;
      }
      return;
    }
    case "wizard-chip-add": {
      const kind = element.dataset.kind;
      const input = state.wizard[kind === "include" ? "includeInput" : "excludeInput"].trim();
      if (!input) return;
      if (!state.wizard[kind].includes(input)) state.wizard[kind].push(input);
      state.wizard[kind === "include" ? "includeInput" : "excludeInput"] = "";
      await loadPreview();
      return;
    }
    case "wizard-chip-remove": {
      const kind = element.dataset.kind;
      state.wizard[kind].splice(Number(element.dataset.index), 1);
      await loadPreview();
      return;
    }
    case "browse-server-key": {
      if (!openDialog) return;
      const selected = await openDialog({ multiple: false, directory: false, title: "Choose SSH private key" });
      if (selected && !Array.isArray(selected)) {
        const input = document.querySelector('form[data-form="server"] input[name="key_path"]');
        if (input) input.value = selected;
        if (state.serverForm) state.serverForm.key_path = selected;
      }
      return;
    }
    case "test-server":
      state.serverTestError = "";
      try {
        state.serverTest = { server: state.servers.find((server) => server.id === id), result: await invoke("test_server", { id }) };
        render();
      } catch (error) {
        state.serverTest = null;
        state.serverTestError = String(error?.message || error);
        render();
        toastError(error);
      }
      return;
    case "trust-server":
      try {
        await invoke("trust_host_key", { serverId: id, fingerprint: element.dataset.fingerprint });
        state.serverTest = null;
        state.serverTestError = "";
        await loadAll();
        render();
        toast("Host key trusted", "ok");
      } catch (error) {
        state.serverTestError = String(error?.message || error);
        render();
        toastError(error);
      }
      return;
    case "edit-server":
      state.serverForm = { id };
      state.serverTestError = "";
      render();
      return;
    case "close-server-form":
      state.serverForm = null;
      state.serverTest = null;
      state.serverTestError = "";
      render();
      return;
    case "close-server-test":
      state.serverTest = null;
      state.serverTestError = "";
      render();
      return;
    case "delete-server": {
      const server = state.servers.find((item) => item.id === id);
      const proceed = await askConfirm({
        title: "Delete server?",
        message: `Delete ${server?.name}? Deployments using it must be removed first.`,
        confirmLabel: "Delete server",
        danger: true,
      });
      if (!proceed) return;
      await invoke("delete_server", { id });
      await loadAll();
      render();
      toast("Server deleted", "ok");
      return;
    }
    default:
      return;
  }
}

async function wizardNext() {
  const wizard = state.wizard;
  wizard.error = "";
  if (wizard.step === 1) {
    if (!wizard.serverTrusted) {
      wizard.error = "Test the connection and trust the host key before continuing.";
      render();
      return;
    }
    wizard.step = 2;
    render();
    return;
  }
  if (wizard.step === 2) {
    if (!wizard.preview || wizard.previewFor !== wizard.folder) {
      await loadPreview();
      if (!wizard.preview || wizard.previewFor !== wizard.folder) return;
    }
    wizard.step = 3;
    render();
    return;
  }
  if (wizard.step === 3) {
    if (!wizard.remotePath.startsWith("/")) {
      wizard.error = "The remote path must be absolute.";
      render();
      return;
    }
    wizard.step = 4;
    render();
  }
}

/* ---------------------------------------------------------------- forms */

async function handleSubmit(form) {
  const kind = form.dataset.form;
  const data = new FormData(form);
  const text = (name) => String(data.get(name) || "").trim();
  const lines = (name) => String(data.get(name) || "").split("\n").map((line) => line.trim()).filter(Boolean);

  if (kind === "server") {
    const existing = text("id");
    const secret = String(data.get("secret") || "");
    const server = {
      ...(existing ? state.servers.find((item) => item.id === existing) : {}),
      name: text("name"), host: text("host"), port: Number(text("port") || 22),
      username: text("username"), auth_type: text("auth_type"),
      key_path: text("key_path") || null, sudo: text("sudo") || null,
    };
    await invoke("save_server", { server, secret: secret || null });
    state.serverForm = null;
    state.serverTest = null;
    await loadAll();
    render();
    toast("Server saved", "ok");
    return;
  }

  if (kind === "deployment-settings") {
    const detail = state.detail;
    const target = detail.target;
    const checks = [];
    for (const presetId of data.getAll("check")) {
      const preset = PRESET_CHECKS.find((item) => item.id === presetId);
      if (preset) checks.push(checkSpecFromPreset(preset));
    }
    for (const command of lines("custom_checks")) checks.push({ name: "custom", command, enabled: true });
    const healthUrl = text("health_url");
    const healthCommand = text("health_command");
    const healthStatus = Number(text("health_status"));
    const request = {
      server: { kind: "existing", id: detail.server.id },
      deployment: {
        id: target.id,
        name: text("name"),
        local_path: text("local_path"),
        remote_path: text("remote_path"),
        source_mode: detail.project.source_mode,
        include: lines("include"),
        exclude: lines("exclude"),
        newline: text("newline"),
        checks,
        apply_permissions: data.get("apply_permissions") === "on",
        owner: text("owner") || null,
        group_name: text("group_name") || null,
        dir_mode: text("dir_mode"),
        file_mode: text("file_mode"),
        exec_mode: text("exec_mode"),
        post_commands: lines("post_commands"),
        health: healthUrl || healthCommand ? { http_url: healthUrl || null, expected_status: healthStatus || null, timeout_secs: 15, remote_command: healthCommand || null } : null,
        protected: data.get("protected") === "on",
        watch: data.get("watch") === "on" && data.get("protected") !== "on",
      },
    };
    await invoke("save_deployment", { request });
    await loadAll();
    await refreshDetail();
    render();
    toast("Deployment saved", "ok");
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
    return;
  }

  if (kind === "vault") {
    await invoke("unlock_vault", { passphrase: String(data.get("passphrase") || "") });
    state.vault = await invoke("vault_status");
    render();
    toast("Vault unlocked", "ok");
  }
}

/* ---------------------------------------------------------------- events */

function logLine(entry) {
  let kind = entry.stream === "stderr" ? "err" : entry.stream === "stdout" ? "out" : "info";
  if (kind === "info" && /^warning:/i.test(entry.line)) kind = "warn";
  return `<span class="log-line log-${kind}">${esc(entry.line)}</span>`;
}

function adoptRun(runId) {
  if (!runId || state.runId === runId) return;
  state.runId = runId;
  state.logs = [];
}

function handleDeployLog(payload) {
  if (!payload) return;
  adoptRun(payload.run_id);
  const entry = { stream: payload.stream, line: payload.line };
  state.logs.push(entry);
  if (state.logs.length > 2000) state.logs.splice(0, state.logs.length - 2000);
  const log = $("#detail-log");
  if (!log) return;
  const wrapper = document.createElement("div");
  wrapper.innerHTML = logLine(entry);
  log.appendChild(wrapper.firstElementChild);
  while (log.childElementCount > 2000) log.removeChild(log.firstChild);
  log.scrollTop = log.scrollHeight;
}

function handleDeployState(payload) {
  if (!payload) return;
  adoptRun(payload.run_id);
  if (payload.status === "running") {
    state.runStatus = "running";
    state.running = true;
    render();
    return;
  }
  state.runStatus = payload.status;
  state.running = false;
  toast(`${payload.status}: ${payload.summary?.message || ""}`, payload.status === "ok" ? "ok" : "error");
  refreshDeployments()
    .then(() => {
      if (state.route.name === "deployment") return refreshDetail();
      render();
      return null;
    })
    .then(() => {
      if (state.route.name === "deployment") {
        state.running = state.detail?.summary?.status === "running";
        render();
      }
    })
    .catch((error) => toastError(error));
}

async function setupEvents() {
  if (!listen) return;
  await listen("deploy:log", (event) => handleDeployLog(event.payload));
  await listen("deploy:state", (event) => handleDeployState(event.payload));
  await listen("watch:paused", (event) => {
    state.watch.paused = Boolean(event.payload);
    updateWatchFooter();
    render();
  });
  await listen("watch:event", (event) => {
    const count = event.payload?.paths?.length || 0;
    toast(`Watching: ${count} file change${count === 1 ? "" : "s"} detected`, "ok");
    setTimeout(() => {
      refreshDeployments()
        .then(() => {
          if (state.route.name === "deployment") return refreshDetail();
          return null;
        })
        .then(() => render())
        .catch(() => {});
    }, 2200);
  });
  await listen("hostkey:prompt", (event) => {
    toast(`Host key ${event.payload?.fingerprint || ""} needs confirmation`, "error");
  });
  await listen("app:confirm-quit", async () => {
    const proceed = await askConfirm({
      title: "Quit Unki Sling?",
      message: "Watching is off. Quit the app?",
      confirmLabel: "Quit",
      cancelLabel: "Stay",
      danger: true,
    });
    if (proceed) await invoke("quit_app");
  });
}

/* ---------------------------------------------------------------- bindings */

document.addEventListener("click", async (event) => {
  const nav = event.target.closest("[data-nav]");
  if (nav) {
    await navigate({ name: nav.dataset.nav });
    return;
  }
  const element = event.target.closest("[data-action]");
  if (!element) return;
  if (element.tagName === "INPUT") return;
  event.preventDefault();
  try {
    await handleAction(element);
  } catch (error) {
    toastError(error);
  }
});

document.addEventListener("change", async (event) => {
  const element = event.target;
  if (element.name === "auth_type" && element.closest('form[data-form="server"]')) {
    const auth = element.value;
    if (state.serverForm) state.serverForm.auth_type = auth;
    const keyField = $("#server-key-field");
    if (keyField) keyField.style.display = auth === "key_file" ? "" : "none";
    const label = $("#server-secret-label");
    if (label) label.textContent = `${secretLabel(auth)}${state.serverForm?.id ? " (leave blank to keep)" : ""}`;
    const input = $("#server-secret-input");
    if (input) input.placeholder = auth === "key_file" ? "Only if the key is encrypted" : "Required";
    return;
  }
  if (element.dataset.action === "watch-toggle") {
    await toggleWatch(deploymentById(element.dataset.id) || state.detail?.summary, element.checked);
    return;
  }
  if (element.dataset.action === "wizard-check" && state.wizard) {
    state.wizard.checks[Number(element.dataset.index)].enabled = element.checked;
    return;
  }
  if (element.id === "theme-select") {
    applyTheme(element.value);
    return;
  }
  if (element.id === "activity-filter") {
    state.activity.filter = element.value;
    state.activity.showAll = false;
    await loadActivity();
    render();
    return;
  }
  const field = element.dataset.wfield;
  if (field && state.wizard) {
    const value = element.type === "checkbox" ? element.checked : element.value;
    setPath(state.wizard, field, value);
    if (field === "serverId") {
      state.wizard.serverTrusted = Boolean(selectedServer()?.host_key_fingerprint);
      state.wizard.serverTest = null;
      render();
      return;
    }
    if (field === "folder") {
      await loadPreview();
      return;
    }
    if (field === "server.auth_type") {
      state.wizard.serverTest = null;
      state.wizard.serverTrusted = false;
      render();
      return;
    }
    if (field.startsWith("server.")) {
      if (field === "server.host" || field === "server.port") {
        state.wizard.server.host_key_fingerprint = null;
      }
      state.wizard.serverTest = null;
      state.wizard.serverTrusted = false;
      const next = document.querySelector('[data-action="wizard-next"]');
      if (next) next.disabled = true;
      return;
    }
    if (field === "protected" && state.wizard.protected) {
      state.wizard.startWatching = false;
    }
    if (element.dataset.rerender === "true") render();
  }
});

document.addEventListener("toggle", (event) => {
  const element = event.target;
  if (state.wizard && element?.matches?.("[data-wizard-advanced]")) {
    state.wizard.advancedOpen = element.open;
  }
}, true);

document.addEventListener("input", (event) => {
  const element = event.target;
  if (state.serverForm && element.name === "secret" && element.closest('form[data-form="server"]')) {
    state.serverForm.secret = element.value;
  }
  const field = element.dataset.wfield;
  if (!field || !state.wizard) return;
  setPath(state.wizard, field, element.type === "checkbox" ? element.checked : element.value);
  const rail = $("#wizard-summary");
  if (rail) rail.innerHTML = renderWizardSummary(state.wizard);
  if (field === "remotePath") {
    const next = document.querySelector('[data-action="wizard-next"]');
    if (next) next.disabled = !element.value.startsWith("/");
  }
  if (field.startsWith("server.") && field !== "server.host_key_fingerprint") {
    if (field === "server.host" || field === "server.port") {
      state.wizard.server.host_key_fingerprint = null;
    }
    state.wizard.serverTest = null;
    state.wizard.serverTrusted = false;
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

/* ---------------------------------------------------------------- boot */

async function boot() {
  if (!invoke) {
    $("#alert").textContent = "Unki Sling must run inside its desktop window.";
    return;
  }
  try {
    await loadAll();
    await setupEvents();
    render();
  } catch (error) {
    $("#alert").textContent = String(error?.message || error);
  }
}

boot();
