"use strict";

// Update window: shows a newer version, its download and the restart step.
// "Later" hides it until the next launch.
(() => {
  const root = $("#update-bar");
  const card = $(".up-card", root);
  const go = $("#update-go");
  const later = $("#update-later");
  const badge = $(".up-badge", root);
  const spinner = $(".up-spin", root);
  const icon = $(".up-icon", root);
  const bar = $(".up-bar", root);
  const percent = $(".up-pct", root);
  const note = $(".up-note", root);
  const failure = $(".up-err", root);
  let state = "none";
  let shown = "";
  let dismissed = false;

  const TITLES = {
    available: "A new version of FW Deck is available",
    downloading: "Downloading version ",
    ready: "Download complete",
    installing: "Installing version ",
  };

  function show(update) {
    state = update.state;
    const visible = !dismissed && ["available", "downloading", "ready", "installing"].includes(state);
    root.hidden = !visible;
    if (!visible) return;
    const busy = state === "downloading" || state === "installing";
    const failed = Boolean(update.error);

    card.classList.toggle("is-error", failed);
    $("#up-title").textContent = failed ? "Update failed" : TITLES[state] + (busy ? update.version : "");
    $("#up-cur").textContent = update.current;
    $("#up-new").textContent = update.version;
    $(".up-ver", root).hidden = failed || state === "installing";
    spinner.hidden = state !== "installing" || failed;
    icon.hidden = !spinner.hidden;
    badge.hidden = !(failed || state === "available" || state === "ready");
    badge.textContent = failed ? "!" : state === "ready" ? "✓" : "↑";
    bar.hidden = percent.hidden = state !== "downloading" || failed;
    $("b", bar).style.width = `${update.percent || 0}%`;
    percent.textContent = `${update.percent || 0}%`;
    note.hidden = state !== "installing" || failed;
    note.textContent = "Do not close the app.";
    failure.hidden = !failed;
    failure.textContent = update.error || "";

    go.hidden = busy && !failed;
    go.textContent = failed ? "Try again" : state === "ready" ? "Restart to use it" : "Update now";
    later.hidden = busy && !failed;
    later.textContent = failed ? "Close" : "Later";
    // Move the keyboard to the main button once per screen, not on every poll.
    const key = `${state}|${failed}`;
    if (key !== shown) {
      shown = key;
      if (!go.hidden) go.focus();
    }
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
    dismissed = true;
    root.hidden = true;
  };
  root.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && !later.hidden) later.click();
  });
  state = "checking";
  poll();
})();
