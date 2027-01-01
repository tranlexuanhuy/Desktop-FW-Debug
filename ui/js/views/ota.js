"use strict";
// OTA tab.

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

function startOta() {
  attempt(api("/api/ota").then((info) => {
    otaInfo = info;
    $("#o-method").replaceChildren(...Object.entries(info.methods).map(([k, label]) => option(k, label)));
    chooseOta();
  }));
}
