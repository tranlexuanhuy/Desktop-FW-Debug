"use strict";
// Chart and log inside one pane, side by side or stacked.

// Chart and log side by side on a wide pane, stacked on a narrow one.
function makeSplitView(view, log) {
  const handle = el("div", { className: "splitter", title: "Drag to resize · double-click to reset" });
  // The log sits in its own dock, with its tools above it while the chart is open.
  const tools = el("span", { className: "dock-tools" });
  const follow = el("button", { textContent: "⤓ Follow", title: "Scroll to the newest line", className: "on" });
  const count = el("span", { className: "dock-count" });
  const place = el("button", { textContent: "⇆ Position", title: "Move the log: bottom / right", className: "end", onclick: () => view.flip() });
  const head = el("div", { className: "dock-head" }, el("span", { textContent: "Log" }), tools, follow, count, place);
  const dock = el("div", { className: "log-dock" }, head, log, view.screen.node);
  const body = el("div", { className: "split-view" }, view.power.node, handle, dock);
  view.dockTools = tools;
  view.setFollow = (on) => {
    view.follow = on;
    follow.classList.toggle("on", on);
    if (on) log.scrollTop = log.scrollHeight;
  };
  follow.onclick = () => view.setFollow(!view.follow);
  log.addEventListener("scroll", () => {
    const bottom = log.scrollHeight - log.scrollTop - log.clientHeight < 40;
    if (bottom !== view.follow) { view.follow = bottom; follow.classList.toggle("on", bottom); }
  });
  let counting = false;
  view.count = () => {
    if (counting) return;
    counting = true;
    requestAnimationFrame(() => {
      counting = false;
      count.textContent = `${$$(":scope > div:not([hidden])", log).length} lines`;
    });
  };
  let direction = load("split-dir", null);
  const apply = () => {
    const row = direction === "row";
    body.classList.toggle("sided", row);
    body.style.setProperty("--chart", `${load(row ? "split-row" : "split-column", row ? 60 : 64)}%`);
  };
  view.flip = () => {
    direction = body.classList.contains("sided") ? "column" : "row";
    store("split-dir", direction);
    apply();
  };
  draggable(handle, (e) => {
    const box = body.getBoundingClientRect();
    const row = body.classList.contains("sided");
    const share = row ? (e.clientX - box.left) / box.width : (e.clientY - box.top) / box.height;
    store(row ? "split-row" : "split-column", Math.round(clamp(share * 100, 25, 80)));
    apply();
  });
  handle.ondblclick = () => { localStorage.removeItem("split-row"); localStorage.removeItem("split-column"); apply(); };
  new ResizeObserver(apply).observe(body);
  return body;
}
