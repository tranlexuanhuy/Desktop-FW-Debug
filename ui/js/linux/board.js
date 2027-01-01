"use strict";
// Linux tab: form, project source, board probe and deploy actions.

let sshScreen;
let sshOpen = false;
let followAfterDeploy = false;

let lxTab = "out";
let lxLayout = "single"; // single | split-h | split-v
let lxBuildOn = "board";
let lxStopCmd = "";
let lxAutoScroll = true;
let lxFilterErr = false;
let lxFilterWarn = false;
let lxQuery = "";

let lxMissing = [];
let lxLastProbeMsg = "";
let lxInstallingKey = false;
let lxLastAction = "";
let lxRunStart = 0;
let lxProbeTimer = null;

const lxLineSeq = { out: 0, board: 0 };
const LINUX_FIELDS = ["host", "user", "port", "key", "build", "files", "dest", "restart", "log-cmd"];

function linuxConfig() {
  const value = (id) => $("#l-" + id).value.trim();
  const port = Number(value("port") || 0);
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error("Invalid SSH port");
  return {
    target: { host: value("host"), user: value("user"), port, key: value("key") },
    deploy: {
      build: value("build"),
      files: value("files").split("\n").map((f) => f.trim()).filter(Boolean),
      dest: value("dest"),
      restart: value("restart"),
      stop: lxStopCmd,
      log: value("log-cmd"),
      build_on: lxBuildOn,
    },
  };
}

const rememberForm = () => store("linux-form", {
  ...Object.fromEntries(["dir", "push-dest", ...LINUX_FIELDS].map((id) => [id, $("#l-" + id).value])),
  build_on: lxBuildOn,
  stop: lxStopCmd,
});

function setLinuxState(state) {
  $("#linux").dataset.state = state;
}

function updateSourceUi(dir, info) {
  const hasDir = Boolean(dir);
  setLinuxState(hasDir ? "loaded" : "empty");
  const name = info?.name || (dir ? dir.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : "Choose folder");
  $("#lx-proj-label").textContent = name || "Choose folder";
  $("#l-pick").title = dir ? `Project: ${dir} (click to change the folder)` : "Choose a project folder on this computer";

  const badges = $("#lx-badges");
  badges.replaceChildren();
  if (hasDir && info) {
    for (const k of info.kinds || []) badges.append(el("span", { className: "lx-badge accent", textContent: k.label, title: "Build system detected automatically" }));
    if (info.git?.branch) badges.append(el("span", { className: "lx-badge mono", textContent: "⎇ " + info.git.branch, title: "Current Git branch" }));
  }
  badges.hidden = !badges.childElementCount;
  $("#lx-out-empty span").textContent = hasDir
    ? "Ready. Press Build & Deploy & Run."
    : "Choose a folder or paste a Git link to start";
  updateTargetLabels();
}

function targetText() {
  const host = $("#l-host").value.trim();
  if (!host) return "";
  const user = $("#l-user").value.trim() || "root";
  const port = $("#l-port").value.trim();
  return `${user}@${host}${port && port !== "22" ? ":" + port : ""}`;
}

function updateTargetLabels() {
  const t = targetText();
  $("#lx-ssh-title").textContent = t ? `Terminal SSH · ${t}` : "Terminal SSH";
  $("#lx-key-target").textContent = t;
  const conn = $("#lx-st-conn");
  conn.querySelector(".mono").textContent = t || "Not connected";
  if (!t) {
    conn.querySelector(".lx-dot").className = "lx-dot";
    $("#lx-board-dot").className = "lx-dot";
    $("#lx-st-arch").textContent = "—";
  }
}

function setBuildOn(where) {
  lxBuildOn = where === "local" ? "local" : "board";
  $$("#lx-pop [data-build-on]").forEach((b) => b.classList.toggle("on", b.dataset.buildOn === lxBuildOn));
  $("#lx-where-tag").textContent = lxBuildOn === "local" ? "PC" : "Board";
}

function toggleCmdPop(force) {
  const pop = $("#lx-pop");
  const btn = $("#lx-cmd-toggle");
  const open = force !== undefined ? force : pop.hidden;
  pop.hidden = !open;
  btn.classList.toggle("open", open);
  btn.setAttribute("aria-expanded", String(open));
}

function resetPipeline() {
  for (const [step, num] of [["build", "1"], ["copy", "2"], ["run", "3"]]) {
    const node = $("#lx-st-" + step);
    node.className = "lx-step";
    node.querySelector(".lx-step-i").textContent = num;
  }
}

function setPipelineStep(step, status) {
  const node = $("#lx-st-" + step);
  if (!node) return;
  const idx = step === "build" ? "1" : step === "copy" ? "2" : "3";
  const map = { run: ["run", "…"], ok: ["ok", "✓"], fail: ["err", "!"] };
  const [cls, icon] = map[status] || ["", idx];
  node.className = "lx-step" + (cls ? " " + cls : "");
  node.querySelector(".lx-step-i").textContent = icon;
}

function setRunStatus(text, cls = "") {
  const node = $("#lx-st-run");
  node.textContent = text;
  node.className = "lx-st-item mono" + (cls ? " " + cls : "");
}

function applyProbe(res) {
  const dotCls = res.state === "ok" ? "ok" : res.state === "need_key" ? "warn" : res.state ? "err" : "";
  $("#lx-board-dot").className = "lx-dot" + (dotCls ? " " + dotCls : "");
  $("#lx-st-conn .lx-dot").className = "lx-dot" + (dotCls ? " " + dotCls : "");

  const archText = [res.arch, res.os].filter(Boolean).join(" · ");
  $("#lx-st-arch").textContent = archText
    || (res.state === "need_key" ? "SSH key needed" : res.state === "unreachable" ? "Cannot connect" : res.message || "—");

  $("#lx-key-banner").hidden = res.state !== "need_key";
  $("#lx-key-target").textContent = targetText();

  lxMissing = Array.isArray(res.missing) ? res.missing : [];
  lxLastProbeMsg = res.message || "";
  if (lxMissing.length) {
    $("#lx-err-title").textContent = "Missing " + lxMissing.join(", ");
    $("#lx-err-sub").textContent = archText || targetText();
    $("#lx-err-banner").hidden = false;
  } else {
    $("#lx-err-banner").hidden = true;
  }
}

async function probeLinux(silent = false) {
  if (!$("#l-host").value.trim()) return;
  const retry = $("#lx-retry");
  retry.disabled = true;
  $("#lx-st-arch").textContent = "Checking…";
  try {
    const res = await api("/api/linux/probe", { config: linuxConfig() });
    applyProbe(res);
  } catch (error) {
    $("#lx-st-arch").textContent = "Check failed";
    if (!silent) throw error;
  } finally {
    retry.disabled = false;
  }
}

function scheduleProbe() {
  clearTimeout(lxProbeTimer);
  if (!$("#l-host").value.trim()) return;
  lxProbeTimer = setTimeout(() => { probeLinux(true); }, 650);
}

function fillLinux({ target, deploy }) {
  const values = {
    host: target.host || "",
    user: target.user || "",
    port: target.port || "",
    key: target.key || "",
    build: deploy.build || "",
    files: (deploy.files || []).join("\n"),
    dest: deploy.dest || "",
    restart: deploy.restart || "",
    "log-cmd": deploy.log || "",
  };
  for (const [id, value] of Object.entries(values)) $("#l-" + id).value = value;
  lxStopCmd = deploy.stop || "";
  if (deploy.build_on) setBuildOn(deploy.build_on);
  rememberForm();
  updateTargetLabels();
}

async function loadLinuxProject(dir) {
  if (!dir) return;
  const data = await api("/api/linux/load", { dir });
  const current = linuxConfig();
  if (!data.saved && !data.config.target.host) data.config.target = current.target;
  $("#l-dir").value = dir;
  fillLinux(data.config);
  updateSourceUi(dir, data.info);
  resetPipeline();
  const recent = [dir, ...load("linux-recent", []).filter((d) => d !== dir)].slice(0, 6);
  store("linux-recent", recent);
  if ($("#l-host").value.trim()) probeLinux(true);
}

async function cloneLinuxRepo() {
  const url = $("#lx-git-url").value.trim();
  if (!url) return $("#lx-git-url").focus();
  const btn = $("#lx-git-go");
  btn.disabled = true;
  btn.textContent = "Downloading…";
  setRunStatus("Cloning…");
  try {
    const { dir } = await api("/api/linux/clone", { url });
    $("#lx-git-url").value = "";
    await loadLinuxProject(dir);
    setRunStatus("Downloaded", "ok");
  } catch (error) {
    setRunStatus("Download failed", "err");
    throw error;
  } finally {
    btn.disabled = false;
    btn.textContent = "Get";
  }
}

async function installSshKey() {
  const config = linuxConfig();
  rememberForm();
  setLxTab("ssh");
  sshScreen.clear();
  sshScreen.focus();
  setSsh(true);
  lxInstallingKey = true;
  try {
    await api("/api/linux/install-key", { config, ...sshScreen.size() });
  } catch (error) {
    lxInstallingKey = false;
    setSsh(false);
    throw error;
  }
}

async function trusted(body) {
  const { commands } = await api("/api/linux/plan", body);
  const key = JSON.stringify([body.dir, commands]);
  const known = load("linux-trusted", []);
  if (known.includes(key)) return true;
  if (!(await ask(`These commands run for the first time. Review them before you agree:\n\n${commands.join("\n\n")}`))) return false;
  store("linux-trusted", [...known, key].slice(-30));
  return true;
}

async function linuxRun(action, extra = {}) {
  const body = { action, dir: $("#l-dir").value.trim(), config: linuxConfig(), ...extra };
  rememberForm();
  if (["all", "build", "deploy", "run", "restart", "log"].includes(action) && !(await trusted(body))) return;
  lxLastAction = action;
  if (["all", "build", "deploy", "run", "restart", "install"].includes(action)) {
    lxRunStart = Date.now();
    setRunStatus("Running…");
    if (["all", "build"].includes(action)) resetPipeline();
  }
  if (!["log", "journal", "dmesg", "restart", "run", "install"].includes(action)) {
    followAfterDeploy = action === "deploy" || action === "all";
  }
  await api("/api/linux/run", body);
}
