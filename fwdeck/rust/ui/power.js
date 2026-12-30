// Debug view: current and voltage over time, with firmware events from the log on the same axis.
"use strict";

const VOLT_RE = /\b(?:v|vbus|vout|volt(?:age)?)(_?mv)?\s*[=:]\s*(-?\d+(?:\.\d+)?)\s*(mv)?/i;
const AMP_RE = /\b(?:i|iout|curr(?:ent)?|amps?)(_?[mu]a)?\s*[=:]\s*(-?\d+(?:\.\d+)?)\s*([mu]a)?/i;
const SCPI_REPLY = /^\s*([+-]?\d+(?:\.\d+)?(?:e[+-]?\d+)?)\s*[;,]\s*([+-]?\d+(?:\.\d+)?(?:e[+-]?\d+)?)\s*$/i;
const SCPI_QUERY = "MEAS:VOLT?;:MEAS:CURR?\n";
const MAX_SAMPLES = 20000;
// Stop asking a device that never answers like a power supply.
const MAX_UNANSWERED = 10;
const MAX_EVENTS = 500;
// Events of one kind closer together than this are one marker.
const MERGE_MS = 1500;
// A line that is only a reading belongs on the chart, not in the log.
const READING_ONLY = /^\[PWR[\w-]*\]\s*V=[\d.]+\s+I=[\d.]+\s*mA\s*$/;
const AMP_COLOUR = "#3b8eea", VOLT_COLOUR = "#c98500";
// A voltage this far under the session's usual level is reported as a sag.
const SAG = 0.92;
// [label, colour, pattern]; the first match wins.
const FIRMWARE_EVENTS = [
  ["Crash", "#ff4d6d", /Guru Meditation|panic'ed|HardFault|Fatal error|assert failed|Stack overflow/i],
  ["Boot", "#d69cff", /^rst:0x|^ESP-ROM:|Booting Zephyr|\*\*\* Booting|^\[Boot\]/],
  ["Brownout", "#ff4d6d", /brownout/i],
  ["Wake", "#8089a6", /wake.?up|woke up|wakeup cause/i],
  ["Sleep", "#8089a6", /deep.?sleep|light.?sleep|entering sleep|going to sleep/i],
  ["Got IP", "#5ddc8a", /got ip|sta ip:|connected with ip|wifi:connected/i],
  ["WiFi", "#5ddc8a", /wifi.*connecting/i],
  ["MQTT", "#56d4dd", /mqtt.*(publish|connected successfully|connected to|: connected)/i],
  ["BLE", "#4f8cff", /(ble|bt).*(connected|advertising start)/i],
];
// The state a board is in from one event until the next one that changes it.
const PHASE_OF = { "Boot": "Boot", "Reboot": "Boot", "WiFi": "WiFi connected", "Got IP": "Idle",
  "MQTT": "MQTT send", "Sleep": "Light sleep", "Wake": "Wake", "BLE": "BLE" };

// The scripted minute behind the "Simulated" source: samples, previous run and log.
function demoRun() {
  let seed = 7;
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const phases = [[2.5, "boot"], [9, "wifi"], [22, "idle"], [28, "mqtt"], [40, "sleep"], [44, "wifi"], [60, "idle"]];
  const base = { boot: 95, wifi: 120, idle: 38, mqtt: 90, sleep: 4 };
  const phaseAt = (t) => phases.find(([end]) => t < end)[1];
  const samples = (before) => Array.from({ length: 3000 }, (_, n) => {
    const t = n / 50, phase = phaseAt(t), dip = !before && t > 43.2 && t < 43.45;
    let i = base[phase] * (before ? 0.82 : 1) + rnd() * 7;
    if (phase === "wifi" && rnd() < 0.03) i += 110 + rnd() * 60;
    if (dip) i = 265 + rnd() * 20;
    if (!before && t > 48 && t < 52) i += (t - 48) * 9;
    return { t: t * 1000, v: 5.02 - i * 0.0009 - (dip ? 0.42 : 0) + rnd() * 0.008, i: i / 1000 };
  });
  const now = samples(false), before = samples(true);
  const log = [[0, "ESP-ROM:esp32c3-api1"], [0.4, "I (400) boot: app start"], [2.6, "I (2600) wifi: connecting"],
    [8.8, "I (8800) wifi: got ip 192.168.1.42"], [22, "I (22000) mqtt: publish 1.2 KB"],
    [28, "I (28000) pm: entering light sleep"], [40, "I (40000) pm: wake up"],
    [43.25, "E (43250) Brownout detector was triggered"], [44, "rst:0xf (BROWNOUT_RST)"],
    [51.2, "E (7200) i2c: timeout addr 0x44"]];
  for (let t = 0.7; t < 60; t += 0.9) {
    const phase = phaseAt(t);
    if (phase === "sleep" || (t > 43.2 && t < 44.6)) continue;
    log.push([t, rnd() < 0.04 ? `W (${(t * 1000) | 0}) heap: low watermark ${(18 + rnd() * 6) | 0} KB`
      : `I (${(t * 1000) | 0}) app: loop=${(rnd() * 900) | 0} heap=${(180 + rnd() * 40) | 0}KB`]);
  }
  return { samples: now, before, log: log.sort((a, b) => a[0] - b[0]) };
}

function scaled(match) {
  if (!match) return null;
  const unit = (match[1] || match[3] || "").toLowerCase().replace("_", "");
  return Number(match[2]) * (unit[0] === "m" ? 1e-3 : unit[0] === "u" ? 1e-6 : 1);
}

const milli = (amps) => (amps * 1000).toFixed(amps < 0.01 ? 2 : 1);

// Average, extremes and charge of the samples between two times.
function measure(samples, from, to) {
  let n = 0, total = 0, peak = 0, low = Infinity, volts = Infinity, mAh = 0, previous = null;
  for (const s of samples) {
    if (s.t < from || s.t > to) continue;
    n++; total += s.i;
    peak = Math.max(peak, s.i); low = Math.min(low, s.i); volts = Math.min(volts, s.v);
    if (previous) mAh += ((previous.i + s.i) / 2) * (Math.min(s.t - previous.t, 2000) / 3.6e6) * 1000;
    previous = s;
  }
  return n ? { n, average: total / n, peak, low, volts, mAh } : null;
}

// `send` writes to the serial port, `isOpen` tells whether it is connected,
// `jump` scrolls the log to a time (ms), `print` puts a simulated line into it.
function makePower(send, isOpen, jump, print) {
  const button = (textContent, title, onclick) => el("button", { textContent, title, onclick });

  // ---- state
  let samples = [], events = [], previousRun = [];
  // Times are shown as seconds since the first line or sample of the session.
  let origin = 0, start = 0, runStart = 0, last = null, mAh = 0, Wh = 0, wantedV = null, unanswered = 0;
  let paused = false, queued = false, timer = null, comparing = false, issueKey = "";
  // View: `frozen` is the right edge when not live, `zoom` the width in ms when not the preset.
  let frozen = null, zoom = null, cursor = null, hover = null, drag = null, selection = null, geometry = null;
  let lastJump = 0;

  // ---- controls
  const canvas = el("canvas");
  const tip = el("div", { className: "pw-tip", hidden: true });
  const chart = el("div", { className: "pw-chart", title: "Scroll: zoom · Drag: measure a range · Shift + drag: pan · Double-click: live view" }, canvas, tip);
  const overview = el("canvas", { className: "pw-mini", title: "Whole session · drag to move the viewed window" });
  const source = el("select", { title: "Data source" },
    el("option", { value: "log", textContent: "From log (V=.. I=..)" }),
    el("option", { value: "scpi", textContent: "SCPI supply" }),
    el("option", { value: "demo", textContent: "Simulated" }));
  const presets = [[5, "5 s"], [15, "15 s"], [0, "Whole session"]].map(([seconds, text]) => {
    const item = button(text, "Time span", () => choose(seconds));
    item.dataset.span = seconds;
    return item;
  });
  let spanSeconds = 0;
  const compare = button("Compare with previous run", "Draw the current of the previous run (since the previous boot) as a grey line", () => {
    if (!previousRun.length) return notify("No previous run yet: needs a reboot or Clear data");
    comparing = compare.classList.toggle("on");
    schedule();
  });
  const live = button("▶ Go live", "Return to real time");
  live.hidden = true;
  const pause = button("⏸", "Pause recording");
  const number = (step) => el("input", { type: "number", min: 0, step, placeholder: "--" });
  const setVolts = number(0.01), setAmps = number(0.001), limit = number(10);
  limit.value = 180;
  const hint = el("div", { className: "pw-hint" });
  const facts = el("div", { className: "pw-stats" });
  const issues = el("div", { className: "pw-issues", hidden: true });

  const reset = () => {
    keepRun();
    samples = []; events = []; origin = 0; start = 0; runStart = 0; last = null; mAh = 0; Wh = 0; wantedV = null; unanswered = 0;
    frozen = null; zoom = null; cursor = null; selection = null; live.hidden = true;
    hint.textContent = "";
    facts.textContent = "";
    showIssues([]);
    schedule();
  };
  const save = button("Save CSV", "Save the data to a file", () => {
    if (!samples.length) return notify("No data yet");
    const lines = samples.map((s) => `${((s.t - start) / 1000).toFixed(3)},${s.v},${s.i}`);
    download(`power-${new Date().toISOString().slice(0, 19).replaceAll(":", "-")}.csv`, ["seconds,volts,amps", ...lines].join("\n"));
  });
  const field = (label, input, unit) => el("label", {}, label, input, unit);
  const menu = el("details", { className: "pw-menu" },
    el("summary", { textContent: "⋯", title: "More" }),
    el("div", {}, field("Set", setVolts, "V"), field("Set", setAmps, "A"), save, button("Clear data", "Clear the data and markers", reset)));

  const node = el("div", { className: "power", hidden: true },
    el("div", { className: "pw-top" }, ...presets, live, compare,
      el("label", { className: "pw-limit" }, "Limit", limit, "mA"),
      el("span", { className: "pw-keys", textContent: "Drag: measure · Wheel: zoom · Double-click: show all" }), pause, source, menu),
    facts, issues, hint, chart, el("div", { className: "pw-session" }, el("span", { textContent: "Session" }), overview));

  // ---- data
  function add(volt, amp, t = Date.now()) {
    if (paused) return;
    // Devices may report V and I on separate lines; keep the latest voltage.
    if (volt !== null) wantedV = volt;
    if (amp === null) return;
    runStart ||= t;
    const sample = { t, v: wantedV ?? 0, i: amp };
    start ||= t;
    origin ||= t;
    if (last) {
      // Ignore long gaps so a disconnect does not add imaginary energy.
      const hours = Math.min(t - last.t, 2000) / 3.6e6;
      mAh += ((last.i + sample.i) / 2) * hours * 1000;
      Wh += ((last.v * last.i + sample.v * sample.i) / 2) * hours;
    }
    last = sample;
    samples.push(sample);
    if (samples.length > MAX_SAMPLES) samples.shift();
    schedule();
  }

  // Store the current run, with times relative to its boot, to compare the next one against.
  function keepRun() {
    const run = samples.filter((s) => s.t >= runStart);
    if (run.length < 10 || run.at(-1).t - run[0].t < 2000) return;
    previousRun = run.map((s) => ({ t: s.t - runStart, i: s.i }));
  }

  // Show the scripted minute at once, as if the board had just run it.
  function playDemo() {
    const run = demoRun(), first = Date.now() - 60000;
    origin = first;
    for (const [t, text] of run.log) print(text, first + t * 1000);
    samples = run.samples.map((p) => ({ t: first + p.t, v: p.v, i: p.i }));
    previousRun = run.before.map((p) => ({ t: p.t, i: p.i }));
    start = runStart = first;
    last = samples.at(-1);
    mAh = measure(samples, first, last.t).mAh;
    freeze(last.t);
  }

  function note(text, level, t) {
    let found = FIRMWARE_EVENTS.find(([, , pattern]) => pattern.test(text));
    const state = !found && level !== "error" && text.match(/\b(?:mode|state|phase)\s*=\s*([A-Za-z][\w-]*)/i)?.[1];
    if (state) found = [state, "#8089a6", null, true];
    if (!found && level === "error") {
      const tag = text.match(/^E \(\d+\) ([\w-]+):/)?.[1];
      found = [tag ? "Error " + tag.toUpperCase() : "Error", "#fb7185"];
    }
    if (!found) return;
    let [label, colour, , isState] = found;
    if (label === "Boot" && events.some((e) => e.label.startsWith("Boot") && t - e.t >= MERGE_MS)) label = "Reboot";
    else if (label === "Boot" && events.some((e) => e.label === "Reboot" && t - e.t < MERGE_MS)) return;
    const previous = events.findLast((event) => event.label === label);
    if (previous && Math.abs(t - previous.t) < MERGE_MS) return;
    if (label.startsWith("Boot")) { keepRun(); runStart = t; }
    events.push({ t, label, colour, phase: isState ? label : PHASE_OF[label], bad: level === "error" || level === "crash" || label === "Brownout" || label === "Crash" || label.startsWith("Error") });
    if (events.length > MAX_EVENTS) events.shift();
    schedule();
  }

  // ---- view
  const nowEdge = () => frozen ?? Date.now();
  const seconds = (t, digits) => `${Math.max((t - (origin || t)) / 1000, 0).toFixed(digits)}s`;
  const viewSpan = () => zoom ?? (spanSeconds ? spanSeconds * 1000 : Math.max(nowEdge() - (origin || Date.now()), 60000));
  const freeze = (end) => { frozen = Math.min(end, Date.now()); live.hidden = false; };
  const resume = () => { frozen = null; cursor = null; selection = null; live.hidden = true; schedule(); };
  const threshold = () => (limit.value === "" ? null : Number(limit.value) / 1000);

  function choose(seconds) {
    spanSeconds = seconds;
    zoom = null;
    if (!seconds) resume();
    presets.forEach((p) => p.classList.toggle("on", Number(p.dataset.span) === seconds));
    schedule();
  }

  // Zoom by a factor, keeping the time `at` in place when the view is frozen.
  function scale(factor, at) {
    const width = viewSpan();
    const next = Math.min(Math.max(width * factor, 1000), 3600000);
    if (frozen !== null) {
      const pivot = at ?? frozen - width / 2;
      freeze(pivot + (frozen - pivot) * (next / width));
    }
    zoom = next;
    presets.forEach((p) => p.classList.remove("on"));
    schedule();
  }

  // Put the cursor on a time and stop scrolling so it stays in view.
  function show(t) {
    cursor = t;
    const width = viewSpan();
    const end = nowEdge();
    zoom = width;
    freeze(t >= end - width && t <= end ? end : t + width / 2);
    schedule();
  }

  function schedule() {
    if (queued || node.hidden) return;
    queued = true;
    requestAnimationFrame(draw);
  }

  // Things worth looking at, oldest first.
  function findIssues() {
    const found = events.filter((e) => e.bad).map((e) => ({ t: e.t, title: `✕ ${e.label} (from log)` }));
    const max = threshold();
    const volts = samples.map((s) => s.v).filter((v) => v > 0).sort((a, b) => a - b);
    const floor = volts.length ? volts[Math.floor(volts.length / 2)] * SAG : 0;
    let over = null, sag = null;
    for (const s of samples) {
      if (max !== null && s.i > max) {
        if (over && s.t - over.end <= 1000) {
          if (s.t - over.end > 100) over.count++;
        } else found.push((over = { t: s.t, count: 1 }));
        over.end = s.t;
        over.title = `▲ Current above ${limit.value} mA` + (over.count > 1 ? ` (${over.count} times)` : "");
      }
      if (s.v > 0 && s.v < floor) {
        if (!sag || s.t - sag.end > MERGE_MS) found.push((sag = { t: s.t, title: `⚠ Voltage dip below ${floor.toFixed(1)} V` }));
        sag.end = s.t;
      }
    }
    return found.sort((a, b) => a.t - b.t).slice(-40);
  }

  function showIssues(found) {
    const key = "n" + found.map((f) => f.t + f.title).join();
    if (key === issueKey) return;
    issueKey = key;
    issues.hidden = false;
    issues.replaceChildren(el("span", { textContent: `Anomalies ${found.length}` }),
      ...found.map((f) => el("button", {
        onclick: () => { zoom = Math.min(viewSpan(), 5000); presets.forEach((p) => p.classList.remove("on")); cursor = f.t; freeze(f.t + zoom / 2); schedule(); jump(f.t); },
      }, f.title, el("small", { textContent: seconds(f.t, 2).replace("s", " s") }))));
  }

  function summary(begin, end) {
    const range = selection ?? [begin, end];
    const m = measure(samples, ...range);
    if (!m) {
      return facts.replaceChildren(...["Viewing", "Average", "Peak", "Lowest", "Lowest voltage", "Charge"]
        .map((label) => el("span", {}, label, el("b", { textContent: "—" }))));
    }
    const other = comparing ? measure(previousRun.map((s) => ({ t: s.t + runStart, i: s.i, v: 0 })), ...range) : null;
    const fact = (label, value, unit, delta) => el("span", {}, label, el("b", { textContent: value }), unit,
      ...(delta === undefined ? [] : [el("small", { textContent: ` ${delta >= 0 ? "+" : ""}${delta.toFixed(1)}` })]));
    facts.replaceChildren(
      fact(selection ? "Measured" : "Viewing", ((range[1] - range[0]) / 1000).toFixed(2), "s"),
      fact("Average", milli(m.average), "mA", other ? (m.average - other.average) * 1000 : undefined),
      fact("Peak", milli(m.peak), "mA", other ? (m.peak - other.peak) * 1000 : undefined),
      fact("Lowest", milli(m.low), "mA"), fact("Lowest voltage", m.volts.toFixed(2), "V"),
      fact("Charge", m.mAh.toFixed(3), "mAh"),
      ...(selection ? [
        button("Zoom to range", "Zoom to the measured range", () => {
          zoom = Math.max(selection[1] - selection[0], 1000);
          presets.forEach((p) => p.classList.remove("on"));
          freeze((selection[0] + selection[1]) / 2 + zoom / 2);
          selection = null;
          schedule();
        }),
        button("✕ clear range", "Clear the measured range", () => { selection = null; schedule(); }),
      ] : []));
  }

  // Lines keep the lowest and highest value of each pixel, so short spikes survive zooming out.
  function trace(ctx, list, x, y, key, step) {
    ctx.beginPath();
    let column = null, low = 0, high = 0, first = true;
    const flush = () => {
      if (column === null) return;
      const px = column * step;
      first ? ctx.moveTo(px, y(low)) : ctx.lineTo(px, y(low));
      if (high !== low) ctx.lineTo(px, y(high));
      first = false;
    };
    for (const s of list) {
      const next = Math.round(x(s.t) / step);
      if (next !== column) { flush(); column = next; low = high = s[key]; }
      else { low = Math.min(low, s[key]); high = Math.max(high, s[key]); }
    }
    flush();
    ctx.stroke();
  }

  function fit(target) {
    const ratio = devicePixelRatio;
    target.width = target.clientWidth * ratio;
    target.height = target.clientHeight * ratio;
    const ctx = target.getContext("2d");
    ctx.scale(ratio, ratio);
    return ctx;
  }

  function drawOverview(begin, end, found) {
    if (!overview.clientWidth) return;
    const ctx = fit(overview);
    const width = overview.clientWidth, height = overview.clientHeight;
    const first = origin || samples[0]?.t;
    if (!first || !samples.length) return;
    const total = Math.max((frozen === null ? Date.now() : samples.at(-1).t) - first, 1000);
    const max = samples.reduce((a, s) => Math.max(a, s.i), 0.001);
    const x = (t) => ((t - first) / total) * width;
    ctx.strokeStyle = AMP_COLOUR;
    ctx.lineWidth = 1.3;
    trace(ctx, samples, x, (v) => height - 3 - (v / max) * (height - 6), "i", 1);
    ctx.fillStyle = "#f4707f";
    for (const f of found) ctx.fillRect(x(f.t) - 1, 0, 2, 6);
    const left = Math.max(x(begin), 0);
    ctx.fillStyle = "#6e8bff2b";
    ctx.strokeStyle = "#6e8bff";
    ctx.fillRect(left, 0, Math.min(x(end), width) - left, height);
    ctx.strokeRect(left + 0.5, 0.5, Math.min(x(end), width) - left - 1, height - 1);
    overview.map = { first, total, width };
  }

  // A round axis maximum that splits into four readable steps.
  function axisTop(value) {
    if (value > 50) return Math.ceil(value / 50) * 50;
    const unit = 10 ** Math.floor(Math.log10(value));
    return [1, 2, 4, 6, 8, 10].map((n) => n * unit).find((n) => n >= value);
  }

  function draw() {
    queued = false;
    if (node.hidden) return;
    const range = viewSpan();
    // A young session fills the window from the left instead of showing time before it began.
    const end = frozen === null && origin ? Math.max(nowEdge(), origin + range) : nowEdge();
    const begin = end - range;
    const found = findIssues();
    summary(begin, end);
    showIssues(found);
    drawOverview(begin, end, found);
    if (!canvas.clientWidth || !canvas.clientHeight) return;
    const ctx = fit(canvas);
    const width = canvas.clientWidth, height = canvas.clientHeight;
    const left = 44, right = 8, top = 36, w = width - left - right;
    const voltHeight = Math.max(44, height * 0.22);
    const current = { y: top, h: Math.max(height - top - voltHeight - 34, 20) };
    const voltage = { y: current.y + current.h + 16, h: voltHeight };
    const floorY = voltage.y + voltage.h;
    const shown = samples.filter((s) => s.t >= begin && s.t <= end);
    geometry = { left, width: w, end, range };
    const x = (t) => left + ((t - begin) / range) * w;
    const max = threshold();
    const ghost = comparing ? previousRun.map((s) => ({ t: s.t + runStart, i: s.i })).filter((s) => s.t >= begin && s.t <= end) : [];
    const highest = (list, key, floor) => list.reduce((a, s) => Math.max(a, s[key]), floor);
    const maxI = axisTop(Math.max(highest(shown, "i", 0.001), highest(ghost, "i", 0), max ?? 0) * 1000) / 1000;
    const lowV = shown.reduce((a, s) => Math.min(a, s.v), Infinity);
    const highV = Math.max(highest(shown, "v", 0), Number(setVolts.value) || 0);
    const minV = shown.length ? Math.max(Math.floor((lowV - 0.03) * 10) / 10, 0) : 4.5;
    const topV = shown.length ? highV + 0.08 : 5.1;
    const yI = (v) => current.y + current.h - (Math.max(v, 0) / maxI) * current.h;
    const yV = (v) => voltage.y + voltage.h - ((v - minV) / (topV - minV)) * voltage.h;

    ctx.font = "11px ui-monospace, Menlo, monospace";
    ctx.textBaseline = "middle";
    const rule = (x1, y1, x2, y2, colour, dash = []) => {
      ctx.strokeStyle = colour;
      ctx.lineWidth = 1;
      ctx.setLineDash(dash);
      ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
      ctx.setLineDash([]);
    };
    const write = (text, px, py, colour = "#848b9e", align = "left") => {
      ctx.textAlign = align;
      ctx.fillStyle = colour;
      ctx.fillText(text, px, py);
    };

    // state strip
    const changes = events.filter((e) => e.phase);
    // Until the log names a state, the board is simply running.
    if (samples.length && (!changes.length || changes[0].t - origin > 500)) changes.unshift({ t: origin, phase: "Running" });
    for (const [n, event] of changes.entries()) {
      const next = changes[n + 1]?.t ?? (samples.at(-1)?.t ?? end);
      if (next < begin || event.t > end) continue;
      const name = event.phase;
      const from = Math.max(x(event.t), left), to = Math.min(x(next), left + w);
      if (to - from < 2) continue;
      ctx.fillStyle = name === "Light sleep" ? "#1a2233" : "#1a1e28";
      ctx.fillRect(from + 1, 0, to - from - 2, 15);
      if (ctx.measureText(name).width < to - from - 8) write(name, from + 5, 8, "#aab1c5");
    }

    // grid
    for (let n = 0; n <= 4; n++) {
      const value = (maxI * n) / 4;
      rule(left, yI(value), left + w, yI(value), "#1c212c");
      write(String(+(value * 1000).toFixed(1)), 4, yI(value));
    }
    const voltStep = topV - minV < 0.45 ? 0.1 : topV - minV < 2 ? 0.5 : 1;
    for (let v = Math.ceil(minV / voltStep) * voltStep; v <= topV; v += voltStep) {
      rule(left, yV(v), left + w, yV(v), "#1c212c");
      write(v.toFixed(1), 4, yV(v));
    }
    write("Current (mA)", left + 4, current.y + 7, "#e5e8f0");
    write("Volt (V)", left + 4, voltage.y + 7, "#e5e8f0");

    // time axis, on round seconds
    const span = range / 1000;
    const step = span > 1200 ? 300 : span > 300 ? 60 : span > 90 ? 20 : span > 30 ? 10 : span > 10 ? 5 : span > 4 ? 1 : 0.5;
    const zero = origin || begin;
    for (let t = Math.ceil((begin - zero) / 1000 / step) * step; zero + t * 1000 <= end; t += step) {
      write(t.toFixed(step < 1 ? 1 : 0) + "s", Math.min(Math.max(x(zero + t * 1000), left + 10), left + w - 14), height - 8, "#848b9e", "center");
    }

    if (selection) {
      ctx.fillStyle = "#6e8bff1f";
      ctx.fillRect(x(selection[0]), current.y, x(selection[1]) - x(selection[0]), floorY - current.y);
      for (const t of selection) rule(x(t), current.y, x(t), floorY, "#6e8bff");
    }
    if (max !== null) {
      rule(left, yI(max), left + w, yI(max), "#f4707f99", [4, 4]);
      write("limit", left + w - 2, yI(max) - 8, "#f4707f", "right");
    }

    ctx.save();
    ctx.beginPath();
    ctx.rect(left, current.y, w, current.h);
    ctx.clip();
    ctx.lineWidth = 1.6;
    if (ghost.length) { ctx.strokeStyle = "#8b93a7bf"; trace(ctx, ghost, x, yI, "i", 1); ctx.lineWidth = 1.6; }
    ctx.strokeStyle = AMP_COLOUR;
    trace(ctx, shown, x, yI, "i", 1);
    if (max !== null) {
      ctx.fillStyle = "#f4707f";
      for (const s of shown) if (s.i > max) ctx.fillRect(x(s.t) - 1, yI(s.i) - 2, 3, 3);
    }
    ctx.restore();
    ctx.lineWidth = 1.6;
    ctx.strokeStyle = VOLT_COLOUR;
    trace(ctx, shown, x, yV, "v", 1);

    // event markers, in two rows of boxed labels
    const used = [-99, -99];
    for (const event of events) {
      if (event.t < begin || event.t > end) continue;
      const px = x(event.t);
      rule(px, 18, px, floorY, event.bad ? "#f4707fe6" : "#4a516599");
      ctx.font = "9.5px ui-monospace, Menlo, monospace";
      const box = ctx.measureText(event.label).width + 8;
      const row = used[0] <= px ? 0 : used[1] <= px ? 1 : -1;
      if (row >= 0) {
        used[row] = px + box + 2;
        ctx.fillStyle = event.bad ? "#5a2430" : "#262c3a";
        ctx.fillRect(px, 18 + row * 9, box, 10);
        write(event.label, px + 4, 23.5 + row * 9, event.bad ? "#ffd5da" : "#cfd4e2");
      }
      ctx.font = "11px ui-monospace, Menlo, monospace";
    }

    if (cursor !== null && cursor >= begin && cursor <= end) rule(x(cursor), current.y, x(cursor), floorY, "#ffffff");
    // The view can scroll away from a resting pointer; drop the stale tooltip.
    if (hover !== null && (hover < begin || hover > end)) { hover = null; tip.hidden = true; }
    if (hover !== null && shown.length) {
      rule(x(hover), current.y, x(hover), floorY, "#e5e8f055");
      let near = shown[0];
      for (const s of shown) if (Math.abs(s.t - hover) < Math.abs(near.t - hover)) near = s;
      for (const [y, colour] of [[yI(near.i), AMP_COLOUR], [yV(near.v), VOLT_COLOUR]]) {
        ctx.fillStyle = colour;
        ctx.strokeStyle = "#0a0c10";
        ctx.lineWidth = 2;
        ctx.beginPath(); ctx.arc(x(hover), y, 4, 0, 7); ctx.fill(); ctx.stroke();
      }
    }
    if (!shown.length) {
      const lines = source.value === "log"
        ? ["The log has no readings yet, so nothing can be drawn", "Firmware must print: V=5.02 I=38.5mA (needs a sensor such as an INA219)"]
        : ["No current data yet"];
      lines.forEach((line, n) => write(line, left + w / 2, current.y + current.h / 2 + n * 18, "#848b9e", "center"));
    }
  }

  // ---- pointer
  const timeAt = (offset) => {
    const { left, width, end, range } = geometry;
    return end - range + (Math.min(Math.max(offset - left, 0), width) / width) * range;
  };
  const eventAt = (t) => events
    .filter((event) => Math.abs(event.t - t) < (8 / geometry.width) * geometry.range)
    .sort((a, b) => Math.abs(a.t - t) - Math.abs(b.t - t))[0];

  function inspect(e) {
    const t = timeAt(e.offsetX);
    hover = t;
    // Nearest sample, only when it is close enough to belong to this spot.
    let near = null;
    for (const s of samples) if (!near || Math.abs(s.t - t) < Math.abs(near.t - t)) near = s;
    if (near && Math.abs(near.t - t) > Math.max(1000, geometry.range / 20)) near = null;
    const lines = [seconds(t, 2)];
    if (near) lines.push(`${near.v.toFixed(2)} V`, `${milli(near.i)} mA`, `${(near.v * near.i).toFixed(3)} W`);
    const event = eventAt(t);
    if (event) lines.push(event.label);
    tip.textContent = lines.join("\n");
    tip.hidden = false;
    tip.style.left = `${e.offsetX + 130 > canvas.clientWidth ? e.offsetX - 105 : e.offsetX + 14}px`;
    tip.style.top = `${Math.max(Math.min(e.offsetY + 10, canvas.clientHeight - 90), 0)}px`;
    // While the view holds still, the log follows the pointer.
    if (frozen !== null && Date.now() - lastJump > 80) { lastJump = Date.now(); jump(t); }
    schedule();
  }

  canvas.onwheel = (e) => {
    if (!geometry) return;
    e.preventDefault();
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      zoom = geometry.range;
      freeze(geometry.end + (e.deltaX / geometry.width) * geometry.range);
      schedule();
    } else scale(Math.exp(e.deltaY * (e.ctrlKey ? 0.01 : 0.002)), timeAt(e.offsetX));
  };
  canvas.onpointerdown = (e) => {
    if (!geometry || e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.offsetX, t: timeAt(e.offsetX), end: geometry.end, pan: e.shiftKey, moved: false };
  };
  canvas.onpointermove = (e) => {
    if (!geometry) return;
    if (!drag) return inspect(e);
    if (Math.abs(e.offsetX - drag.x) > 4) drag.moved = true;
    if (!drag.moved) return;
    tip.hidden = true;
    hover = null;
    // Freeze first, so the samples under the pointer do not slide while dragging.
    zoom = geometry.range;
    if (drag.pan) freeze(drag.end - ((e.offsetX - drag.x) / geometry.width) * geometry.range);
    else {
      freeze(drag.end);
      selection = [drag.t, timeAt(e.offsetX)].sort((a, b) => a - b);
    }
    schedule();
  };
  canvas.onpointerup = (e) => {
    if (!drag) return;
    const { moved } = drag;
    drag = null;
    if (moved) return;
    // A plain click: snap to a marker and show that moment in the log.
    selection = null;
    const at = timeAt(e.offsetX);
    const t = eventAt(at)?.t ?? at;
    show(t);
    jump(t);
  };
  canvas.onpointerleave = () => { hover = null; tip.hidden = true; schedule(); };
  canvas.ondblclick = () => choose(spanSeconds);

  // Drag on the overview to move the window through the whole session.
  const seek = (e) => {
    if (!overview.map) return;
    const { first, total, width } = overview.map;
    zoom = viewSpan();
    freeze(first + (e.offsetX / width) * total + zoom / 2);
    presets.forEach((p) => p.classList.remove("on"));
    schedule();
  };
  overview.onpointerdown = (e) => { overview.setPointerCapture(e.pointerId); seek(e); };
  overview.onpointermove = (e) => { if (e.buttons & 1) seek(e); };

  live.onclick = () => { resume(); if (!zoom) return; zoom = null; choose(spanSeconds); };
  pause.onclick = () => { paused = pause.classList.toggle("on"); last = null; };
  source.onchange = () => { reset(); if (source.value === "demo") playDemo(); };
  setVolts.oninput = limit.oninput = schedule;
  choose(0);
  new ResizeObserver(() => schedule()).observe(chart);

  function tick() {
    // Stop when the pane is closed or the view is hidden.
    if (!node.isConnected || node.hidden) { clearInterval(timer); timer = null; return; }
    if (source.value === "scpi" && !paused) {
      if (!isOpen()) hint.textContent = "The supply port is not connected.";
      else if (unanswered < MAX_UNANSWERED) {
        unanswered++;
        hint.textContent = "";
        send(SCPI_QUERY);
      } else {
        hint.textContent = "This device does not answer SCPI, so polling stopped. Check you picked the supply's port, then choose ⋯ › Clear data to try again.";
      }
    }
    if (frozen === null) schedule();
  }

  return {
    node,
    clear: reset,
    relative: (t) => ((t - (origin || t)) / 1000).toFixed(2),
    mark: show,
    toggle(visible) {
      node.hidden = !visible;
      if (visible && !timer) timer = setInterval(tick, 200);
      schedule();
    },
    // Returns true when the line was only a reply to our own query.
    feed(text, level, t = Date.now()) {
      origin ||= t;
      // Events are kept even while the view is closed, so opening it shows the past.
      if (!SCPI_REPLY.test(text)) note(text, level, t);
      if (node.hidden || source.value === "demo") return false;
      if (source.value === "scpi") {
        const reply = text.match(SCPI_REPLY);
        if (reply) {
          unanswered = 0;
          add(Number(reply[1]), Number(reply[2]), t);
        }
        return reply !== null;
      }
      const volt = scaled(text.match(VOLT_RE)), amp = scaled(text.match(AMP_RE));
      if (volt !== null || amp !== null) add(volt, amp, t);
      return READING_ONLY.test(text);
    },
  };
}
