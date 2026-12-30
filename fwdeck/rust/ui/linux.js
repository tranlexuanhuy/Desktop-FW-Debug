"use strict";

// Embedded Linux boards over SSH: compact control deck, terminal, build/deploy/run, logs and file copy.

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

// ------------------------------------------------------------ viewport & logs

function activeStreamEl() {
  return lxTab === "log" ? $("#l-board") : $("#l-out");
}

function isErrLevel(lv) {
  return lv === "error" || lv === "fail" || lv === "crash";
}

function renderMsgContent(msgEl, rawText, q) {
  msgEl.replaceChildren();
  if (!q) {
    paint(msgEl, rawText);
    return;
  }
  const plain = rawText.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "");
  const escRe = q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const re = new RegExp(`(${escRe})`, "gi");
  for (const part of plain.split(re)) {
    if (!part) continue;
    msgEl.append(part.toLowerCase() === q.toLowerCase() ? el("mark", { textContent: part }) : document.createTextNode(part));
  }
}

function filterRow(row) {
  const lv = row.dataset.level;
  const sevOk = !(lxFilterErr || lxFilterWarn) || (lxFilterErr && isErrLevel(lv)) || (lxFilterWarn && lv === "warn");
  const q = lxQuery.trim();
  const qOk = !q || row.dataset.plain.toLowerCase().includes(q.toLowerCase());
  row.hidden = !(sevOk && qOk);
  renderMsgContent(row.querySelector(".lx-msg"), row.dataset.raw, qOk && q ? q : "");
}

function updateLogStats() {
  const stream = activeStreamEl();
  const rows = stream.children;
  let errCount = 0, warnCount = 0, visible = 0;
  for (const r of rows) {
    if (isErrLevel(r.dataset.level)) errCount++;
    else if (r.dataset.level === "warn") warnCount++;
    if (!r.hidden) visible++;
  }
  $("#lx-cnt-err").textContent = String(errCount);
  $("#lx-cnt-warn").textContent = String(warnCount);
  $("#lx-hits").textContent = lxQuery.trim() ? String(visible) : "";
  $("#lx-st-lines").textContent = visible === rows.length ? `${rows.length} lines` : `${visible}/${rows.length} lines`;
}

function applyAllFilters() {
  for (const stream of [$("#l-out"), $("#l-board")]) {
    for (const row of stream.children) filterRow(row);
  }
  updateLogStats();
}

function makeLxRow(event, seq) {
  const raw = String(event.text ?? "");
  const plain = raw.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "");
  const level = event.kind === "line" ? classify(plain) : event.kind;
  const row = el("div", { className: "lx-row" + (level ? " lv-" + level : "") });
  row.dataset.level = level;
  row.dataset.plain = plain;
  row.dataset.raw = raw;
  const ts = event.time ? clock(event.time) : clock(Date.now() / 1000);
  const msg = el("span", { className: "lx-msg" });
  row.append(
    el("span", { className: "lx-ln", textContent: String(seq) }),
    el("span", { className: "lx-ts", textContent: ts }),
    msg,
  );
  filterRow(row);
  return row;
}

// Lines are queued and added once per frame within a time budget, so a burst
// costs a few layouts and never freezes the page.
const lxQueue = { out: [], board: [] };
let lxFlushing = false;
const LX_FRAME_BUDGET_MS = 8;

function appendLxLog(stream, key, event) {
  lxLineSeq[key] += 1;
  const queue = lxQueue[key];
  queue.push({ stream, event, seq: lxLineSeq[key] });
  // Rows past the cap would be trimmed at once, so do not build them.
  if (queue.length > MAX_LINES) queue.splice(0, queue.length - MAX_LINES);
  if (!lxFlushing) {
    lxFlushing = true;
    requestAnimationFrame(flushLxLogs);
  }
}

function flushLxLogs() {
  lxFlushing = false;
  const start = performance.now();
  let more = false;
  for (const key of ["out", "board"]) {
    const queue = lxQueue[key];
    if (!queue.length) continue;
    const { stream } = queue[0];
    const batch = new DocumentFragment();
    let used = 0;
    while (used < queue.length && performance.now() - start < LX_FRAME_BUDGET_MS) {
      const item = queue[used++];
      batch.append(makeLxRow(item.event, item.seq));
    }
    queue.splice(0, used);
    stream.append(batch);
    while (stream.childElementCount > MAX_LINES) stream.firstChild.remove();
    if (lxAutoScroll) stream.scrollTop = stream.scrollHeight;
    if (queue.length) more = true;
  }
  updateLogStats();
  if (more) {
    lxFlushing = true;
    requestAnimationFrame(flushLxLogs);
  }
}

function clearStream(key) {
  lxLineSeq[key] = 0;
  lxQueue[key].length = 0;
  const stream = key === "out" ? $("#l-out") : $("#l-board");
  stream.replaceChildren();
  updateLogStats();
}

function applyLxLayout() {
  const wrap = $("#lx-panes");
  const pOut = $("#lx-pane-out");
  const pLog = $("#lx-pane-log");
  const pSsh = $("#lx-pane-ssh");

  wrap.classList.toggle("is-split", lxLayout !== "single");
  wrap.classList.toggle("split-v", lxLayout === "split-v");
  $$("#linux [data-layout]").forEach((b) => b.classList.toggle("on", b.dataset.layout === lxLayout));

  if (lxLayout === "single") {
    pOut.hidden = lxTab !== "out";
    pLog.hidden = lxTab !== "log";
    pSsh.hidden = lxTab !== "ssh";
  } else {
    pOut.hidden = false;
    pLog.hidden = lxTab === "ssh";
    pSsh.hidden = lxTab !== "ssh";
  }
  if (!pSsh.hidden) sshScreen?.focus();
  updateLogStats();
}

function setLxTab(tab) {
  lxTab = tab;
  $$("#linux .lx-tabbtn").forEach((b) => {
    const on = b.dataset.rtab === tab;
    b.classList.toggle("on", on);
    b.setAttribute("aria-selected", String(on));
  });
  applyLxLayout();
}

function ensureOutVisible() {
  $("#l-out").hidden = false;
  $("#lx-out-empty").hidden = true;
}

function linuxEvent(event) {
  if (event.channel === "ssh") {
    if (event.kind === "raw") return sshScreen.write(fromBase64(event.text));
    if (event.kind === "closed") {
      setSsh(false);
      sshScreen.write(new TextEncoder().encode("\r\n[SSH session closed]\r\n"));
      if (lxInstallingKey) {
        lxInstallingKey = false;
        probeLinux(true);
      }
    }
    return;
  }
  const isOut = event.channel === "linux";
  if (isOut && event.kind === "step") {
    const [step, status] = String(event.text || "").split(":");
    setPipelineStep(step, status);
    return;
  }
  if (event.kind === "done") {
    if (isOut) {
      const elapsed = lxRunStart ? ((Date.now() - lxRunStart) / 1000).toFixed(1) + "s" : "";
      const ok = event.text === "ok";
      setRunStatus((ok ? "✓ " : "Error · ") + elapsed, ok ? "ok" : "err");
      if (ok && lxLastAction === "install") probeLinux(true);
      if (followAfterDeploy) {
        followAfterDeploy = false;
        if (ok && $("#l-log-cmd").value.trim()) attempt(linuxRun("log"));
      }
    }
    return;
  }
  if (isOut) {
    ensureOutVisible();
    appendLxLog($("#l-out"), "out", event);
  } else {
    $("#lx-log-dot").hidden = false;
    appendLxLog($("#l-board"), "board", event);
  }
  if (/Host key verification failed|REMOTE HOST IDENTIFICATION/.test(event.text))
    notify("⚠ The board's key is not trusted yet. Open the SSH Terminal once to confirm it.");
  else if (/Permission denied \(publickey/.test(event.text))
    applyProbe({ state: "need_key" });
}

function setSsh(open) {
  sshOpen = open;
  const button = $("#l-connect");
  button.textContent = open ? "● Connected · Disconnect" : "Connect";
  button.classList.toggle("on", open);
}

async function toggleSsh() {
  if (sshOpen) return api("/api/pty/close", {});
  const config = linuxConfig();
  rememberForm();
  setLxTab("ssh");
  sshScreen.clear();
  sshScreen.focus();
  setSsh(true);
  try {
    await api("/api/pty/open", { config, ...sshScreen.size() });
  } catch (error) {
    setSsh(false);
    throw error;
  }
}

async function pushFiles(list) {
  if (!list.length) return;
  setLxTab("out");
  ensureOutVisible();
  for (const file of list) {
    const response = await fetch("/api/upload?name=" + encodeURIComponent(file.name),
      { method: "POST", headers: { "X-Token": TOKEN }, body: file });
    const data = await response.json();
    if (!response.ok) throw new Error(data.error);
    await linuxRun("push", { file: data.id, dest: $("#l-push-dest").value.trim() || "/tmp" });
    if (list.length > 1) await new Promise((resolve) => setTimeout(resolve, 1500));
  }
}

function startLinux() {
  sshScreen = makeTerm(
    queued((data) => (sshOpen ? api("/api/pty/send", { data }) : Promise.resolve())),
    (cols, rows) => sshOpen && api("/api/pty/resize", { cols, rows }).catch(() => {}));
  $("#l-term").append(sshScreen.node);

  const saved = load("linux-form", {});
  for (const id of ["dir", "push-dest", ...LINUX_FIELDS]) {
    if (saved[id] !== undefined && $("#l-" + id)) $("#l-" + id).value = saved[id];
  }
  if (saved.build_on) setBuildOn(saved.build_on);
  if (saved.stop) lxStopCmd = saved.stop;
  lxLayout = load("linux-layout", "single");
  updateSourceUi($("#l-dir").value.trim(), null);
  applyLxLayout();

  // Source & Git clone
  $("#l-pick").onclick = () => attempt(api("/api/pick-folder", {}).then(({ dir }) => dir && loadLinuxProject(dir)));
  $("#lx-git-go").onclick = () => attempt(cloneLinuxRepo());
  $("#lx-git-url").onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); attempt(cloneLinuxRepo()); } };

  // Board probe & SSH key install
  $("#lx-retry").onclick = () => attempt(probeLinux(false));
  $("#lx-install-key").onclick = () => attempt(installSshKey());
  $("#l-connect").onclick = () => attempt(toggleSsh());

  // Missing-tool banner actions
  $("#lx-apt").onclick = () => {
    if (!lxMissing.length) return;
    clearStream("out");
    ensureOutVisible();
    setLxTab("out");
    attempt(linuxRun("install", { packages: lxMissing }));
  };
  $("#lx-err-detail").onclick = () => {
    setLxTab("out");
    ensureOutVisible();
    if (lxLastProbeMsg) notify(lxLastProbeMsg);
  };

  // "Commands" popover
  $("#lx-cmd-toggle").onclick = (e) => { e.stopPropagation(); toggleCmdPop(); };
  $("#lx-pop-close").onclick = () => toggleCmdPop(false);
  document.addEventListener("click", (e) => {
    const pop = $("#lx-pop");
    if (!pop.hidden && !pop.contains(e.target) && !e.target.closest("#lx-cmd-toggle")) toggleCmdPop(false);
  });
  $$("#lx-pop [data-build-on]").forEach((b) => (b.onclick = () => { setBuildOn(b.dataset.buildOn); rememberForm(); }));
  $$("#lx-pop input, #lx-pop textarea").forEach((inp) => inp.addEventListener("change", rememberForm));

  // Tabs, split layout & viewport toolbar
  $$("#linux .lx-tabbtn").forEach((b) => (b.onclick = () => setLxTab(b.dataset.rtab)));
  $$("#linux [data-layout]").forEach((b) => (b.onclick = () => {
    lxLayout = b.dataset.layout;
    store("linux-layout", lxLayout);
    applyLxLayout();
  }));

  $("#lx-q").addEventListener("input", (e) => { lxQuery = e.target.value; applyAllFilters(); });
  $("#lx-flt-err").onclick = function () {
    lxFilterErr = !lxFilterErr;
    this.classList.toggle("on", lxFilterErr);
    this.setAttribute("aria-pressed", String(lxFilterErr));
    applyAllFilters();
  };
  $("#lx-flt-warn").onclick = function () {
    lxFilterWarn = !lxFilterWarn;
    this.classList.toggle("on", lxFilterWarn);
    this.setAttribute("aria-pressed", String(lxFilterWarn));
    applyAllFilters();
  };

  $("#lx-btn-ts").onclick = function () {
    const hidden = $("#linux").classList.toggle("hide-ts");
    this.classList.toggle("on", !hidden);
    this.setAttribute("aria-pressed", String(!hidden));
  };
  $("#lx-btn-scroll").onclick = function () {
    lxAutoScroll = !lxAutoScroll;
    this.classList.toggle("on", lxAutoScroll);
    this.setAttribute("aria-pressed", String(lxAutoScroll));
    if (lxAutoScroll) {
      const s = activeStreamEl();
      s.scrollTop = s.scrollHeight;
    }
  };
  $("#lx-btn-copy").onclick = function () {
    const lines = [...activeStreamEl().children].filter((r) => !r.hidden).map((r) => r.dataset.plain).join("\n");
    if (!lines) return;
    navigator.clipboard?.writeText(lines).then(() => {
      notify("Copied");
      this.classList.add("on");
      setTimeout(() => this.classList.remove("on"), 600);
    }, () => notify("⚠ Could not copy"));
  };
  $("#lx-btn-clear").onclick = () => {
    if (lxTab === "ssh") sshScreen.clear();
    else {
      clearStream(lxTab === "log" ? "board" : "out");
      if (lxTab === "out") {
        $("#l-out").hidden = true;
        $("#lx-out-empty").hidden = false;
      }
    }
  };
  $("#lx-btn-max").onclick = function () {
    const on = $("#linux").classList.toggle("lx-max");
    this.classList.toggle("on", on);
    this.setAttribute("aria-pressed", String(on));
  };

  // Escape exits popover & maximize
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    toggleCmdPop(false);
    const lx = $("#linux");
    if (lx.classList.contains("lx-max")) {
      lx.classList.remove("lx-max");
      $("#lx-btn-max").classList.remove("on");
      $("#lx-btn-max").setAttribute("aria-pressed", "false");
    }
  });

  // Actions
  $$("#linux [data-linux]").forEach((button) => (button.onclick = () => {
    const action = button.dataset.linux;
    if (["log", "journal", "dmesg"].includes(action)) {
      clearStream("board");
      setLxTab("log");
    } else {
      clearStream("out");
      ensureOutVisible();
      setLxTab("out");
    }
    attempt(linuxRun(action));
  }));

  $("#l-save").onclick = () => attempt((async () => {
    await api("/api/linux/save", { dir: $("#l-dir").value.trim(), config: linuxConfig() });
    rememberForm();
    notify("Saved fwdeck.toml and fwdeck.local.toml.");
  })());

  $("#l-stop").onclick = () => {
    followAfterDeploy = false;
    $("#lx-log-dot").hidden = true;
    for (const channel of ["linux", "linux-log"]) attempt(api("/api/stop", { channel }));
    if ($("#l-host").value.trim()) {
      api("/api/linux/run", { action: "stop", dir: $("#l-dir").value.trim(), config: linuxConfig() }).catch(() => {});
    }
  };

  // File send & drag-drop
  const drop = $("#l-drop"), input = $("#l-file");
  $("#lx-send").onclick = () => input.click();
  input.onchange = () => { attempt(pushFiles([...input.files]).finally(() => (input.value = ""))); };
  drop.ondragover = (e) => { e.preventDefault(); drop.classList.add("over"); };
  drop.ondragleave = () => drop.classList.remove("over");
  drop.ondrop = (e) => { e.preventDefault(); drop.classList.remove("over"); attempt(pushFiles([...e.dataTransfer.files])); };

  for (const id of ["l-host", "l-user", "l-port", "l-key"]) {
    $("#" + id).addEventListener("input", () => {
      updateTargetLabels();
      scheduleProbe();
    });
  }
}
