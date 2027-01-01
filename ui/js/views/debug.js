"use strict";
// Debug tab: crash decoder, size report and number converter.

let elf = null;
$("#d-elf").onchange = (e) => {
  const file = e.target.files[0];
  elf = null;
  if (file) attempt(upload(file).then((info) => { elf = info.id; notify("Loaded " + info.name); }));
};
$("#d-decode").onclick = () =>
  attempt(api("/api/decode", { text: $("#d-text").value, elf }).then((d) => ($("#d-out").textContent = d.report)));
$("#d-size").onclick = () =>
  attempt(api("/api/size", { elf }).then((d) => {
    const kb = (n) => (n / 1024).toFixed(1) + " KB";
    $("#d-out").textContent = `Flash (text+data): ${kb(d.flash)}\nRAM (data+bss):    ${kb(d.ram)}\n\n${d.sections}`;
  }));
$("#c-num").oninput = (e) => {
  const n = parseSize(e.target.value);
  $("#c-out").textContent = Number.isNaN(n) ? "" :
    `Hex: ${hex(n)}\nDec: ${n}\nBin: ${n.toString(2)}\nKB:  ${n / 1024}\nSet bits: ${[...n.toString(2)].reverse().map((b, i) => (b === "1" ? i : null)).filter((i) => i !== null).join(", ")}`;
};
