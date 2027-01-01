"use strict";
// Command palette and global shortcuts.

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
