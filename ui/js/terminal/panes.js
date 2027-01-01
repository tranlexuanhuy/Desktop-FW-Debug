"use strict";
// Serial and command panes of the Terminal tab.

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
