"use strict";

// Banner offering a newer version. "Để sau" hides it until the next launch.
(() => {
  const bar = $("#update-bar");
  const text = $("#update-text");
  const go = $("#update-go");
  const later = $("#update-later");
  let state = "none";

  function show(update) {
    state = update.state;
    const visible = ["available", "downloading", "ready", "installing"].includes(state);
    bar.hidden = !visible;
    document.body.classList.toggle("has-update", visible);
    if (!visible) return;
    const messages = {
      available: `⬆ Có bản mới ${update.version} (bạn đang dùng ${update.current})`,
      downloading: `Đang tải bản ${update.version} ... ${update.percent}%`,
      ready: `Đã tải xong bản ${update.version}. Khởi động lại để dùng.`,
      installing: `Đang cài bản ${update.version} ...`,
    };
    text.textContent = update.error ? `⚠ ${update.error}` : messages[state];
    go.hidden = state === "downloading" || state === "installing";
    go.textContent = state === "ready" ? "Khởi động lại" : "Cập nhật";
    later.hidden = state !== "available";
  }

  async function poll() {
    try {
      show(await api("/api/update"));
    } catch { /* the app is restarting */ }
    if (["checking", "downloading", "installing"].includes(state)) setTimeout(poll, state === "checking" ? 2000 : 500);
  }

  go.onclick = async () => {
    await attempt(api(state === "ready" ? "/api/update/restart" : "/api/update/download", {}));
    poll();
  };
  later.onclick = () => {
    bar.hidden = true;
    document.body.classList.remove("has-update");
  };
  state = "checking";
  poll();
})();
