"use strict";
// Project integration, device sidebar, serial plot, quick send and command palette.

// ----------------------------------------------------------------- devices

function openDevice(port) {
  showTab("monitor");
  let pane = panes.find((p) => p.type === "serial" && p.port === port);
  if (!pane) {
    pane = panes.find((p) => p.type === "serial" && !p.port);
    if (!pane) { addPane({ type: "serial", port: "", baud: 115200 }); pane = panes.at(-1); }
    views.get(pane).setPort(port);
  }
  views.get(pane).connect();
}

function renderDevices() {
  const items = ports.map((p) => {
    const open = [...views].some(([pane, view]) => pane.port === p.port && view.isOpen);
    const name = p.port === "demo" ? "Demo" : p.port.replace("/dev/cu.", "");
    const dot = el("span", { className: "dot" + (p.owner ? " busy" : open || p.open ? " on" : "") });
    const note = p.owner ? "Held by " + p.owner : p.label;
    return el("button", { className: "device", title: "Open a terminal for " + p.port, onclick: () => openDevice(p.port) },
      dot, el("div", {}, el("b", { textContent: name }), el("small", { textContent: note })));
  });
  if (!ports.some((p) => p.usb)) items.unshift(el("small", { className: "hint", textContent: "No USB board found yet." }));
  $("#devices").replaceChildren(...items);
}

// ----------------------------------------------------------------- project

let current = null;
let afterBuild = null;

async function openProject(dir, env) {
  const info = await api("/api/project", { dir, env });
  current = info;
  const recent = [info.dir, ...load("recent", []).filter((d) => d !== info.dir)].slice(0, 5);
  store("recent", recent);
  renderRecent();
  $("#j-dir").value = info.dir;
  $("#j-card").hidden = false;
  $("#j-name").textContent = info.name;
  $("#j-type").textContent = info.type;
  $("#j-chip").textContent = info.chip ? catalog.chips[info.chip].label : "chip not recognised";
  $("#j-env-box").hidden = info.envs.length < 2;
  $("#j-env").replaceChildren(...info.envs.map((e) => option(e, e)));
  if (info.env) $("#j-env").value = info.env;
  $("#j-build").disabled = $("#j-build-flash").disabled = !info.build;
  $("#j-clean").disabled = !info.clean;
  $("#j-flash").disabled = !info.files.length;
  $("#j-files").replaceChildren(...(info.files.length
    ? info.files.map((f) => el("div", { textContent: `${f.address || "(address built in)"}  ${f.name}  ${(f.size / 1024).toFixed(1)} KB` }))
    : [el("div", { textContent: "No build files yet. Press Build first." })]));
  if (info.elf) { elf = info.elf.id; $("#d-elf").title = info.elf.path; }
  showSizes(info);
  return info;
}

function renderRecent() {
  const recent = load("recent", []);
  $("#j-recent").replaceChildren(...(recent.length ? [el("span", { className: "hint", textContent: "Recent:" })] : []),
    ...recent.map((dir) => el("button", { textContent: dir.split("/").pop(), title: dir, onclick: () => attempt(openProject(dir)) })));
}

// Copy the project's outputs into the flash tab so the usual checks apply.
function loadIntoFlash() {
  if (!current.files.length) throw new Error("No firmware files yet, build first");
  if (current.chip) { $("#f-chip").value = current.chip; chooseChip(); }
  else notify("Chip not recognised, choose it in the Flash tab");
  files = current.files.map((f) => ({ ...f, address: f.address || defaultAddress(f), edited: true }));
  renderFiles();
  showTab("flash");
}

async function flashProject() {
  await openProject(current.dir, current.env);
  loadIntoFlash();
  const chip = catalog.chips[$("#f-chip").value];
  if (!current.chip) return;
  if (chip.family === "esp" && !$("#f-port").value) return notify("Choose a port, then press Flash");
  await runFlash("flash");
}

async function runProject(command, then) {
  $("#j-log").replaceChildren();
  afterBuild = then;
  await api("/api/command", { channel: "project", command, dir: current.dir });
}

function projectEvent(event) {
  const log = $("#j-log");
  if (event.kind !== "done") return append(log, logLine(event));
  const next = afterBuild;
  afterBuild = null;
  if (!current) return;
  if (event.text !== "ok") return notify("⚠ The command failed, see the log below");
  attempt(next ? next() : openProject(current.dir, current.env));
}

$("#j-pick").onclick = () => attempt(api("/api/pick-folder", {}).then(({ dir }) => dir && openProject(dir)));
$("#j-dir").onkeydown = (e) => { if (e.key === "Enter") attempt(openProject(e.target.value.trim())); };
$("#j-env").onchange = (e) => attempt(openProject(current.dir, e.target.value));
// Commands arrive fully quoted from the server, so no placeholders are left to fill.
$("#j-build").onclick = () => attempt(runProject(current.build));
$("#j-clean").onclick = () => attempt(runProject(current.clean));
$("#j-build-flash").onclick = () => attempt(runProject(current.build, flashProject));
$("#j-flash").onclick = () => attempt(flashProject());
$("#j-stop").onclick = () => { afterBuild = null; attempt(api("/api/stop", { channel: "project" })); };
$("#j-monitor").onclick = () => {
  const usb = ports.filter((p) => p.usb);
  if (usb.length === 1) return openDevice(usb[0].port);
  showTab("monitor");
  notify(usb.length ? "Click a device in the left column" : "No USB board found yet");
};

// -------------------------------------------------------------------- plot

const SERIES = ["#4f8cff", "#5ddc8a", "#ffd166", "#ff6b6b", "#d69cff", "#56d4dd"];
const POINTS = 200;

function parseValues(line) {
  if (/^\s*-?\d+(\.\d+)?(\s*[,;\t]\s*-?\d+(\.\d+)?)+\s*$/.test(line))
    return line.split(/[,;\t]/).map((v, i) => ["ch" + (i + 1), Number(v)]);
  // name=value or name:value; the lookahead skips hex (0x13) and IP addresses.
  return [...line.matchAll(/\b([A-Za-z_]\w*)\s*[=:]\s*(-?\d+(?:\.\d+)?)(?!\.?\d|x)/g)]
    .map((m) => [m[1], Number(m[2])]);
}

function makePlot() {
  const canvas = el("canvas");
  const legend = el("div", { className: "legend" });
  const node = el("div", { className: "plot", hidden: true }, legend, canvas);
  const series = new Map();
  let tick = 0;
  let queued = false;

  function draw() {
    queued = false;
    if (node.hidden) return;
    const width = (canvas.width = canvas.clientWidth * devicePixelRatio);
    const height = (canvas.height = canvas.clientHeight * devicePixelRatio);
    const ctx = canvas.getContext("2d");
    const shown = [...series.values()].filter((s) => !s.off);
    const all = shown.flatMap((s) => s.points.filter((p) => p[0] > tick - POINTS).map((p) => p[1]));
    ctx.font = `${10 * devicePixelRatio}px ui-monospace, monospace`;
    ctx.fillStyle = "#7d8597";
    if (!all.length) return ctx.fillText("Waiting for data like name=123 or 1,2,3", 8, height / 2);
    let low = Math.min(...all), high = Math.max(...all);
    if (low === high) { low -= 1; high += 1; }
    const y = (v) => height - 6 - ((v - low) / (high - low)) * (height - 18);
    const x = (t) => ((t - (tick - POINTS)) / POINTS) * width;
    for (const s of shown) {
      ctx.strokeStyle = ctx.fillStyle = s.colour;
      ctx.lineWidth = 1.5 * devicePixelRatio;
      ctx.beginPath();
      s.points.forEach(([t, v], i) => (i ? ctx.lineTo(x(t), y(v)) : ctx.moveTo(x(t), y(v))));
      ctx.stroke();
      const last = s.points.at(-1);
      ctx.fillRect(x(last[0]) - 3, y(last[1]) - 3, 6, 6);
    }
    ctx.fillStyle = "#7d8597";
    ctx.fillText(String(high), 4, 11 * devicePixelRatio);
    ctx.fillText(String(low), 4, height - 4);
  }

  function renderLegend() {
    legend.replaceChildren(...[...series].map(([name, s]) => {
      const swatch = el("i");
      swatch.style.background = s.colour;
      const item = el("button", { className: s.off ? "off" : "", title: "Hide / show" }, swatch, `${name} ${s.points.at(-1)[1]}`);
      item.onclick = () => { s.off = !s.off; renderLegend(); draw(); };
      return item;
    }));
  }

  return {
    node,
    draw,
    clear() { series.clear(); tick = 0; legend.replaceChildren(); draw(); },
    feed(line) {
      const values = parseValues(line);
      if (!values.length) return;
      tick++;
      for (const [name, value] of values) {
        let s = series.get(name);
        if (!s) {
          if (series.size >= SERIES.length) continue;
          s = { colour: SERIES[series.size], points: [], off: false };
          series.set(name, s);
        }
        s.points.push([tick, value]);
        if (s.points.length > POINTS) s.points.shift();
      }
      if (!queued && !node.hidden) {
        queued = true;
        requestAnimationFrame(() => { renderLegend(); draw(); });
      }
    },
  };
}

// -------------------------------------------------------------- quick send

const macroBars = new Set();

function makeMacros(input, send) {
  const bar = el("div", { className: "macros" });
  const render = () => {
    bar.replaceChildren(
      ...load("macros", ["help", "reboot", "AT"]).map((text) => el("button", {
        textContent: text,
        title: "Click to send. Right-click to delete.",
        onclick: () => send(text),
        oncontextmenu: (e) => {
          e.preventDefault();
          store("macros", load("macros", ["help", "reboot", "AT"]).filter((m) => m !== text));
          macroBars.forEach((redraw) => redraw());
        },
      })),
      el("button", {
        textContent: "+ button",
        title: "Save the send box text as a button",
        onclick: async () => {
          const text = input.value.trim() || (await askText("Command to save as a button:"));
          if (!text) return;
          store("macros", [...new Set([...load("macros", ["help", "reboot", "AT"]), text])]);
          macroBars.forEach((redraw) => redraw());
        },
      }));
  };
  macroBars.add(render);
  render();
  return bar;
}

// ----------------------------------------------------------------- palette

function paletteItems() {
  const tabs = $$("nav button").map((b) => ({ label: "Open tab " + b.textContent.trim(), run: () => showTab(b.dataset.tab) }));
  const devices = ports.map((p) => ({ label: `Connect ${p.port} (${p.label})`, run: () => openDevice(p.port) }));
  const commands = presets.map((p) => ({
    label: "Command: " + p.name,
    run: () => {
      showTab("monitor");
      addPane({ type: "command", channel: "cmd-" + nextId++, command: p.command, dir: current?.dir || "" });
      notify("Check the command, then press ▶ Run");
    },
  }));
  const projects = load("recent", []).map((d) => ({ label: "Project: " + d, run: () => { showTab("project"); attempt(openProject(d)); } }));
  return [...devices, ...projects, ...tabs, ...commands];
}

let matches = [];
let selected = 0;

function renderPalette() {
  const words = $("#palette-input").value.toLowerCase().split(/\s+/);
  matches = paletteItems().filter((item) => words.every((w) => item.label.toLowerCase().includes(w)));
  selected = Math.max(0, Math.min(selected, matches.length - 1));
  $("#palette-list").replaceChildren(...matches.map((item, i) =>
    el("button", { textContent: item.label, className: i === selected ? "on" : "", onclick: () => choose(i) })));
  $("#palette-list .on")?.scrollIntoView({ block: "nearest" });
}

function choose(index) {
  $("#palette").hidden = true;
  matches[index]?.run();
}

function openPalette() {
  $("#palette").hidden = false;
  $("#palette-input").value = "";
  selected = 0;
  renderPalette();
  $("#palette-input").focus();
}

$("#open-palette").onclick = openPalette;
$("#palette").onclick = (e) => { if (e.target.id === "palette") e.target.hidden = true; };
$("#palette-input").oninput = () => { selected = 0; renderPalette(); };
$("#palette-input").onkeydown = (e) => {
  if (e.key === "ArrowDown") { e.preventDefault(); selected++; renderPalette(); }
  else if (e.key === "ArrowUp") { e.preventDefault(); selected--; renderPalette(); }
  else if (e.key === "Enter") choose(selected);
};
document.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") { e.preventDefault(); openPalette(); }
  else if (e.key === "Escape") {
    $("#palette").hidden = true;
    $$(".pane.max").forEach((p) => p.classList.remove("max"));
  }
});

// ------------------------------------------------------------------- theme

function applyTheme(theme) { document.documentElement.dataset.theme = theme; }
applyTheme(load("theme", "dark"));
$("#theme").onclick = () => {
  const next = load("theme", "dark") === "dark" ? "light" : "dark";
  store("theme", next);
  applyTheme(next);
};

function startFeatures() {
  renderDevices();
  renderRecent();
  const last = load("recent", [])[0];
  if (last) openProject(last).catch(() => {});
}
