"use strict";
// Light / dark theme.

function applyTheme(theme) { document.documentElement.dataset.theme = theme; }
applyTheme(load("theme", "dark"));
$("#theme").onclick = () => {
  const next = load("theme", "dark") === "dark" ? "light" : "dark";
  store("theme", next);
  applyTheme(next);
};
