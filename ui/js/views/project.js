"use strict";
// Project tab: open, build, flash and size history.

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

async function showSizes(info) {
  const card = $("#j-sizes");
  card.hidden = true;
  if (!info.elf) return;
  let history;
  try {
    ({ history } = await api("/api/size/history", { dir: info.dir, elf: info.elf.id }));
  } catch (error) {
    return notify("⚠ Could not read the size: " + error.message);
  }
  if (current?.dir !== info.dir || !history.length) return;
  card.hidden = false;
  const kb = (n) => (n / 1024).toFixed(1) + " KB";
  const last = history.at(-1);
  const chip = catalog.chips[info.chip];
  $("#j-size-now").replaceChildren(...(chip ? [el("div", { className: "meter" },
    el("span", { textContent: "Flash" }),
    el("progress", { max: chip.flash, value: Math.min(last.flash, chip.flash) }),
    el("span", { textContent: `${kb(last.flash)} / ${kb(chip.flash)} (${((last.flash / chip.flash) * 100).toFixed(1)}%)` }))] : []));
  const delta = (now, before) => {
    if (before === undefined) return el("td", { textContent: "—" });
    const d = now - before;
    return el("td", { className: d > 0 ? "up" : d < 0 ? "down" : "", textContent: `${d > 0 ? "+" : ""}${d} B` });
  };
  const rows = history.map((h, i) => {
    const before = history[i - 1];
    return el("tr", {},
      el("td", { textContent: new Date(h.time * 1000).toLocaleString() }),
      el("td", { textContent: kb(h.flash) }), delta(h.flash, before?.flash),
      el("td", { textContent: kb(h.ram) }), delta(h.ram, before?.ram));
  });
  $("#j-size-rows").replaceChildren(...rows.reverse().slice(0, 8));
}

function startProject() {
  renderRecent();
  const last = load("recent", [])[0];
  if (last) openProject(last).catch(() => {});
}
