"use strict";
// Build size history, production flashing, OTA and auto-reply.

// ------------------------------------------------------------ size history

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

// -------------------------------------------------------------- production

function toolEvent(event) {
  const log = $(event.channel === "ota" ? "#o-log" : "#m-log");
  if (event.kind === "done") return;
  append(log, logLine(event));
}

function productionSummary() {
  const chip = catalog.chips[$("#f-chip").value];
  const method = catalog.methods[$("#f-method").value];
  const list = files.length
    ? files.map((f) => `  ${f.name}${f.name.endsWith(".bin") ? " @ " + f.address : ""}`).join("\n")
    : "  (no files yet, press “Change files…”)";
  return `Chip: ${chip.label}\nMethod: ${method.label}\nFiles:\n${list}`;
}

let lastStatus = { armed: false };

function renderProduction(s) {
  lastStatus = s;
  $("#m-pass").textContent = s.passed;
  $("#m-fail").textContent = s.failed;
  $("#m-start").disabled = s.armed;
  $("#m-stop").disabled = !s.armed;
  $("#m-next").hidden = !s.armed || s.auto;
  $("#m-next").disabled = Boolean(s.busy);
  $("#m-state").textContent = s.busy ? `Flashing ${s.busy}… do not unplug the board` : s.armed ? (s.auto ? "Waiting for a board…" : "Ready") : "Not started";
  if (!s.armed) $("#m-config").textContent = productionSummary();
  $("#m-rows").replaceChildren(...[...s.rows].reverse().map((r) => el("tr", {},
    el("td", { textContent: r.time.slice(11) }),
    el("td", { textContent: r.device_id || "—" }),
    el("td", { textContent: r.port.replace("/dev/cu.", "") || "SWD" }),
    el("td", { className: r.result === "PASS" ? "good" : "error", textContent: r.result }),
    el("td", { textContent: r.seconds }))));
}

// Polling also tells the server the page is still open; it disarms otherwise.
async function pollProduction() {
  if (lastStatus.armed || $("#production").classList.contains("active"))
    renderProduction(await api("/api/production"));
}

$("#m-start").onclick = async () => {
  if (!files.length) return notify("⚠ Add files in the Flash tab first");
  if (!(await ask("Start batch flashing?\n\n" + productionSummary() + "\n\nEvery board plugged in from now on will have its firmware overwritten.", { danger: true }))) return;
  $("#m-log").replaceChildren();
  attempt(api("/api/production/start", flashBody("flash")).then(renderProduction));
};
$("#m-stop").onclick = () => attempt(api("/api/production/stop", {}).then(renderProduction));
$("#m-next").onclick = () => attempt(api("/api/production/next", {}).then(renderProduction));
$("#m-edit").onclick = () => showTab("flash");
$("#m-csv").onclick = () => attempt(api("/api/production/csv").then((d) => download("production.csv", d.text)));

// --------------------------------------------------------------------- OTA

const OTA_TEXT = {
  arduino: ["IP or .local name", "192.168.1.42", "The firmware on the device must call ArduinoOTA.handle(). Use the firmware.bin file."],
  http: ["URL", "http://192.168.1.42/update", "Sends the file as a form upload. The field name must match the code on the device. Password format: user:password."],
  ble: ["BLE name / address", "Zephyr", "The device needs MCUboot and SMP over BLE. Use the signed .bin file (zephyr.signed.bin). The new image runs as a trial; if it works, press Confirm."],
  udp: ["IP", "192.168.1.42", "The device needs MCUboot and SMP over UDP. Use the signed .bin file."],
};
let otaInfo;
let otaFile = null;

function chooseOta() {
  const method = $("#o-method").value;
  const [label, placeholder, help] = OTA_TEXT[method];
  $("#o-target-label").textContent = label;
  $("#o-target").placeholder = placeholder;
  $("#o-target").value = load("ota-" + method, "");
  $("#o-help").textContent = help;
  $("#o-discover").hidden = method !== "arduino";
  $("#o-password-box").hidden = !["arduino", "http"].includes(method);
  $("#o-field-box").hidden = method !== "http";
  $("#o-smp").hidden = !["ble", "udp"].includes(method);
  const tool = otaInfo.available[method];
  $("#o-missing").textContent = tool.installed ? "" : "Tool missing: " + tool.hint;
}

function runOta(action) {
  const method = $("#o-method").value;
  store("ota-" + method, $("#o-target").value);
  $("#o-log").replaceChildren();
  attempt(api("/api/ota", {
    method, action, file: otaFile, target: $("#o-target").value,
    password: $("#o-password").value, field: $("#o-field").value,
  }));
}

$("#o-method").onchange = chooseOta;
$("#o-file").onchange = (e) => {
  const file = e.target.files[0];
  otaFile = null;
  if (file) attempt(upload(file).then((info) => { otaFile = info.id; notify("Selected " + info.name); }));
};
$("#o-upload").onclick = () => {
  if (!otaFile) return notify("⚠ Choose a firmware file first");
  runOta("upload");
};
$("#o-state").onclick = () => runOta("state");
$("#o-confirm").onclick = async () => {
  if (await ask("Confirm the running image? After this MCUboot will not roll back to the old version.", { danger: true })) runOta("confirm");
};
$("#o-stop").onclick = () => attempt(api("/api/stop", { channel: "ota" }));
$("#o-discover").onclick = () => {
  notify("Searching for 3 seconds…");
  attempt(api("/api/ota/discover", {}).then(({ hosts }) => {
    $("#o-hosts").replaceChildren(...hosts.map((h) => option(h, h)));
    if (hosts.length) $("#o-target").value = hosts[0];
    notify(hosts.length ? "Found: " + hosts.join(", ") : "No ArduinoOTA device found");
  }));
};

// -------------------------------------------------------------- auto-reply

let rules = [];

function renderRules() {
  $("#r-rows").replaceChildren(...rules.map((rule) => {
    const enabled = el("input", { type: "checkbox", checked: rule.enabled, title: "On / off" });
    const pattern = el("input", { value: rule.pattern, placeholder: "when you see… (e.g. login:)" });
    const reply = el("input", { value: rule.reply, placeholder: "send… (e.g. admin)" });
    const regex = el("input", { type: "checkbox", checked: rule.regex });
    enabled.onchange = () => (rule.enabled = enabled.checked);
    pattern.oninput = () => (rule.pattern = pattern.value);
    reply.oninput = () => (rule.reply = reply.value);
    regex.onchange = () => (rule.regex = regex.checked);
    return el("div", { className: "rule" }, enabled, pattern, "→", reply,
      el("label", {}, regex, " regex"),
      el("button", { textContent: "✕", onclick: () => { rules = rules.filter((r) => r !== rule); renderRules(); } }));
  }));
  if (!rules.length) $("#r-rows").append(el("p", { className: "hint", textContent: "No rules yet." }));
}

const newRule = () => ({ pattern: "", reply: "", regex: false, enabled: true });
$("#open-rules").onclick = () => attempt(api("/api/autoreply").then((d) => {
  rules = d.rules.length ? d.rules : [newRule()];
  renderRules();
  $("#rules").showModal();
}));
$("#r-add").onclick = () => { rules.push(newRule()); renderRules(); };
$("#r-cancel").onclick = () => $("#rules").close();
$("#r-save").onclick = () => attempt(api("/api/autoreply", { rules: rules.filter((r) => r.pattern) }).then(() => {
  $("#rules").close();
  notify("Auto-reply rules saved");
}));

function startTools() {
  attempt(api("/api/ota").then((info) => {
    otaInfo = info;
    $("#o-method").replaceChildren(...Object.entries(info.methods).map(([k, label]) => option(k, label)));
    chooseOta();
  }));
  attempt(api("/api/production").then(renderProduction));
  setInterval(() => { if (!document.hidden) pollProduction().catch(() => {}); }, 1500);
  $$('nav [data-tab="production"]').forEach((b) => b.addEventListener("click", () => attempt(api("/api/production").then(renderProduction))));
}
