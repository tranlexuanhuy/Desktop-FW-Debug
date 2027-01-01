"use strict";
// Production tab: batch flashing.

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

function startProduction() {
  attempt(api("/api/production").then(renderProduction));
  setInterval(() => { if (!document.hidden) pollProduction().catch(() => {}); }, 1500);
  $$('nav [data-tab="production"]').forEach((b) => b.addEventListener("click", () => attempt(api("/api/production").then(renderProduction))));
}
