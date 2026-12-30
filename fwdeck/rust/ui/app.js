"use strict";

const TOKEN = document.querySelector('meta[name="token"]').content;
const BAUDS = [9600, 19200, 38400, 57600, 74880, 115200, 230400, 460800, 921600, 1000000, 1500000, 2000000, 3000000];
const MAX_LINES = 3000;
const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function load(key, fallback) {
  try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; }
}
const store = (key, value) => localStorage.setItem(key, JSON.stringify(value));

function notify(message) {
  const box = $("#toasts");
  if ([...box.children].some((t) => t.textContent === message)) return;
  const toast = el("div", { className: "toast" + (message.startsWith("⚠") ? " bad" : ""), textContent: message });
  box.append(toast);
  setTimeout(() => toast.remove(), 5000);
}

async function api(path, body) {
  const options = { headers: { "X-Token": TOKEN } };
  if (body !== undefined) Object.assign(options, { method: "POST", body: JSON.stringify(body) });
  const response = await fetch(path, options);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error || response.statusText);
  return data;
}
const attempt = (promise) => promise.catch((error) => notify("⚠ " + error.message));

// In-page dialogs. Resolves to null when cancelled, else the typed text (or "").
function openAsk(message, { input = false, danger = false } = {}) {
  const box = $("#ask");
  const field = $("#ask-input");
  $("#ask-text").textContent = message;
  field.hidden = !input;
  field.value = "";
  $("#ask-ok").className = danger ? "danger solid" : "primary";
  box.returnValue = "";
  box.showModal();
  (input ? field : $("#ask-cancel")).focus();
  return new Promise((resolve) => {
    box.onclose = () => resolve(box.returnValue === "ok" ? field.value : null);
  });
}
const ask = async (message, options) => (await openAsk(message, options)) !== null;
const askText = async (message) => (await openAsk(message, { input: true }))?.trim() || null;
$("#ask-ok").onclick = () => $("#ask").close("ok");
$("#ask-cancel").onclick = () => $("#ask").close("");
$("#ask-input").onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); $("#ask").close("ok"); } };

// ------------------------------------------------------------ log rendering

const LEVELS = [
  ["crash", /Guru Meditation|Backtrace:|HardFault|Hard Fault|assert failed|abort\(\) was called|Stack canary|stack overflow|Brownout detector|FATAL/i],
  ["error", /^E \(\d+\)|<err>|\b(error|failed|failure)\b/i],
  ["warn", /^W \(\d+\)|<wrn>|\bwarn(ing)?\b/i],
  ["info", /^I \(\d+\)|<inf>|\[INFO\]/i],
  ["debug", /^D \(\d+\)|<dbg>|\[DEBUG\]/i],
  ["verbose", /^V \(\d+\)/],
  ["boot", /^rst:0x|^ets |^\*\*\* Booting/],
];

const TIPS = [
  [/Brownout detector/i, "Brownout. Try another USB cable, use an external supply, add a capacitor near VCC."],
  [/LoadProhibited|StoreProhibited/, "Bad pointer access (usually NULL). Paste the Backtrace into the Debug tab."],
  [/Stack canary|stack overflow/i, "Stack overflow. Increase the task/thread stack size."],
  [/Task watchdog|task_wdt/i, "Watchdog: a task held the CPU too long. Add vTaskDelay or split the work."],
  [/invalid header: 0xffffffff/i, "Flash is empty or the bootloader offset is wrong. Check the addresses in the Flash tab."],
  [/nrfutil command `device` not found/i, "nrfutil is missing the device command. Run: nrfutil install device"],
  [/This chip is ESP\S+ not ESP/i, "The selected chip differs from the real chip on the board. Change the Chip field, then check the bootloader address again."],
  [/waiting for download/i, "The chip is in download mode. Release BOOT and press Reset."],
  [/Failed to connect to ESP/i, "Hold BOOT, press EN/RESET, release BOOT, then flash again. Check the cable carries data."],
  [/HardFault|Hard Fault/i, "HardFault. Paste PC, LR and CFSR into the Debug tab to decode them."],
  [/readback protection|APPROTECT|access port protection/i, "The chip is read-protected. On nRF use the Recover button (erases the chip)."],
  [/No ST-?Link|unable to find a matching CMSIS|No emulators? connected|open failed/i, "No debugger found. Check the cable and the SWDIO/SWCLK/GND wires."],
  [/Resource busy|port is busy/i, "Another program is holding the port."],
];

function classify(text) {
  const found = LEVELS.find(([, pattern]) => pattern.test(text));
  return found ? found[0] : "";
}

// Turn ANSI colour codes into spans; drop every other escape sequence.
function paint(target, text) {
  let colour = "";
  for (const piece of text.split(/(\x1b\[[0-9;?]*[A-Za-z])/)) {
    if (piece.startsWith("\x1b[")) {
      if (piece.endsWith("m")) {
        const match = piece.match(/(?:\[|;)(3[0-7])(?=;|m)/);
        colour = match ? "ansi-" + match[1] : "";
      }
    } else if (piece) {
      target.append(el("span", { className: colour, textContent: piece }));
    }
  }
}

const clock = (seconds) => {
  const d = new Date(seconds * 1000);
  return d.toTimeString().slice(0, 8) + "." + String(d.getMilliseconds()).padStart(3, "0");
};

function logLine(event) {
  const plain = event.text.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "");
  const level = event.kind === "line" ? classify(plain) : event.kind;
  const row = el("div", { className: level ? "lv-" + level : "" });
  row.dataset.level = level;
  row.dataset.plain = plain;
  row.dataset.time = event.time * 1000;
  if ($("#timestamps").checked) row.append(el("span", { className: "time", textContent: clock(event.time) }));
  paint(row, event.text);
  return row;
}

// Rows are queued and added once per frame, so a burst of lines costs one
// layout instead of one per line. `follow` keeps the view at the bottom.
const ROWS_PER_FRAME = 600;
const queuedRows = new WeakMap();

function flushRows(log) {
  const queue = queuedRows.get(log);
  if (!queue.length) return;
  const atBottom = queue.follow && log.scrollHeight - log.scrollTop - log.clientHeight < 40;
  const batch = new DocumentFragment();
  // A slow machine gets a slice per frame, so the page stays responsive.
  batch.append(...queue.splice(0, ROWS_PER_FRAME));
  log.append(batch);
  while (log.childElementCount > MAX_LINES) log.firstChild.remove();
  if (atBottom) log.scrollTop = log.scrollHeight;
  if (queue.length) requestAnimationFrame(() => flushRows(log));
}

function append(log, row, follow = true) {
  let queue = queuedRows.get(log);
  if (!queue) queuedRows.set(log, (queue = []));
  queue.follow = follow;
  queue.push(row);
  // Rows past the cap would be trimmed at once, so keep only what can show.
  if (queue.length > MAX_LINES) queue.splice(0, queue.length - MAX_LINES);
  if (queue.length === 1) requestAnimationFrame(() => flushRows(log));
}

function highlight(log, row) {
  log.querySelector(".hit")?.classList.remove("hit");
  row.classList.add("hit");
}

// Scroll a log to the last line at or before a time.
function jumpTo(log, time) {
  const rows = [...log.children].filter((row) => !row.hidden);
  const row = rows.findLast((r) => Number(r.dataset.time) <= time + 1) ?? rows[0];
  if (!row) return;
  highlight(log, row);
  log.scrollTop += row.getBoundingClientRect().top - log.getBoundingClientRect().top - log.clientHeight / 2;
}

// ------------------------------------------------------------------- ports

let ports = [];
let presets = [];

function fillPorts(select) {
  const wanted = select.value || select.dataset.want || "";
  select.replaceChildren(el("option", { value: "", textContent: "— choose a port —" }));
  for (const p of ports) {
    const busy = p.owner ? ` ⛔ ${p.owner}` : "";
    const name = p.port.replace("/dev/cu.", "");
    select.append(el("option", { value: p.port, textContent: `${name} · ${p.label}${busy}` }));
  }
  if (ports.some((p) => p.port === wanted)) select.value = wanted;
}

let knownPorts = null;
async function refreshPorts() {
  const data = await api("/api/ports");
  ports = data.ports;
  const now = new Set(ports.map((p) => p.port));
  if (knownPorts) {
    for (const p of ports) if (!knownPorts.has(p.port)) notify(`🔌 Just plugged in: ${p.port} (${p.label})`);
  }
  knownPorts = now;
  renderDevices();
  $$(".port-select").forEach((s) => { if (document.activeElement !== s) fillPorts(s); });
  const flashPort = $("#f-port");
  const usb = ports.filter((p) => p.usb);
  if (!flashPort.value && usb.length === 1) { flashPort.value = usb[0].port; preview(); }
}

// ------------------------------------------------------------------- panes

let panes = load("panes", [{ type: "serial", port: "", baud: 115200 }]);
const views = new Map();
let nextId = Date.now();

const savePanes = () => store("panes", panes);

function channelOf(pane) {
  return pane.type === "serial" ? pane.port : pane.channel;
}

function buildPane(pane) {
  const log = el("div", { className: "log" });
  const bar = el("div", { className: "pane-bar" });
  const root = el("div", { className: "pane" }, bar);
  const view = { root, log, filter: "", errorsOnly: false, paused: false, follow: true, held: [], isOpen: false };
  const button = (label, title, onclick) => el("button", { textContent: label, title, onclick });

  const applyFilter = (row) => {
    let pattern = null;
    try { pattern = view.filter ? new RegExp(view.filter, "i") : null; } catch { /* half-typed regex */ }
    const important = ["error", "warn", "crash", "fail"].includes(row.dataset.level);
    row.hidden = (view.errorsOnly && !important) || (pattern !== null && !pattern.test(row.dataset.plain));
  };
  view.add = (event) => {
    if (event.kind === "raw") return view.raw?.(fromBase64(event.text));
    const row = logLine(event);
    // Replies to the power view's own queries stay out of the log.
    if (event.kind === "line" && view.power?.feed(row.dataset.plain, row.dataset.level, Number(row.dataset.time))) return;
    applyFilter(row);
    if (view.paused) { view.held.push(row); if (view.held.length > MAX_LINES) view.held.shift(); }
    else if (view.follow) append(log, row);
    else append(log, row, false);
    const stamp = view.power && row.querySelector(".time");
    if (stamp) stamp.dataset.rel = view.power.relative(Number(row.dataset.time));
    view.count?.();
    if (event.kind === "line") view.plot?.feed(row.dataset.plain);
    const tip = TIPS.find(([pattern]) => pattern.test(row.dataset.plain));
    if (tip) showTip(tip[1]);
  };

  const tipText = el("span");
  const tipBox = el("div", { className: "tip", hidden: true }, tipText, button("✕", "Close", () => (tipBox.hidden = true)));
  const showTip = (text) => { tipText.textContent = "💡 " + text; tipBox.hidden = false; };

  if (pane.type === "serial") {
    const port = el("select", { className: "port-select" });
    port.dataset.want = pane.port;
    fillPorts(port);
    const baud = el("select");
    const rates = BAUDS.includes(pane.baud) ? BAUDS : [...BAUDS, pane.baud];
    for (const b of rates) baud.append(el("option", { value: b, textContent: b }));
    baud.append(el("option", { value: "other", textContent: "Other…" }));
    baud.value = pane.baud;
    view.connect = () =>
      attempt(api("/api/serial/open", { port: port.value, baud: Number(baud.value) }).then(() => view.setOpen(true)));
    view.setPort = (value) => { port.value = value; port.onchange(); };
    const connect = button("Connect", "Open / close the port", () => {
      if (!port.value) return notify("Choose a port first");
      if (view.isOpen) return attempt(api("/api/serial/close", { port: port.value }).then(() => view.setOpen(false)));
      view.connect();
    });
    view.setOpen = (open) => {
      view.isOpen = open;
      connect.textContent = open ? "● Open" : "Connect";
      connect.classList.toggle("on", open);
    };
    view.plot = makePlot();
    view.power = makePower(
      (data) => api("/api/serial/send", { port: pane.port, data }).catch(() => {}),
      () => view.isOpen,
      (time) => jumpTo(log, time),
      (text, time) => view.add({ kind: "line", text, time: time / 1000 }));
    log.onclick = (e) => {
      const row = e.target.closest("[data-time]");
      // A text selection is a copy, not a jump.
      if (!row || view.power.node.hidden || String(getSelection())) return;
      highlight(log, row);
      view.power.mark(Number(row.dataset.time));
    };
    port.onchange = () => { pane.port = port.value; view.setOpen(false); log.replaceChildren(); view.power.clear(); view.clearRaw(); savePanes(); };
    baud.onchange = async () => {
      if (baud.value === "other") {
        const value = Number(await askText("Baud rate:"));
        if (!Number.isInteger(value) || value < 50 || value > 20000000) { baud.value = pane.baud; return; }
        baud.insertBefore(el("option", { value, textContent: value }), baud.lastChild);
        baud.value = value;
      }
      pane.baud = Number(baud.value); savePanes();
      if (view.isOpen) attempt(api("/api/serial/open", { port: port.value, baud: pane.baud }));
    };
    // Full terminal: keys go straight to the board, for shells, vi and top.
    const screen = makeTerm(queued((data) => api("/api/serial/send", { port: pane.port, data })));
    screen.node.hidden = true;
    view.screen = screen;
    view.raw = (bytes) => screen.write(bytes);
    view.clearRaw = () => screen.clear();
    const full = button("⌨ Terminal", "Full terminal: type directly, works with vi, top, Tab, Ctrl+C", () => {
      const on = full.classList.toggle("on");
      screen.node.hidden = !on;
      log.hidden = on;
      if (on) screen.focus();
    });
    bar.append(port, baud, connect, full,
      button("Reset", "Reset the board through RTS", () => attempt(api("/api/serial/reset", { port: port.value }))));
  } else {
    const select = el("select");
    const command = el("input", { value: pane.command || "", placeholder: "command…", size: 28 });
    const port = el("select", { className: "port-select", title: "Value for {port}" });
    port.dataset.want = pane.port || "";
    fillPorts(port);
    const dir = el("input", { value: pane.dir || "", placeholder: "project folder {dir}", size: 18 });
    view.fillPresets = () => {
      select.replaceChildren(el("option", { value: "", textContent: "★ Saved commands" }),
        ...presets.map((p, i) => el("option", { value: i, textContent: p.name })));
    };
    view.fillPresets();
    const remember = () => Object.assign(pane, { command: command.value, port: port.value, dir: dir.value }) && savePanes();
    select.onchange = () => { if (select.value !== "") { command.value = presets[select.value].command; remember(); } };
    const run = () => {
      remember();
      attempt(api("/api/command", { channel: pane.channel, command: command.value, port: port.value, dir: dir.value }));
    };
    command.onchange = port.onchange = dir.onchange = remember;
    command.onkeydown = (e) => { if (e.key === "Enter") run(); };
    bar.append(select, command, port, dir,
      button("▶ Run", "Run the command", run),
      button("■", "Stop", () => attempt(api("/api/stop", { channel: pane.channel }))),
      button("★ Save", "Save this command", async () => {
        if (!command.value) return notify("Enter a command first");
        const name = await askText("Name for this command:");
        if (!name) return;
        presets = [...presets.filter((p) => p.name !== name), { name, command: command.value }];
        attempt(api("/api/presets", { presets }).then(() => views.forEach((v) => v.fillPresets?.())));
      }),
      button("🗑", "Delete the selected command", async () => {
        const index = select.value;
        if (index === "" || !(await ask(`Delete the command "${presets[index].name}"?`, { danger: true }))) return;
        presets.splice(Number(index), 1);
        attempt(api("/api/presets", { presets }).then(() => views.forEach((v) => v.fillPresets?.())));
      }));
  }

  const filter = el("input", { placeholder: "filter (regex)", size: 10, className: "push" });
  filter.oninput = () => { view.filter = filter.value; $$(":scope > div", log).forEach(applyFilter); view.count?.(); };
  const errors = button("Errors", "Show only errors / warnings", () => {
    view.errorsOnly = errors.classList.toggle("on");
    $$(":scope > div", log).forEach(applyFilter);
    view.count?.();
  });
  const pause = button("⏸", "Pause log scrolling", () => {
    view.paused = pause.classList.toggle("on");
    if (!view.paused) view.held.splice(0).forEach((row) => append(log, row));
  });
  if (view.plot) {
    const toggle = button("📈", "Chart values from the log (e.g. temp=27.4)", () => {
      view.plot.node.hidden = !toggle.classList.toggle("on");
      view.plot.draw();
    });
    const supply = button("⚡", "Power chart: voltage / current", () => {
      const on = supply.classList.toggle("on");
      view.power.toggle(on);
      // With the chart open, filtering and scrolling belong to the log under it.
      root.classList.toggle("chart-on", on);
      if (on) {
        if (view.paused) pause.click();
        view.dockTools.append(filter, errors);
        view.setFollow(true);
      } else {
        view.follow = true;
        bar.insertBefore(filter, toggle);
        bar.insertBefore(errors, pause);
      }
    });
    bar.append(filter, toggle, supply, errors, pause);
  } else bar.append(filter, errors, pause);
  bar.append(
    button("⌫", "Clear the screen", () => { log.replaceChildren(); view.clearRaw?.(); }),
    button("⤓", "Save the log to a file", () => {
      const text = $$(":scope > div", log).map((r) => r.textContent).join("\n");
      download(`log-${new Date().toISOString().slice(0, 19).replaceAll(":", "-")}.txt`, text);
    }),
    button("⛶", "Maximise / restore", () => root.classList.toggle("max")),
    button("✕", "Close the pane", () => {
      if (pane.type === "serial" && view.isOpen && !panes.some((p) => p !== pane && p.port === pane.port))
        attempt(api("/api/serial/close", { port: pane.port }));
      panes = panes.filter((p) => p !== pane);
      views.delete(pane);
      root.remove();
      savePanes();
      arrange();
      renderDevices();
    }));

  root.append(tipBox);
  if (view.plot) {
    const body = makeSplitView(view, log);
    root.append(view.plot.node, body);
  } else root.append(log);
  if (pane.type === "serial") {
    const input = el("input", { placeholder: "send to the device… (↑ for history)" });
    const ending = el("select");
    for (const [label, value] of [["CRLF", "\r\n"], ["LF", "\n"], ["CR", "\r"], ["None", ""]])
      ending.append(el("option", { value, textContent: label }));
    const sent = [];
    let at = 0;
    input.onkeydown = (e) => {
      if (e.key === "Enter") {
        attempt(api("/api/serial/send", { port: pane.port, data: input.value + ending.value }));
        sent.push(input.value); at = sent.length; input.value = "";
      } else if (e.key === "ArrowUp" && at > 0) { e.preventDefault(); input.value = sent[--at]; }
      else if (e.key === "ArrowDown" && at < sent.length) { input.value = sent[++at] ?? ""; }
    };
    root.append(makeMacros(input, (text) =>
      attempt(api("/api/serial/send", { port: pane.port, data: text + ending.value }))),
      el("div", { className: "send" }, input, ending,
        ...[["Ctrl+C", "\x03", "Interrupt the running command"], ["Ctrl+D", "\x04", "Exit / end of input"],
          ["Ctrl+Z", "\x1a", "Suspend the process"], ["Tab", "\t", "Send the typed text with Tab"], ["Esc", "\x1b", "Send Esc"]]
          .map(([label, code, title]) => button(label, title, () => {
            const typed = code === "\t" ? input.value : "";
            if (typed) input.value = "";
            attempt(api("/api/serial/send", { port: pane.port, data: typed + code }));
          }))));
  }
  views.set(pane, view);
  $("#grid").append(root);
}

function arrange() {
  $("#empty").hidden = panes.length > 0;
  const chosen = load("cols", 0);
  const auto = panes.length <= 1 ? 1 : panes.length <= 4 ? 2 : 3;
  sizeColumns(chosen || auto);
  $$("[data-cols]").forEach((b) => b.classList.toggle("primary", Number(b.dataset.cols) === chosen));
}

function addPane(pane) {
  panes.push(pane);
  buildPane(pane);
  savePanes();
  arrange();
}

$("#add-serial").onclick = () => addPane({ type: "serial", port: "", baud: 115200 });
$("#add-command").onclick = () => addPane({ type: "command", channel: "cmd-" + nextId++ });
$$("[data-cols]").forEach((b) => (b.onclick = () => { store("cols", Number(b.dataset.cols)); arrange(); }));

// ---------------------------------------------------------------- resizing

// Call `move` with the pointer while `handle` is held, `done` on release.
function draggable(handle, move, done) {
  handle.onpointerdown = (e) => {
    e.preventDefault();
    handle.setPointerCapture(e.pointerId);
    handle.classList.add("held");
    handle.onpointermove = move;
    handle.onpointerup = handle.onpointercancel = () => {
      handle.onpointermove = handle.onpointerup = handle.onpointercancel = null;
      handle.classList.remove("held");
      done?.();
    };
  };
}

const clamp = (value, low, high) => Math.min(Math.max(value, low), high);

// Chart and log side by side on a wide pane, stacked on a narrow one.
function makeSplitView(view, log) {
  const handle = el("div", { className: "splitter", title: "Drag to resize · double-click to reset" });
  // The log sits in its own dock, with its tools above it while the chart is open.
  const tools = el("span", { className: "dock-tools" });
  const follow = el("button", { textContent: "⤓ Follow", title: "Scroll to the newest line", className: "on" });
  const count = el("span", { className: "dock-count" });
  const place = el("button", { textContent: "⇆ Position", title: "Move the log: bottom / right", className: "end", onclick: () => view.flip() });
  const head = el("div", { className: "dock-head" }, el("span", { textContent: "Log" }), tools, follow, count, place);
  const dock = el("div", { className: "log-dock" }, head, log, view.screen.node);
  const body = el("div", { className: "split-view" }, view.power.node, handle, dock);
  view.dockTools = tools;
  view.setFollow = (on) => {
    view.follow = on;
    follow.classList.toggle("on", on);
    if (on) log.scrollTop = log.scrollHeight;
  };
  follow.onclick = () => view.setFollow(!view.follow);
  log.addEventListener("scroll", () => {
    const bottom = log.scrollHeight - log.scrollTop - log.clientHeight < 40;
    if (bottom !== view.follow) { view.follow = bottom; follow.classList.toggle("on", bottom); }
  });
  let counting = false;
  view.count = () => {
    if (counting) return;
    counting = true;
    requestAnimationFrame(() => {
      counting = false;
      count.textContent = `${$$(":scope > div:not([hidden])", log).length} lines`;
    });
  };
  let direction = load("split-dir", null);
  const apply = () => {
    const row = direction === "row";
    body.classList.toggle("sided", row);
    body.style.setProperty("--chart", `${load(row ? "split-row" : "split-column", row ? 60 : 64)}%`);
  };
  view.flip = () => {
    direction = body.classList.contains("sided") ? "column" : "row";
    store("split-dir", direction);
    apply();
  };
  draggable(handle, (e) => {
    const box = body.getBoundingClientRect();
    const row = body.classList.contains("sided");
    const share = row ? (e.clientX - box.left) / box.width : (e.clientY - box.top) / box.height;
    store(row ? "split-row" : "split-column", Math.round(clamp(share * 100, 25, 80)));
    apply();
  });
  handle.ondblclick = () => { localStorage.removeItem("split-row"); localStorage.removeItem("split-column"); apply(); };
  new ResizeObserver(apply).observe(body);
  return body;
}

// Pane columns share the grid by weight; drag a pane's right edge to change it.
function sizeColumns(count) {
  const grid = $("#grid");
  const key = "widths-" + count;
  let widths = load(key, Array(count).fill(1));
  const apply = () => (grid.style.gridTemplateColumns = widths.map((w) => `minmax(0, ${w}fr)`).join(" "));
  apply();
  [...grid.children].forEach((pane, n) => {
    pane.querySelector(":scope > .col-grip")?.remove();
    const column = n % count;
    if (column === count - 1) return;
    const grip = el("div", { className: "col-grip", title: "Drag to resize · double-click to split evenly" });
    draggable(grip, (e) => {
      const unit = grid.clientWidth / widths.reduce((a, b) => a + b, 0);
      const pair = widths[column] + widths[column + 1];
      const least = Math.min(260 / unit, pair / 2);
      widths[column] = clamp((e.clientX - pane.getBoundingClientRect().left) / unit, least, pair - least);
      widths[column + 1] = pair - widths[column];
      apply();
    }, () => store(key, widths));
    grip.ondblclick = () => { widths = Array(count).fill(1); store(key, widths); apply(); };
    pane.append(grip);
  });
}

function makeSidebarGrip() {
  const side = $("aside");
  const grip = el("div", { className: "splitter side-grip", title: "Drag to resize" });
  const width = load("side-width", null);
  if (width) side.style.setProperty("--side", `${width}px`);
  draggable(grip, (e) => {
    const next = Math.round(clamp(e.clientX, 150, 340));
    side.style.setProperty("--side", `${next}px`);
    store("side-width", next);
  });
  side.after(grip);
}
makeSidebarGrip();

// ------------------------------------------------------------------ events

function connectEvents() {
  const source = new EventSource("/api/events?token=" + encodeURIComponent(TOKEN));
  source.onmessage = (message) => {
    const event = JSON.parse(message.data);
    if (event.kind === "hello") {
      // The server replays its history, so start clean to avoid duplicates.
      views.forEach((v) => { v.log.replaceChildren(); v.plot?.clear(); v.power?.clear(); });
      $("#f-log").replaceChildren();
      $("#j-log").replaceChildren();
      $("#m-log").replaceChildren();
      $("#o-log").replaceChildren();
      return;
    }
    if (event.channel === "ssh" || event.channel.startsWith("linux")) return linuxEvent(event);
    if (event.channel === "flash") return flashEvent(event);
    if (event.channel === "project") return projectEvent(event);
    if (event.channel === "production" || event.channel === "ota") return toolEvent(event);
    if (event.kind === "done") return;
    views.forEach((view, pane) => {
      if (channelOf(pane) !== event.channel) return;
      view.add(event);
      if (event.kind === "status" && view.setOpen) {
        if (/^(Opened|Reconnected)/.test(event.text)) view.setOpen(true);
        if (/^Closed/.test(event.text)) view.setOpen(false);
      }
    });
  };
}

// ------------------------------------------------------------------- flash

let catalog;
let files = [];

function option(value, label) { return el("option", { value, textContent: label }); }

function chipOptions(select) {
  for (const [key, chip] of Object.entries(catalog.chips)) select.append(option(key, chip.label));
}

function defaultAddress(file) {
  const chip = catalog.chips[$("#f-chip").value];
  const name = file.name.toLowerCase();
  if (chip.family === "esp") {
    if (name.includes("bootloader")) return "0x" + chip.boot.toString(16);
    if (name.includes("partition")) return "0x8000";
    if (name.includes("ota_data")) return "0xe000";
    if (name.includes("merged") || name.includes("factory")) return "0x0";
    return "0x10000";
  }
  return "0x" + chip.base.toString(16).padStart(8, "0");
}

function chooseChip() {
  const chip = catalog.chips[$("#f-chip").value];
  const method = $("#f-method");
  method.replaceChildren(...chip.methods.map((key) => {
    const m = catalog.methods[key];
    return option(key, m.label + (m.installed ? "" : " — not installed"));
  }));
  const ready = chip.methods.find((key) => catalog.methods[key].installed);
  if (ready) method.value = ready;
  files.forEach((f) => { if (!f.edited) f.address = defaultAddress(f); });
  $("#f-recover").hidden = chip.family !== "nrf";
  $("#f-baud").parentElement.hidden = chip.family !== "esp";
  store("chip", $("#f-chip").value);
  renderFiles();
}

function renderFiles() {
  $("#f-files").replaceChildren(...files.map((f) => {
    const address = el("input", { value: f.address, title: "Flash address (only used for .bin)" });
    address.hidden = !f.name.toLowerCase().endsWith(".bin");
    address.oninput = () => { f.address = address.value; f.edited = true; preview(); };
    return el("div", { className: "file" },
      el("span", { textContent: `${f.name} (${(f.size / 1024).toFixed(1)} KB)`, title: f.name }),
      address,
      el("button", { textContent: "✕", onclick: () => { files = files.filter((x) => x !== f); renderFiles(); } }));
  }));
  preview();
}

const flashBody = (action) => ({
  chip: $("#f-chip").value, method: $("#f-method").value, port: $("#f-port").value,
  baud: Number($("#f-baud").value), action,
  files: files.map((f) => ({ id: f.id, address: f.address })),
});

let previewCount = 0;
async function preview() {
  const mine = ++previewCount;
  const box = $("#f-warnings");
  try {
    const data = await api("/api/flash/preview", flashBody("flash"));
    if (mine !== previewCount) return;
    box.replaceChildren(...data.warnings.map((w) => el("div", { className: "warn", textContent: "⚠ " + w })));
    if (data.problem) box.append(el("div", { className: "hint", textContent: data.problem }));
    $("#f-preview").textContent = data.commands.join("\n");
  } catch (error) {
    if (mine !== previewCount) return;
    box.replaceChildren(el("div", { className: "hint", textContent: error.message }));
    $("#f-preview").textContent = "";
  }
}

async function runFlash(action) {
  try {
    if (action === "flash") {
      const { warnings } = await api("/api/flash/preview", flashBody(action));
      if (warnings.length && !(await ask("Warnings:\n\n" + warnings.join("\n") + "\n\nFlash anyway?", { danger: true }))) return;
    }
    if (action === "erase" && !(await ask("Erase ALL flash on the chip? This cannot be undone.", { danger: true }))) return;
    if (action === "recover" && !(await ask("Recover erases all flash and the UICR. This cannot be undone. Continue?", { danger: true }))) return;
    $("#f-log").replaceChildren();
    $("#f-progress").removeAttribute("value");
    await api("/api/flash/run", flashBody(action));
  } catch (error) {
    $("#f-progress").value = 0;
    notify("⚠ " + error.message);
  }
}

function flashEvent(event) {
  const bar = $("#f-progress");
  if (event.kind === "done") { bar.value = event.text === "ok" ? 100 : 0; return; }
  const percent = event.text.match(/\((\d{1,3}) ?%\)|(\d{1,3}(?:\.\d+)?)%/);
  if (percent) bar.value = Number(percent[1] ?? percent[2]);
  append($("#f-log"), logLine(event));
  const tip = TIPS.find(([pattern]) => pattern.test(event.text));
  if (tip && event.kind === "line") append($("#f-log"), el("div", { className: "lv-warn", textContent: "💡 " + tip[1] }));
}

async function upload(file) {
  const response = await fetch("/api/upload?name=" + encodeURIComponent(file.name), {
    method: "POST", headers: { "X-Token": TOKEN }, body: file,
  });
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

// An ESP image names the chip it was built for, so select that one.
function chooseChipOf(info) {
  if (info.chip_id == null) return;
  const found = Object.entries(catalog.chips).find(([, chip]) => chip.chip_id === info.chip_id);
  if (!found || $("#f-chip").value === found[0]) return;
  $("#f-chip").value = found[0];
  chooseChip();
  notify(`${info.name}: built for ${found[1].label}, chip changed`);
}

async function addFiles(list) {
  for (const file of list) {
    try {
      const info = await upload(file);
      files = files.filter((f) => f.name !== info.name);
      files.push({ ...info, address: defaultAddress(info) });
      chooseChipOf(info);
    } catch (error) { notify("⚠ " + error.message); }
  }
  renderFiles();
}

const drop = $("#drop");
drop.onclick = () => $("#f-file").click();
$("#f-file").onclick = (e) => e.stopPropagation();
$("#f-file").onchange = (e) => { addFiles([...e.target.files]); e.target.value = ""; };
drop.ondragover = (e) => { e.preventDefault(); drop.classList.add("over"); };
drop.ondragleave = () => drop.classList.remove("over");
drop.ondrop = (e) => { e.preventDefault(); drop.classList.remove("over"); addFiles([...e.dataTransfer.files]); };
$("#f-chip").onchange = chooseChip;
$("#f-method").onchange = $("#f-port").onchange = $("#f-baud").onchange = preview;
$("#f-go").onclick = () => runFlash("flash");
$("#f-stop").onclick = () => attempt(api("/api/stop", { channel: "flash" }));
$$("[data-action]").forEach((b) => (b.onclick = () => runFlash(b.dataset.action)));

// --------------------------------------------------------------- partition

// `offset` is filled in by layoutOffsets() unless the user typed one (`fixed`).
let parts = [];
let picked = 0, layoutText = "", layoutRequest = 0;

function parseSize(text) {
  const match = String(text).trim().match(/^(0x[0-9a-f]+|\d+(?:\.\d+)?)\s*([km])?b?$/i);
  if (!match) return NaN;
  const unit = { k: 1024, m: 1048576 }[(match[2] || "").toLowerCase()] || 1;
  return Math.round(Number(match[1]) * unit);
}
const hex = (n) => "0x" + n.toString(16).toUpperCase();
const sizeText = (b) =>
  b >= 1048576 ? `${+(b / 1048576).toFixed(2)} MB` : `${+(b / 1024).toFixed(1)} KB`;

const layoutChip = () => catalog.chips[$("#p-chip").value];
const flashSize = () => Number($("#p-flash").value) || layoutChip().flash;

// Where a partition goes when its offset is left blank.
function nextOffset(part, end) {
  const family = layoutChip().family;
  const align = family === "esp" ? (part.type === "app" ? 0x10000 : 0x1000) : family === "nrf" ? 0x1000 : 1;
  return Math.ceil(end / align) * align;
}
const firstOffset = () => (layoutChip().family === "esp" ? 0x9000 : layoutChip().base);

function layoutOffsets() {
  let end = firstOffset();
  for (const p of parts) {
    p.offset = p.fixed ?? nextOffset(p, end);
    end = p.offset + p.size;
  }
}

function chooseLayoutChip() {
  const chip = layoutChip();
  $("#p-template").replaceChildren(...Object.keys(chip.templates).map((name) => option(name, name)));
  // Only ESP modules come in several flash sizes under one chip name.
  const sizes = chip.family === "esp" ? [...new Set([chip.flash, 4 << 20, 8 << 20, 16 << 20])].sort((x, y) => x - y) : [chip.flash];
  $("#p-flash").replaceChildren(...sizes.map((n) => option(n, sizeText(n))));
  $("#p-flash").value = chip.flash;
  $("#p-flash-box").hidden = chip.family !== "esp";
  chooseTemplate();
}

function chooseTemplate() {
  let end = firstOffset();
  parts = structuredClone(layoutChip().templates[$("#p-template").value]).map((p) => {
    if (p.offset !== nextOffset(p, end)) p.fixed = p.offset;
    end = p.offset + p.size;
    return p;
  });
  picked = 0;
  renderParts();
}

function pickPart(index) {
  picked = index;
  $$("#p-rows tr").forEach((row, n) => row.classList.toggle("on", n === index));
  $$("#p-map [data-part], #p-output [data-part]").forEach((node) =>
    node.classList.toggle("on", Number(node.dataset.part) === index));
}

function partRow(p, index) {
  const cell = (key, value, commit) => {
    const input = el("input", { value, className: "p-" + key });
    input.onchange = () => commit(input);
    return el("td", {}, input);
  };
  const number = (input, apply) => {
    const value = parseSize(input.value);
    if (Number.isNaN(value)) { notify("⚠ Invalid value: " + input.value); return renderParts(); }
    apply(value);
    input.value = hex(value);
    checkParts();
  };
  const type = el("select", {}, option("app", "app"), option("data", "data"), option("boot", "boot"));
  type.value = p.type;
  type.onchange = () => { p.type = type.value; checkParts(); };
  const remove = el("button", { textContent: "✕", title: "Delete", onclick: (e) => {
    e.stopPropagation();
    parts.splice(index, 1);
    picked = 0;
    renderParts();
  } });
  const row = el("tr", {},
    el("td", { className: "swatch" }, el("i")),
    cell("name", p.name, (input) => { p.name = input.value.trim(); checkParts(); }),
    el("td", {}, type),
    cell("subtype", p.subtype, (input) => { p.subtype = input.value.trim(); checkParts(); }),
    cell("offset", p.fixed === undefined ? "" : hex(p.fixed), (input) => {
      if (!input.value.trim()) { delete p.fixed; return checkParts(); }
      number(input, (value) => (p.fixed = value));
    }),
    cell("size", hex(p.size), (input) => number(input, (value) => (p.size = value))),
    el("td", { className: "num" }),
    el("td", {}, remove));
  row.onclick = row.onfocusin = () => pickPart(index);
  return row;
}

function renderParts() {
  $("#p-rows").replaceChildren(...parts.map(partRow));
  checkParts();
}

// Redraw everything that depends on the numbers, without touching what is being typed.
async function checkParts() {
  layoutOffsets();
  const key = $("#p-chip").value;
  const chip = layoutChip();
  const flash = flashSize();
  const mine = ++layoutRequest;
  let data;
  try {
    data = await api("/api/layout", { chip: key, parts, flash });
  } catch (error) { return notify("⚠ " + error.message); }
  if (mine !== layoutRequest) return;

  const bad = (p) => data.errors.some((e) =>
    e.startsWith(p.name + ":") || e === "Duplicate name: " + p.name || e.split(" overlaps ").includes(p.name));
  [...$("#p-rows").children].forEach((row, n) => {
    const p = parts[n];
    row.classList.toggle("bad", bad(p));
    row.querySelector(".swatch i").className = "k-" + p.type;
    row.querySelector(".p-offset").placeholder = hex(p.offset);
    row.querySelector(".num").textContent = sizeText(p.size);
  });

  const block = (size, name, className, index) => {
    const node = el("div", { className, title: `${name} · ${sizeText(size)}` },
      el("b", { textContent: name }), el("span", { textContent: sizeText(size) }));
    node.style.flexGrow = size;
    if (index !== undefined) { node.dataset.part = index; node.onclick = () => pickPart(index); }
    return node;
  };
  const blocks = [];
  let end = chip.base;
  for (const n of [...parts.keys()].sort((a, b) => parts[a].offset - parts[b].offset)) {
    const p = parts[n];
    if (p.offset > end) blocks.push(block(p.offset - end, chip.family === "esp" && end === chip.base ? "boot" : "free", "free"));
    blocks.push(block(p.size, p.name, bad(p) ? "k-bad" : "k-" + p.type, n));
    end = Math.max(end, p.offset + p.size);
  }
  const free = Math.max(0, chip.base + flash - end);
  if (free) blocks.push(block(free, "free", "free"));
  $("#p-map").replaceChildren(...blocks);
  $("#p-ruler").replaceChildren(...[0, 0.25, 0.5, 0.75, 1].map((f) => el("span", { textContent: hex(chip.base + flash * f) })));

  const used = parts.reduce((sum, p) => sum + p.size, 0);
  const apps = parts.filter((p) => p.type === "app").map((p) => p.size);
  const fact = (label, value, className = "") => el("span", {}, label, el("b", { textContent: value, className }));
  $("#p-usage").replaceChildren(
    fact("Flash", sizeText(flash)),
    fact("Allocated", `${sizeText(used)} · ${((used / flash) * 100).toFixed(1)}%`),
    fact("Free", sizeText(free), free ? "good" : ""),
    fact("Largest app", apps.length ? sizeText(Math.max(...apps)) : "—"),
    fact("Errors", data.errors.length, data.errors.length ? "error" : "good"));
  $("#p-errors").replaceChildren(...data.errors.map((e) => el("div", { textContent: "⚠ " + e })));

  // Partition lines of the file are in offset order, like the map.
  const order = [...parts.keys()].sort((a, b) => parts[a].offset - parts[b].offset);
  layoutText = data.text;
  let seen = 0;
  $("#p-output").replaceChildren(...data.text.trimEnd().split("\n").map((text) => {
    const line = el("span", { textContent: text });
    const entry = chip.family === "esp" ? !text.startsWith("#") : text.includes("ORIGIN");
    if (entry) {
      const index = order[seen++];
      line.dataset.part = index;
      line.onclick = () => pickPart(index);
    } else line.className = "note";
    return line;
  }));
  $("#p-filename").textContent = data.filename;
  $("#p-download").disabled = data.errors.length > 0;
  pickPart(picked);
}

$("#p-chip").onchange = chooseLayoutChip;
$("#p-template").onchange = chooseTemplate;
$("#p-flash").onchange = checkParts;
$("#p-add").onclick = () => {
  const esp = layoutChip().family === "esp";
  parts.push({ name: "new" + parts.length, type: "data", subtype: esp ? "spiffs" : "", offset: 0, size: 0x1000 });
  picked = parts.length - 1;
  renderParts();
};
$("#p-fill").onclick = () => {
  if (!parts.length) return;
  const last = parts.reduce((a, b) => (b.offset > a.offset ? b : a));
  const room = layoutChip().base + flashSize() - last.offset;
  if (room <= 0) return notify("No free space left");
  last.size = room;
  renderParts();
};
$("#p-download").onclick = () => download($("#p-filename").textContent, layoutText);
$("#p-copy").onclick = () =>
  navigator.clipboard.writeText(layoutText).then(() => notify("Copied"), () => notify("⚠ Could not copy"));

function download(name, text) {
  attempt(api("/api/save", { name, text }).then((d) => notify("Saved to " + d.path)));
}

// ------------------------------------------------------------------- debug

let elf = null;
$("#d-elf").onchange = (e) => {
  const file = e.target.files[0];
  elf = null;
  if (file) attempt(upload(file).then((info) => { elf = info.id; notify("Loaded " + info.name); }));
};
$("#d-decode").onclick = () =>
  attempt(api("/api/decode", { text: $("#d-text").value, elf }).then((d) => ($("#d-out").textContent = d.report)));
$("#d-size").onclick = () =>
  attempt(api("/api/size", { elf }).then((d) => {
    const kb = (n) => (n / 1024).toFixed(1) + " KB";
    $("#d-out").textContent = `Flash (text+data): ${kb(d.flash)}\nRAM (data+bss):    ${kb(d.ram)}\n\n${d.sections}`;
  }));
$("#c-num").oninput = (e) => {
  const n = parseSize(e.target.value);
  $("#c-out").textContent = Number.isNaN(n) ? "" :
    `Hex: ${hex(n)}\nDec: ${n}\nBin: ${n.toString(2)}\nKB:  ${n / 1024}\nSet bits: ${[...n.toString(2)].reverse().map((b, i) => (b === "1" ? i : null)).filter((i) => i !== null).join(", ")}`;
};

// -------------------------------------------------------------------- boot

function showTab(name) {
  $$("nav button").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
  $$(".tab").forEach((t) => t.classList.toggle("active", t.id === name));
  store("tab", name);
}
$$("nav button").forEach((b) => (b.onclick = () => showTab(b.dataset.tab)));

(async function start() {
  try {
    [catalog, { presets }] = await Promise.all([api("/api/chips"), api("/api/presets")]);
    panes.forEach(buildPane);
    arrange();
    await refreshPorts();
    // Reflect ports that stayed open on the server across a page reload.
    views.forEach((view, pane) => {
      if (pane.type === "serial" && ports.some((p) => p.port === pane.port && p.open)) view.setOpen(true);
    });
    chipOptions($("#f-chip"));
    chipOptions($("#p-chip"));
    $("#f-chip").value = load("chip", "esp32");
    chooseChip();
    chooseLayoutChip();
    showTab(load("tab", "project"));
    startFeatures();
    startTools();
    startLinux();
    connectEvents();
    setInterval(() => {
      // Nothing to refresh while the window is hidden.
      if (!document.hidden) refreshPorts().catch(() => notify("Lost the connection to the server. Restart FW Deck and reload the page"));
    }, 3000);
  } catch (error) {
    notify("⚠ " + error.message);
  }
})();
