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
    return notify("⚠ Không đọc được dung lượng: " + error.message);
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
      el("td", { textContent: new Date(h.time * 1000).toLocaleString("vi-VN") }),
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
    : "  (chưa có file, bấm “Đổi file…”)";
  return `Chip: ${chip.label}\nCách nạp: ${method.label}\nFile:\n${list}`;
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
  $("#m-state").textContent = s.busy ? `Đang nạp ${s.busy}… đừng rút board` : s.armed ? (s.auto ? "Chờ cắm board…" : "Sẵn sàng") : "Chưa chạy";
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
  if (!files.length) return notify("⚠ Thêm file ở tab Nạp firmware trước");
  if (!(await ask("Bắt đầu nạp hàng loạt?\n\n" + productionSummary() + "\n\nMọi board cắm vào sau đây sẽ bị ghi đè firmware.", { danger: true }))) return;
  $("#m-log").replaceChildren();
  attempt(api("/api/production/start", flashBody("flash")).then(renderProduction));
};
$("#m-stop").onclick = () => attempt(api("/api/production/stop", {}).then(renderProduction));
$("#m-next").onclick = () => attempt(api("/api/production/next", {}).then(renderProduction));
$("#m-edit").onclick = () => showTab("flash");
$("#m-csv").onclick = () => attempt(api("/api/production/csv").then((d) => download("production.csv", d.text)));

// --------------------------------------------------------------------- OTA

const OTA_TEXT = {
  arduino: ["IP hoặc tên .local", "192.168.1.42", "Firmware trên thiết bị phải gọi ArduinoOTA.handle(). Dùng file firmware.bin."],
  http: ["URL", "http://192.168.1.42/update", "Gửi file bằng form upload. Tên field phải khớp code trên thiết bị. Mật khẩu dạng user:password."],
  ble: ["Tên / địa chỉ BLE", "Zephyr", "Thiết bị cần MCUboot và SMP over BLE. Dùng file .bin đã ký (zephyr.signed.bin). Image mới chạy thử, chạy tốt thì bấm Confirm."],
  udp: ["IP", "192.168.1.42", "Thiết bị cần MCUboot và SMP over UDP. Dùng file .bin đã ký."],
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
  $("#o-missing").textContent = tool.installed ? "" : "Chưa có công cụ: " + tool.hint;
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
  if (file) attempt(upload(file).then((info) => { otaFile = info.id; notify("Đã chọn " + info.name); }));
};
$("#o-upload").onclick = () => {
  if (!otaFile) return notify("⚠ Chọn file firmware trước");
  runOta("upload");
};
$("#o-state").onclick = () => runOta("state");
$("#o-confirm").onclick = async () => {
  if (await ask("Confirm image đang chạy? Sau đó MCUboot không quay lại bản cũ nữa.", { danger: true })) runOta("confirm");
};
$("#o-stop").onclick = () => attempt(api("/api/stop", { channel: "ota" }));
$("#o-discover").onclick = () => {
  notify("Đang tìm trong 3 giây…");
  attempt(api("/api/ota/discover", {}).then(({ hosts }) => {
    $("#o-hosts").replaceChildren(...hosts.map((h) => option(h, h)));
    if (hosts.length) $("#o-target").value = hosts[0];
    notify(hosts.length ? "Tìm thấy: " + hosts.join(", ") : "Không thấy thiết bị ArduinoOTA nào");
  }));
};

// -------------------------------------------------------------- auto-reply

let rules = [];

function renderRules() {
  $("#r-rows").replaceChildren(...rules.map((rule) => {
    const enabled = el("input", { type: "checkbox", checked: rule.enabled, title: "Bật / tắt" });
    const pattern = el("input", { value: rule.pattern, placeholder: "khi thấy… (vd login:)" });
    const reply = el("input", { value: rule.reply, placeholder: "thì gửi… (vd admin)" });
    const regex = el("input", { type: "checkbox", checked: rule.regex });
    enabled.onchange = () => (rule.enabled = enabled.checked);
    pattern.oninput = () => (rule.pattern = pattern.value);
    reply.oninput = () => (rule.reply = reply.value);
    regex.onchange = () => (rule.regex = regex.checked);
    return el("div", { className: "rule" }, enabled, pattern, "→", reply,
      el("label", {}, regex, " regex"),
      el("button", { textContent: "✕", onclick: () => { rules = rules.filter((r) => r !== rule); renderRules(); } }));
  }));
  if (!rules.length) $("#r-rows").append(el("p", { className: "hint", textContent: "Chưa có luật nào." }));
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
  notify("Đã lưu luật tự trả lời");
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
