"use strict";
// Flash tab.

let files = [];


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
