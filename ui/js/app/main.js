"use strict";
// Start-up. Loaded last, when every other script has run.

function showTab(name) {
  $$("nav button").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
  $$(".tab").forEach((t) => t.classList.toggle("active", t.id === name));
  store("tab", name);
}
$$("nav button").forEach((b) => (b.onclick = () => showTab(b.dataset.tab)));

makeSidebarGrip();
makeSplitters();
makeCollapsers();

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
    renderDevices();
    startProject();
    startOta();
    startProduction();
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
