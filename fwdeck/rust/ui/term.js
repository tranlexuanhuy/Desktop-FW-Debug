"use strict";

// A VT100 terminal (xterm.js) used by serial panes and the SSH session.

function fromBase64(text) {
  return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

// Send keystrokes one request at a time so they arrive in the order typed.
function queued(send) {
  let pending = "", busy = false;
  const pump = async () => {
    if (busy || !pending) return;
    busy = true;
    const data = pending;
    pending = "";
    try { await send(data); } catch (error) { pending = ""; notify("⚠ " + error.message); }
    busy = false;
    pump();
  };
  return (data) => { pending += data; pump(); };
}

const TERM_HISTORY = 200000;

// The terminal is created the first time it is shown; output before that is kept.
function makeTerm(onData, onResize) {
  const node = el("div", { className: "term" });
  let term = null, fit = null, kept = [], size = 0;

  const refit = () => {
    if (node.clientWidth < 40 || node.clientHeight < 20) return;
    if (!term) create();
    fit.fit();
  };
  function create() {
    term = new Terminal({ fontFamily: "ui-monospace, Menlo, monospace", fontSize: 12, scrollback: 5000,
      cursorBlink: true, theme: { background: "#07080d", foreground: "#dbe0f0" } });
    fit = new FitAddon.FitAddon();
    term.loadAddon(fit);
    term.open(node);
    term.onData(onData);
    term.onResize(({ cols, rows }) => onResize?.(cols, rows));
    kept.forEach((bytes) => term.write(bytes));
  }
  new ResizeObserver(refit).observe(node);

  return {
    node,
    write(bytes) {
      kept.push(bytes);
      size += bytes.length;
      while (size > TERM_HISTORY && kept.length > 1) size -= kept.shift().length;
      term?.write(bytes);
    },
    clear() { kept = []; size = 0; term?.reset(); },
    focus() { refit(); term?.focus(); },
    size: () => (term ? { cols: term.cols, rows: term.rows } : { cols: 100, rows: 30 }),
  };
}
