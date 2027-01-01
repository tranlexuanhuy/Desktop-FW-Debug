"use strict";
// Log rendering: levels, colours, hints and batched appends.

const LEVELS = [
  ["crash", /Guru Meditation|Backtrace:|HardFault|Hard Fault|assert failed|abort\(\) was called|Stack canary|stack overflow|Brownout detector|FATAL/i],
  ["error", /^E \(\d+\)|<err>|\b(error|failed|failure)\b/i],
  ["warn", /^W \(\d+\)|<wrn>|\bwarn(ing)?\b/i],
  ["info", /^I \(\d+\)|<inf>|\[INFO\]/i],
  ["debug", /^D \(\d+\)|<dbg>|\[DEBUG\]/i],
  ["verbose", /^V \(\d+\)/],
  ["boot", /^rst:0x|^ets |^\*\*\* Booting/],
];

const TIPS = [
  [/Brownout detector/i, "Brownout. Try another USB cable, use an external supply, add a capacitor near VCC."],
  [/LoadProhibited|StoreProhibited/, "Bad pointer access (usually NULL). Paste the Backtrace into the Debug tab."],
  [/Stack canary|stack overflow/i, "Stack overflow. Increase the task/thread stack size."],
  [/Task watchdog|task_wdt/i, "Watchdog: a task held the CPU too long. Add vTaskDelay or split the work."],
  [/invalid header: 0xffffffff/i, "Flash is empty or the bootloader offset is wrong. Check the addresses in the Flash tab."],
  [/nrfutil command `device` not found/i, "nrfutil is missing the device command. Run: nrfutil install device"],
  [/This chip is ESP\S+ not ESP/i, "The selected chip differs from the real chip on the board. Change the Chip field, then check the bootloader address again."],
  [/waiting for download/i, "The chip is in download mode. Release BOOT and press Reset."],
  [/Failed to connect to ESP/i, "Hold BOOT, press EN/RESET, release BOOT, then flash again. Check the cable carries data."],
  [/HardFault|Hard Fault/i, "HardFault. Paste PC, LR and CFSR into the Debug tab to decode them."],
  [/readback protection|APPROTECT|access port protection/i, "The chip is read-protected. On nRF use the Recover button (erases the chip)."],
  [/No ST-?Link|unable to find a matching CMSIS|No emulators? connected|open failed/i, "No debugger found. Check the cable and the SWDIO/SWCLK/GND wires."],
  [/Resource busy|port is busy/i, "Another program is holding the port."],
];

function classify(text) {
  const found = LEVELS.find(([, pattern]) => pattern.test(text));
  return found ? found[0] : "";
}

// Turn ANSI colour codes into spans; drop every other escape sequence.
function paint(target, text) {
  let colour = "";
  for (const piece of text.split(/(\x1b\[[0-9;?]*[A-Za-z])/)) {
    if (piece.startsWith("\x1b[")) {
      if (piece.endsWith("m")) {
        const match = piece.match(/(?:\[|;)(3[0-7])(?=;|m)/);
        colour = match ? "ansi-" + match[1] : "";
      }
    } else if (piece) {
      target.append(el("span", { className: colour, textContent: piece }));
    }
  }
}

const clock = (seconds) => {
  const d = new Date(seconds * 1000);
  return d.toTimeString().slice(0, 8) + "." + String(d.getMilliseconds()).padStart(3, "0");
};

function logLine(event) {
  const plain = event.text.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, "");
  const level = event.kind === "line" ? classify(plain) : event.kind;
  const row = el("div", { className: level ? "lv-" + level : "" });
  row.dataset.level = level;
  row.dataset.plain = plain;
  row.dataset.time = event.time * 1000;
  if ($("#timestamps").checked) row.append(el("span", { className: "time", textContent: clock(event.time) }));
  paint(row, event.text);
  return row;
}

// Rows are queued and added once per frame, so a burst of lines costs one
// layout instead of one per line. `follow` keeps the view at the bottom.
const ROWS_PER_FRAME = 600;
const queuedRows = new WeakMap();

function flushRows(log) {
  const queue = queuedRows.get(log);
  if (!queue.length) return;
  const atBottom = queue.follow && log.scrollHeight - log.scrollTop - log.clientHeight < 40;
  const batch = new DocumentFragment();
  // A slow machine gets a slice per frame, so the page stays responsive.
  batch.append(...queue.splice(0, ROWS_PER_FRAME));
  log.append(batch);
  while (log.childElementCount > MAX_LINES) log.firstChild.remove();
  if (atBottom) log.scrollTop = log.scrollHeight;
  if (queue.length) requestAnimationFrame(() => flushRows(log));
}

function append(log, row, follow = true) {
  let queue = queuedRows.get(log);
  if (!queue) queuedRows.set(log, (queue = []));
  queue.follow = follow;
  queue.push(row);
  // Rows past the cap would be trimmed at once, so keep only what can show.
  if (queue.length > MAX_LINES) queue.splice(0, queue.length - MAX_LINES);
  if (queue.length === 1) requestAnimationFrame(() => flushRows(log));
}

function highlight(log, row) {
  log.querySelector(".hit")?.classList.remove("hit");
  row.classList.add("hit");
}

// Scroll a log to the last line at or before a time.
function jumpTo(log, time) {
  const rows = [...log.children].filter((row) => !row.hidden);
  const row = rows.findLast((r) => Number(r.dataset.time) <= time + 1) ?? rows[0];
  if (!row) return;
  highlight(log, row);
  log.scrollTop += row.getBoundingClientRect().top - log.getBoundingClientRect().top - log.clientHeight / 2;
}
