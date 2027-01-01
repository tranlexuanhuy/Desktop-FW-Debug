"use strict";
// Resizable boxes and collapsible side columns. Sizes are remembered.

// Call `move` with the pointer while `handle` is held, `done` on release.
function draggable(handle, move, done) {
  handle.onpointerdown = (e) => {
    e.preventDefault();
    handle.setPointerCapture(e.pointerId);
    handle.classList.add("held");
    handle.onpointermove = move;
    handle.onpointerup = handle.onpointercancel = () => {
      handle.onpointermove = handle.onpointerup = handle.onpointercancel = null;
      handle.classList.remove("held");
      done?.();
    };
  };
}

const clamp = (value, low, high) => Math.min(Math.max(value, low), high);

function makeSidebarGrip() {
  const side = $("aside");
  const grip = el("div", { className: "splitter side-grip", title: "Drag to resize" });
  const width = load("side-width", null);
  if (width) side.style.setProperty("--side", `${width}px`);
  draggable(grip, (e) => {
    const next = Math.round(clamp(e.clientX, 150, 340));
    side.style.setProperty("--side", `${next}px`);
    store("side-width", next);
  });
  side.after(grip);
}

// Drag bars between neighbouring boxes; double-click restores the default size.
function makeSplitters() {
  const sizes = load("box-sizes", {});
  const boxes = $$("section:not(#monitor):not(#partition):not(#linux), section .stack, section .split, #partition .split");
  boxes.forEach((box, boxNumber) => {
    const row = getComputedStyle(box).flexDirection === "row" || box.matches("section:not(.column), .split");
    const items = [...box.children].filter((c) => !c.matches(".col-toggle, .rz"));
    const prop = row ? "width" : "height";
    items.slice(0, -1).forEach((a, i) => {
      const key = `${box.closest("section").id}:${boxNumber}:${i}`;
      const fixed = (node) => node.matches(".side-narrow, .side-wide, .output");
      const resize = (target, size) =>
        Object.assign(target.style, { flex: "none", [prop]: size + "px", maxWidth: "none", maxHeight: "none", overflow: "auto" });
      const reset = (target) =>
        Object.assign(target.style, { flex: "", [prop]: "", maxWidth: "", maxHeight: "", overflow: "" });
      const saved = sizes[key];
      // A size saved in a bigger window must not push the neighbour off screen.
      if (saved) resize(saved.next ? items[i + 1] : a, Math.min(saved.size, (row ? innerWidth : innerHeight) * 0.7));

      const grip = el("div", { className: "rz " + (row ? "rz-x" : "rz-y"), title: "Drag to resize · double-click to reset" });
      let drag = null;
      grip.onpointerdown = (down) => {
        // Hidden cards can appear later, so pick the neighbour when the drag starts.
        const b = items.slice(i + 1).find((c) => c.offsetParent);
        if (!b) return;
        down.preventDefault();
        grip.setPointerCapture(down.pointerId);
        grip.classList.add("held");
        const next = fixed(b);
        const target = next ? b : a;
        const sizeOf = (node) => node.getBoundingClientRect()[prop];
        drag = {
          target, next,
          start: row ? down.clientX : down.clientY,
          size: sizeOf(target),
          pair: sizeOf(a) + sizeOf(b),
        };
      };
      grip.onpointermove = (move) => {
        if (!drag) return;
        const delta = (row ? move.clientX : move.clientY) - drag.start;
        const least = Math.min(row ? 160 : 48, drag.pair / 2);
        const size = Math.round(clamp(drag.size + (drag.next ? -delta : delta), least, drag.pair - least));
        resize(drag.target, size);
        sizes[key] = { size, next: drag.next };
      };
      grip.onpointerup = grip.onpointercancel = () => {
        if (!drag) return;
        drag = null;
        grip.classList.remove("held");
        store("box-sizes", sizes);
      };
      grip.ondblclick = () => {
        reset(a);
        reset(items[i + 1]);
        delete sizes[key];
        store("box-sizes", sizes);
      };
      a.after(grip);
    });
  });
}

// A side column folds away to give the rest of the page its width.
function makeCollapsers() {
  const folded = new Set(load("folded", []));
  $$("section .stack.side-wide, section .stack.side-narrow").forEach((column) => {
    const id = column.closest("section").id;
    const button = el("button", { className: "col-toggle" });
    const paint = () => {
      const hidden = column.classList.toggle("collapsed", folded.has(id));
      button.textContent = hidden ? "»" : "«";
      button.title = hidden ? "Show sidebar (⌘B)" : "Hide sidebar (⌘B)";
    };
    button.onclick = () => {
      if (!folded.delete(id)) folded.add(id);
      store("folded", [...folded]);
      paint();
    };
    paint();
    column.prepend(button);
  });
  addEventListener("keydown", (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "b" && !e.target.closest("input, textarea, .term")) {
      e.preventDefault();
      $(".tab.active .col-toggle")?.click();
    }
  });
}
