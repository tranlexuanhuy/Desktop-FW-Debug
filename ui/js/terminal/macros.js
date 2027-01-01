"use strict";
// Quick-send buttons under a serial pane.

const macroBars = new Set();

function makeMacros(input, send) {
  const bar = el("div", { className: "macros" });
  const render = () => {
    bar.replaceChildren(
      ...load("macros", ["help", "reboot", "AT"]).map((text) => el("button", {
        textContent: text,
        title: "Click to send. Right-click to delete.",
        onclick: () => send(text),
        oncontextmenu: (e) => {
          e.preventDefault();
          store("macros", load("macros", ["help", "reboot", "AT"]).filter((m) => m !== text));
          macroBars.forEach((redraw) => redraw());
        },
      })),
      el("button", {
        textContent: "+ button",
        title: "Save the send box text as a button",
        onclick: async () => {
          const text = input.value.trim() || (await askText("Command to save as a button:"));
          if (!text) return;
          store("macros", [...new Set([...load("macros", ["help", "reboot", "AT"]), text])]);
          macroBars.forEach((redraw) => redraw());
        },
      }));
  };
  macroBars.add(render);
  render();
  return bar;
}
