"use strict";
// Serial ports and the device list in the sidebar.

function fillPorts(select) {
  const wanted = select.value || select.dataset.want || "";
  select.replaceChildren(el("option", { value: "", textContent: "— choose a port —" }));
  for (const p of ports) {
    const busy = p.owner ? ` ⛔ ${p.owner}` : "";
    const name = p.port.replace("/dev/cu.", "");
    select.append(el("option", { value: p.port, textContent: `${name} · ${p.label}${busy}` }));
  }
  if (ports.some((p) => p.port === wanted)) select.value = wanted;
}

let knownPorts = null;
async function refreshPorts() {
  const data = await api("/api/ports");
  ports = data.ports;
  const now = new Set(ports.map((p) => p.port));
  if (knownPorts) {
    for (const p of ports) if (!knownPorts.has(p.port)) notify(`🔌 Just plugged in: ${p.port} (${p.label})`);
  }
  knownPorts = now;
  renderDevices();
  $$(".port-select").forEach((s) => { if (document.activeElement !== s) fillPorts(s); });
  const flashPort = $("#f-port");
  const usb = ports.filter((p) => p.usb);
  if (!flashPort.value && usb.length === 1) { flashPort.value = usb[0].port; preview(); }
}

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
