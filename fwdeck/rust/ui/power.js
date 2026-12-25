// Debug view: voltage and current over time, with firmware events from the log on the same axis.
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
// [label, colour, pattern]; the first match wins.
const FIRMWARE_EVENTS = [
  ["Crash", "#ff4d6d", /Guru Meditation|panic'ed|HardFault|Fatal error|assert failed|Stack overflow/i],
  ["Boot", "#d69cff", /^rst:0x|^ESP-ROM:|Booting Zephyr|\*\*\* Booting|^\[Boot\]/],
  ["Brownout", "#ff4d6d", /brownout/i],
  ["Sleep", "#8089a6", /deep.?sleep|light.?sleep|entering sleep|going to sleep/i],
  ["WiFi", "#5ddc8a", /got ip|sta ip:|connected with ip|wifi:connected/i],
  ["MQTT", "#56d4dd", /mqtt.*(connected successfully|connected to|: connected)/i],
  ["BLE", "#4f8cff", /(ble|bt).*(connected|advertising start)/i],
];

function scaled(match) {
  if (!match) return null;
  const unit = (match[1] || match[3] || "").toLowerCase().replace("_", "");
  return Number(match[2]) * (unit[0] === "m" ? 1e-3 : unit[0] === "u" ? 1e-6 : 1);
}

const timeText = (t, precise) => {
  const date = new Date(t);
  const text = date.toLocaleTimeString("vi-VN", { hour12: false });
  return precise ? `${text}.${Math.floor(date.getMilliseconds() / 100)}` : text;
};

// `send` writes to the serial port, `isOpen` tells whether it is connected,
// `jump` scrolls the log to a time (ms), `flip` swaps the split direction.
function makePower(send, isOpen, jump, flip) {
  const button = (textContent, title, onclick) => el("button", { textContent, title, onclick });

  // ---- state
  let samples = [], events = [];
  let start = 0, last = null, mAh = 0, Wh = 0, wantedV = null, unanswered = 0;
  let paused = false, queued = false, timer = null;
  // View: `frozen` is the right edge when not live, `zoom` the width in ms when not the preset.
  let frozen = null, zoom = null, cursor = null, hover = null, drag = null, selection = null, geometry = null;

  // ---- controls
  const canvas = el("canvas");
  const tip = el("div", { className: "pw-tip", hidden: true });
  const chart = el("div", { className: "pw-chart", title: "Cuộn: zoom · Kéo: di chuyển · Shift + kéo: phóng một vùng · Nhấp đúp: trở lại" }, canvas, tip);
  const source = el("select", { title: "Nguồn số liệu" },
    el("option", { value: "log", textContent: "Từ log (V=.. I=..)" }),
    el("option", { value: "scpi", textContent: "Nguồn SCPI" }),
    el("option", { value: "demo", textContent: "Giả lập" }));
  const span = el("select", { title: "Khoảng thời gian" },
    ...[[10, "10 giây"], [30, "30 giây"], [60, "60 giây"], [300, "5 phút"], [1800, "30 phút"]]
      .map(([value, textContent]) => el("option", { value, textContent })));
  span.value = 60;
  const live = button("▶ Trực tiếp", "Quay lại thời gian thực");
  live.hidden = true;
  const pause = button("⏸", "Tạm dừng ghi số liệu");
  const number = (step) => el("input", { type: "number", min: 0, step, placeholder: "--" });
  const setVolts = number(0.01), setAmps = number(0.001), limitAmps = number(0.001);

  const output = () => el("b", { textContent: "--" });
  const volts = output(), amps = output(), watts = output(), charge = output(), energy = output(), clock = output();
  const card = (className, label, value, unit) => el("div", { className: "pw-card " + className },
    el("small", { textContent: label }), el("span", {}, value, el("i", { textContent: unit })));
  const ampCard = card("pw-a", "Dòng điện", amps, "A");
  const hint = el("div", { className: "pw-hint" });
  const stats = el("div", { className: "pw-stats" });

  const reset = () => {
    samples = []; events = []; start = 0; last = null; mAh = 0; Wh = 0; wantedV = null; unanswered = 0;
    frozen = null; zoom = null; cursor = null; live.hidden = true;
    hint.textContent = "";
    stats.textContent = "";
    for (const item of [clock, charge, energy, watts, volts, amps]) item.textContent = "--";
    schedule();
  };
  const save = button("Lưu CSV", "Lưu số liệu ra file", () => {
    if (!samples.length) return notify("Chưa có số liệu");
    const lines = samples.map((s) => `${((s.t - start) / 1000).toFixed(3)},${s.v},${s.i}`);
    download(`power-${new Date().toISOString().slice(0, 19).replaceAll(":", "-")}.csv`, ["seconds,volts,amps", ...lines].join("\n"));
  });
  const field = (label, input, unit) => el("label", {}, label, input, unit);
  const menu = el("details", { className: "pw-menu" },
    el("summary", { textContent: "⋯", title: "Thêm" }),
    el("div", {}, field("Set", setVolts, "V"), field("Set", setAmps, "A"), field("Limit", limitAmps, "A"),
      save, button("Xoá số liệu", "Xoá số liệu và mốc", reset)));

  const node = el("div", { className: "power", hidden: true },
    el("div", { className: "pw-top" }, source, span,
      button("−", "Thu nhỏ", () => scale(1.6)), button("+", "Phóng to", () => scale(1 / 1.6)),
      pause, live, button("⇆", "Đổi bố cục: ngang / dọc", flip), menu),
    el("div", { className: "pw-cards" }, card("pw-v", "Điện áp", volts, "V"), ampCard,
      card("", "Công suất", watts, "W"), card("", "Điện lượng", charge, "mAh"),
      card("", "Năng lượng", energy, "Wh"), card("", "Thời gian", clock, "")),
    hint, chart, stats);

  // ---- data
  function add(volt, amp) {
    if (paused) return;
    // Devices may report V and I on separate lines; keep the latest voltage.
    if (volt !== null) wantedV = volt;
    if (amp === null) return;
    const t = Date.now();
    const sample = { t, v: wantedV ?? 0, i: amp };
    start ||= t;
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

  function note(text, level, t) {
    let found = FIRMWARE_EVENTS.find(([, , pattern]) => pattern.test(text));
    if (!found && level === "error") found = ["Lỗi", "#fb7185"];
    if (!found) return;
    const [label, colour] = found;
    const previous = events.findLast((event) => event.label === label);
    if (previous && Math.abs(t - previous.t) < MERGE_MS) return;
    events.push({ t, label, colour });
    if (events.length > MAX_EVENTS) events.shift();
    schedule();
  }

  // ---- view
  const viewSpan = () => zoom ?? Number(span.value) * 1000;
  const freeze = (end) => { frozen = Math.min(end, Date.now()); live.hidden = false; };
  const resume = () => { frozen = null; cursor = null; live.hidden = true; schedule(); };

  // Zoom by a factor, keeping the time `at` in place when the view is frozen.
  function scale(factor, at) {
    const width = viewSpan();
    const next = Math.min(Math.max(width * factor, 1000), 3600000);
    if (frozen !== null) {
      const pivot = at ?? frozen - width / 2;
      freeze(pivot + (frozen - pivot) * (next / width));
    }
    zoom = next;
    schedule();
  }

  // Put the cursor on a time and stop scrolling so it stays in view.
  function show(t) {
    cursor = t;
    const width = viewSpan();
    const end = frozen ?? Date.now();
    freeze(t >= end - width && t <= end ? end : t + width / 2);
    schedule();
  }

  function schedule() {
    if (queued || node.hidden) return;
    queued = true;
    requestAnimationFrame(draw);
  }

  function readouts() {
    const now = samples.at(-1);
    if (!now) return;
    const seconds = Math.floor((now.t - start) / 1000);
    clock.textContent = [seconds / 3600, (seconds / 60) % 60, seconds % 60]
      .map((n) => String(Math.floor(n)).padStart(2, "0")).join(":");
    charge.textContent = mAh.toFixed(2);
    energy.textContent = Wh.toFixed(4);
    watts.textContent = (now.v * now.i).toFixed(3);
    volts.textContent = now.v.toFixed(2);
    amps.textContent = now.i.toFixed(3);
    ampCard.classList.toggle("over", limitAmps.value !== "" && now.i > Number(limitAmps.value));
  }

  function draw() {
    queued = false;
    if (node.hidden) return;
    readouts();
    if (!canvas.clientWidth || !canvas.clientHeight) return;
    const ratio = devicePixelRatio;
    const width = (canvas.width = canvas.clientWidth * ratio);
    const height = (canvas.height = canvas.clientHeight * ratio);
    const ctx = canvas.getContext("2d");
    const left = 40 * ratio, right = 46 * ratio, top = 8 * ratio, bottom = 16 * ratio;
    const w = width - left - right, h = height - top - bottom;
    const range = viewSpan();
    const end = frozen ?? Date.now();
    const begin = end - range;
    const shown = samples.filter((s) => s.t >= begin && s.t <= end);
    geometry = { left: left / ratio, width: w / ratio, end, range };
    const ceiling = (values, floor) => values.reduce((a, b) => Math.max(a, b), floor) * 1.15;
    const maxV = ceiling(shown.map((s) => s.v).concat(Number(setVolts.value) || 0), 1);
    const maxI = ceiling(shown.map((s) => s.i).concat(Number(limitAmps.value) || 0), 0.01);
    const x = (t) => left + ((t - begin) / range) * w;
    const vertical = (t, colour, dash = []) => {
      ctx.strokeStyle = colour;
      ctx.setLineDash(dash.map((d) => d * ratio));
      ctx.beginPath(); ctx.moveTo(x(t), top); ctx.lineTo(x(t), top + h); ctx.stroke();
      ctx.setLineDash([]);
    };

    ctx.font = `${10 * ratio}px ui-monospace, monospace`;
    ctx.lineWidth = ratio;
    const columns = w / ratio < 420 ? 3 : 5;
    for (let n = 0; n <= 5; n++) {
      const y = top + (h * n) / 5;
      ctx.strokeStyle = "#232c48";
      ctx.beginPath(); ctx.moveTo(left, y); ctx.lineTo(left + w, y); ctx.stroke();
      ctx.textAlign = "right";
      ctx.fillStyle = "#ffd84d";
      ctx.fillText((maxV * (1 - n / 5)).toFixed(1), left - 4 * ratio, y + 3 * ratio);
      ctx.textAlign = "left";
      ctx.fillStyle = "#4fb4ff";
      ctx.fillText((maxI * (1 - n / 5)).toFixed(3), left + w + 4 * ratio, y + 3 * ratio);
    }
    for (let n = 0; n <= columns; n++) {
      const t = begin + (range * n) / columns;
      vertical(t, "#232c48");
      ctx.textAlign = n === 0 ? "left" : n === columns ? "right" : "center";
      ctx.fillStyle = "#7d8597";
      ctx.fillText(timeText(t, range < 20000), x(t), height - 4 * ratio);
    }

    let labelEnd = 0;
    ctx.textAlign = "left";
    for (const event of events) {
      if (event.t < begin || event.t > end) continue;
      vertical(event.t, event.colour);
      ctx.fillStyle = event.colour;
      // Skip a label that would cover the previous one.
      if (x(event.t) >= labelEnd) {
        ctx.fillText(event.label, x(event.t) + 3 * ratio, top + 10 * ratio);
        labelEnd = x(event.t) + ctx.measureText(event.label).width + 8 * ratio;
      }
    }

    const line = (key, max, colour) => {
      ctx.strokeStyle = colour;
      ctx.lineWidth = 1.5 * ratio;
      ctx.beginPath();
      shown.forEach((s, n) => {
        const y = top + h - (Math.max(s[key], 0) / max) * h;
        n ? ctx.lineTo(x(s.t), y) : ctx.moveTo(x(s.t), y);
      });
      ctx.stroke();
      ctx.lineWidth = ratio;
    };
    line("v", maxV, "#ffd84d");
    line("i", maxI, "#4fb4ff");
    if (limitAmps.value !== "") {
      const y = top + h - (Number(limitAmps.value) / maxI) * h;
      ctx.strokeStyle = "#fb7185";
      ctx.setLineDash([5 * ratio, 4 * ratio]);
      ctx.beginPath(); ctx.moveTo(left, y); ctx.lineTo(left + w, y); ctx.stroke();
      ctx.setLineDash([]);
    }
    if (cursor !== null && cursor >= begin && cursor <= end) vertical(cursor, "#ffffff");
    // The view can scroll away from a resting pointer; drop the stale tooltip.
    if (hover !== null && (hover < begin || hover > end)) { hover = null; tip.hidden = true; }
    if (hover !== null) vertical(hover, "#8089a6", [3, 3]);
    if (selection) {
      ctx.fillStyle = "#7c6cff40";
      ctx.fillRect(x(selection[0]), top, x(selection[1]) - x(selection[0]), h);
    }

    if (shown.length) {
      let low = Infinity, high = -Infinity, total = 0;
      for (const s of shown) { low = Math.min(low, s.i); high = Math.max(high, s.i); total += s.i; }
      stats.textContent = `Đang xem ${(range / 1000).toFixed(range < 20000 ? 1 : 0)}s · I min ${low.toFixed(3)} · tb ${(total / shown.length).toFixed(3)} · max ${high.toFixed(3)} A`;
    } else {
      stats.textContent = "";
      ctx.textAlign = "center";
      ctx.fillStyle = "#7d8597";
      ctx.fillText("Chưa có số liệu dòng điện", left + w / 2, top + h / 2);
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
    const lines = [timeText(t, true)];
    if (near) lines.push(`${near.v.toFixed(2)} V`, `${near.i.toFixed(3)} A`, `${(near.v * near.i).toFixed(3)} W`);
    const event = eventAt(t);
    if (event) lines.push(event.label);
    tip.textContent = lines.join("\n");
    tip.hidden = false;
    tip.style.left = `${e.offsetX + 130 > canvas.clientWidth ? e.offsetX - 105 : e.offsetX + 14}px`;
    tip.style.top = `${Math.max(Math.min(e.offsetY + 10, canvas.clientHeight - 90), 0)}px`;
    schedule();
  }

  canvas.onwheel = (e) => {
    if (!geometry) return;
    e.preventDefault();
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      freeze(geometry.end + (e.deltaX / geometry.width) * geometry.range);
      schedule();
    } else scale(Math.exp(e.deltaY * (e.ctrlKey ? 0.01 : 0.002)), timeAt(e.offsetX));
  };
  canvas.onpointerdown = (e) => {
    if (!geometry || e.button !== 0) return;
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.offsetX, t: timeAt(e.offsetX), end: geometry.end, select: e.shiftKey, moved: false };
  };
  canvas.onpointermove = (e) => {
    if (!geometry) return;
    if (!drag) return inspect(e);
    if (Math.abs(e.offsetX - drag.x) > 4) drag.moved = true;
    if (!drag.moved) return;
    tip.hidden = true;
    hover = null;
    if (drag.select) selection = [drag.t, timeAt(e.offsetX)].sort((a, b) => a - b);
    else freeze(drag.end - ((e.offsetX - drag.x) / geometry.width) * geometry.range);
    schedule();
  };
  canvas.onpointerup = (e) => {
    if (!drag) return;
    const { moved } = drag;
    drag = null;
    if (selection) {
      zoom = Math.max(selection[1] - selection[0], 1000);
      freeze((selection[0] + selection[1]) / 2 + zoom / 2);
      selection = null;
      return schedule();
    }
    if (moved) return;
    // A plain click: snap to a marker and show that moment in the log.
    const at = timeAt(e.offsetX);
    const t = eventAt(at)?.t ?? at;
    show(t);
    jump(t);
  };
  canvas.onpointerleave = () => { hover = null; tip.hidden = true; schedule(); };
  canvas.ondblclick = () => { zoom = null; resume(); };

  live.onclick = resume;
  pause.onclick = () => { paused = pause.classList.toggle("on"); last = null; };
  span.onchange = () => { zoom = null; schedule(); };
  source.onchange = reset;
  setVolts.oninput = limitAmps.oninput = schedule;
  new ResizeObserver(() => schedule()).observe(chart);

  function tick() {
    // Stop when the pane is closed or the view is hidden.
    if (!node.isConnected || node.hidden) { clearInterval(timer); timer = null; return; }
    if (source.value === "demo") {
      const t = Date.now() / 1000;
      const spike = Math.random() < 0.06 ? 0.12 + Math.random() * 0.1 : 0;
      add(4.97 + Math.random() * 0.02, 0.066 + 0.006 * Math.sin(t) + Math.random() * 0.008 + spike);
    } else if (source.value === "scpi" && !paused) {
      if (!isOpen()) hint.textContent = "Chưa kết nối cổng của nguồn.";
      else if (unanswered < MAX_UNANSWERED) {
        unanswered++;
        hint.textContent = "";
        send(SCPI_QUERY);
      } else {
        hint.textContent = "Thiết bị này không trả lời SCPI, đã ngừng hỏi. Kiểm tra đúng cổng của nguồn rồi chọn ⋯ › Xoá số liệu để thử lại.";
      }
    }
    if (frozen === null) schedule();
  }

  return {
    node,
    clear: reset,
    mark: show,
    toggle(visible) {
      node.hidden = !visible;
      if (visible && !timer) timer = setInterval(tick, 200);
      schedule();
    },
    // Returns true when the line was only a reply to our own query.
    feed(text, level, t = Date.now()) {
      // Events are kept even while the view is closed, so opening it shows the past.
      if (!SCPI_REPLY.test(text)) note(text, level, t);
      if (node.hidden || source.value === "demo") return false;
      if (source.value === "scpi") {
        const reply = text.match(SCPI_REPLY);
        if (reply) {
          unanswered = 0;
          add(Number(reply[1]), Number(reply[2]));
        }
        return reply !== null;
      }
      const volt = scaled(text.match(VOLT_RE)), amp = scaled(text.match(AMP_RE));
      if (volt !== null || amp !== null) add(volt, amp);
      return false;
    },
  };
}
