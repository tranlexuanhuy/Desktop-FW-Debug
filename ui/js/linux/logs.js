"use strict";
// Linux tab: output and board log viewport.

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
