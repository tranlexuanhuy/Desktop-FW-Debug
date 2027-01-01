"use strict";
// Partitions tab.

// `offset` is filled in by layoutOffsets() unless the user typed one (`fixed`).
let parts = [];
let picked = 0, layoutText = "", layoutRequest = 0;

function parseSize(text) {
  const match = String(text).trim().match(/^(0x[0-9a-f]+|\d+(?:\.\d+)?)\s*([km])?b?$/i);
  if (!match) return NaN;
  const unit = { k: 1024, m: 1048576 }[(match[2] || "").toLowerCase()] || 1;
  return Math.round(Number(match[1]) * unit);
}
const hex = (n) => "0x" + n.toString(16).toUpperCase();
const sizeText = (b) =>
  b >= 1048576 ? `${+(b / 1048576).toFixed(2)} MB` : `${+(b / 1024).toFixed(1)} KB`;

const layoutChip = () => catalog.chips[$("#p-chip").value];
const flashSize = () => Number($("#p-flash").value) || layoutChip().flash;

// Where a partition goes when its offset is left blank.
function nextOffset(part, end) {
  const family = layoutChip().family;
  const align = family === "esp" ? (part.type === "app" ? 0x10000 : 0x1000) : family === "nrf" ? 0x1000 : 1;
  return Math.ceil(end / align) * align;
}
const firstOffset = () => (layoutChip().family === "esp" ? 0x9000 : layoutChip().base);

function layoutOffsets() {
  let end = firstOffset();
  for (const p of parts) {
    p.offset = p.fixed ?? nextOffset(p, end);
    end = p.offset + p.size;
  }
}

function chooseLayoutChip() {
  const chip = layoutChip();
  $("#p-template").replaceChildren(...Object.keys(chip.templates).map((name) => option(name, name)));
  // Only ESP modules come in several flash sizes under one chip name.
  const sizes = chip.family === "esp" ? [...new Set([chip.flash, 4 << 20, 8 << 20, 16 << 20])].sort((x, y) => x - y) : [chip.flash];
  $("#p-flash").replaceChildren(...sizes.map((n) => option(n, sizeText(n))));
  $("#p-flash").value = chip.flash;
  $("#p-flash-box").hidden = chip.family !== "esp";
  chooseTemplate();
}

function chooseTemplate() {
  let end = firstOffset();
  parts = structuredClone(layoutChip().templates[$("#p-template").value]).map((p) => {
    if (p.offset !== nextOffset(p, end)) p.fixed = p.offset;
    end = p.offset + p.size;
    return p;
  });
  picked = 0;
  renderParts();
}

function pickPart(index) {
  picked = index;
  $$("#p-rows tr").forEach((row, n) => row.classList.toggle("on", n === index));
  $$("#p-map [data-part], #p-output [data-part]").forEach((node) =>
    node.classList.toggle("on", Number(node.dataset.part) === index));
}

function partRow(p, index) {
  const cell = (key, value, commit) => {
    const input = el("input", { value, className: "p-" + key });
    input.onchange = () => commit(input);
    return el("td", {}, input);
  };
  const number = (input, apply) => {
    const value = parseSize(input.value);
    if (Number.isNaN(value)) { notify("⚠ Invalid value: " + input.value); return renderParts(); }
    apply(value);
    input.value = hex(value);
    checkParts();
  };
  const type = el("select", {}, option("app", "app"), option("data", "data"), option("boot", "boot"));
  type.value = p.type;
  type.onchange = () => { p.type = type.value; checkParts(); };
  const remove = el("button", { textContent: "✕", title: "Delete", onclick: (e) => {
    e.stopPropagation();
    parts.splice(index, 1);
    picked = 0;
    renderParts();
  } });
  const row = el("tr", {},
    el("td", { className: "swatch" }, el("i")),
    cell("name", p.name, (input) => { p.name = input.value.trim(); checkParts(); }),
    el("td", {}, type),
    cell("subtype", p.subtype, (input) => { p.subtype = input.value.trim(); checkParts(); }),
    cell("offset", p.fixed === undefined ? "" : hex(p.fixed), (input) => {
      if (!input.value.trim()) { delete p.fixed; return checkParts(); }
      number(input, (value) => (p.fixed = value));
    }),
    cell("size", hex(p.size), (input) => number(input, (value) => (p.size = value))),
    el("td", { className: "num" }),
    el("td", {}, remove));
  row.onclick = row.onfocusin = () => pickPart(index);
  return row;
}

function renderParts() {
  $("#p-rows").replaceChildren(...parts.map(partRow));
  checkParts();
}

// Redraw everything that depends on the numbers, without touching what is being typed.
async function checkParts() {
  layoutOffsets();
  const key = $("#p-chip").value;
  const chip = layoutChip();
  const flash = flashSize();
  const mine = ++layoutRequest;
  let data;
  try {
    data = await api("/api/layout", { chip: key, parts, flash });
  } catch (error) { return notify("⚠ " + error.message); }
  if (mine !== layoutRequest) return;

  const bad = (p) => data.errors.some((e) =>
    e.startsWith(p.name + ":") || e === "Duplicate name: " + p.name || e.split(" overlaps ").includes(p.name));
  [...$("#p-rows").children].forEach((row, n) => {
    const p = parts[n];
    row.classList.toggle("bad", bad(p));
    row.querySelector(".swatch i").className = "k-" + p.type;
    row.querySelector(".p-offset").placeholder = hex(p.offset);
    row.querySelector(".num").textContent = sizeText(p.size);
  });

  const block = (size, name, className, index) => {
    const node = el("div", { className, title: `${name} · ${sizeText(size)}` },
      el("b", { textContent: name }), el("span", { textContent: sizeText(size) }));
    node.style.flexGrow = size;
    if (index !== undefined) { node.dataset.part = index; node.onclick = () => pickPart(index); }
    return node;
  };
  const blocks = [];
  let end = chip.base;
  for (const n of [...parts.keys()].sort((a, b) => parts[a].offset - parts[b].offset)) {
    const p = parts[n];
    if (p.offset > end) blocks.push(block(p.offset - end, chip.family === "esp" && end === chip.base ? "boot" : "free", "free"));
    blocks.push(block(p.size, p.name, bad(p) ? "k-bad" : "k-" + p.type, n));
    end = Math.max(end, p.offset + p.size);
  }
  const free = Math.max(0, chip.base + flash - end);
  if (free) blocks.push(block(free, "free", "free"));
  $("#p-map").replaceChildren(...blocks);
  $("#p-ruler").replaceChildren(...[0, 0.25, 0.5, 0.75, 1].map((f) => el("span", { textContent: hex(chip.base + flash * f) })));

  const used = parts.reduce((sum, p) => sum + p.size, 0);
  const apps = parts.filter((p) => p.type === "app").map((p) => p.size);
  const fact = (label, value, className = "") => el("span", {}, label, el("b", { textContent: value, className }));
  $("#p-usage").replaceChildren(
    fact("Flash", sizeText(flash)),
    fact("Allocated", `${sizeText(used)} · ${((used / flash) * 100).toFixed(1)}%`),
    fact("Free", sizeText(free), free ? "good" : ""),
    fact("Largest app", apps.length ? sizeText(Math.max(...apps)) : "—"),
    fact("Errors", data.errors.length, data.errors.length ? "error" : "good"));
  $("#p-errors").replaceChildren(...data.errors.map((e) => el("div", { textContent: "⚠ " + e })));

  // Partition lines of the file are in offset order, like the map.
  const order = [...parts.keys()].sort((a, b) => parts[a].offset - parts[b].offset);
  layoutText = data.text;
  let seen = 0;
  $("#p-output").replaceChildren(...data.text.trimEnd().split("\n").map((text) => {
    const line = el("span", { textContent: text });
    const entry = chip.family === "esp" ? !text.startsWith("#") : text.includes("ORIGIN");
    if (entry) {
      const index = order[seen++];
      line.dataset.part = index;
      line.onclick = () => pickPart(index);
    } else line.className = "note";
    return line;
  }));
  $("#p-filename").textContent = data.filename;
  $("#p-download").disabled = data.errors.length > 0;
  pickPart(picked);
}

$("#p-chip").onchange = chooseLayoutChip;
$("#p-template").onchange = chooseTemplate;
$("#p-flash").onchange = checkParts;
$("#p-add").onclick = () => {
  const esp = layoutChip().family === "esp";
  parts.push({ name: "new" + parts.length, type: "data", subtype: esp ? "spiffs" : "", offset: 0, size: 0x1000 });
  picked = parts.length - 1;
  renderParts();
};
$("#p-fill").onclick = () => {
  if (!parts.length) return;
  const last = parts.reduce((a, b) => (b.offset > a.offset ? b : a));
  const room = layoutChip().base + flashSize() - last.offset;
  if (room <= 0) return notify("No free space left");
  last.size = room;
  renderParts();
};
$("#p-download").onclick = () => download($("#p-filename").textContent, layoutText);
$("#p-copy").onclick = () =>
  navigator.clipboard.writeText(layoutText).then(() => notify("Copied"), () => notify("⚠ Could not copy"));
