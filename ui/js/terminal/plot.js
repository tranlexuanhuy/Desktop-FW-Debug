"use strict";
// Line chart of `name=value` pairs found in the serial log.

const SERIES = ["#4f8cff", "#5ddc8a", "#ffd166", "#ff6b6b", "#d69cff", "#56d4dd"];
const POINTS = 200;

function parseValues(line) {
  if (/^\s*-?\d+(\.\d+)?(\s*[,;\t]\s*-?\d+(\.\d+)?)+\s*$/.test(line))
    return line.split(/[,;\t]/).map((v, i) => ["ch" + (i + 1), Number(v)]);
  // name=value or name:value; the lookahead skips hex (0x13) and IP addresses.
  return [...line.matchAll(/\b([A-Za-z_]\w*)\s*[=:]\s*(-?\d+(?:\.\d+)?)(?!\.?\d|x)/g)]
    .map((m) => [m[1], Number(m[2])]);
}

function makePlot() {
  const canvas = el("canvas");
  const legend = el("div", { className: "legend" });
  const node = el("div", { className: "plot", hidden: true }, legend, canvas);
  const series = new Map();
  let tick = 0;
  let queued = false;

  function draw() {
    queued = false;
    if (node.hidden) return;
    const width = (canvas.width = canvas.clientWidth * devicePixelRatio);
    const height = (canvas.height = canvas.clientHeight * devicePixelRatio);
    const ctx = canvas.getContext("2d");
    const shown = [...series.values()].filter((s) => !s.off);
    const all = shown.flatMap((s) => s.points.filter((p) => p[0] > tick - POINTS).map((p) => p[1]));
    ctx.font = `${10 * devicePixelRatio}px ui-monospace, monospace`;
    ctx.fillStyle = "#7d8597";
    if (!all.length) return ctx.fillText("Waiting for data like name=123 or 1,2,3", 8, height / 2);
    let low = Math.min(...all), high = Math.max(...all);
    if (low === high) { low -= 1; high += 1; }
    const y = (v) => height - 6 - ((v - low) / (high - low)) * (height - 18);
    const x = (t) => ((t - (tick - POINTS)) / POINTS) * width;
    for (const s of shown) {
      ctx.strokeStyle = ctx.fillStyle = s.colour;
      ctx.lineWidth = 1.5 * devicePixelRatio;
      ctx.beginPath();
      s.points.forEach(([t, v], i) => (i ? ctx.lineTo(x(t), y(v)) : ctx.moveTo(x(t), y(v))));
      ctx.stroke();
      const last = s.points.at(-1);
      ctx.fillRect(x(last[0]) - 3, y(last[1]) - 3, 6, 6);
    }
    ctx.fillStyle = "#7d8597";
    ctx.fillText(String(high), 4, 11 * devicePixelRatio);
    ctx.fillText(String(low), 4, height - 4);
  }

  function renderLegend() {
    legend.replaceChildren(...[...series].map(([name, s]) => {
      const swatch = el("i");
      swatch.style.background = s.colour;
      const item = el("button", { className: s.off ? "off" : "", title: "Hide / show" }, swatch, `${name} ${s.points.at(-1)[1]}`);
      item.onclick = () => { s.off = !s.off; renderLegend(); draw(); };
      return item;
    }));
  }

  return {
    node,
    draw,
    clear() { series.clear(); tick = 0; legend.replaceChildren(); draw(); },
    feed(line) {
      const values = parseValues(line);
      if (!values.length) return;
      tick++;
      for (const [name, value] of values) {
        let s = series.get(name);
        if (!s) {
          if (series.size >= SERIES.length) continue;
          s = { colour: SERIES[series.size], points: [], off: false };
          series.set(name, s);
        }
        s.points.push([tick, value]);
        if (s.points.length > POINTS) s.points.shift();
      }
      if (!queued && !node.hidden) {
        queued = true;
        requestAnimationFrame(() => { renderLegend(); draw(); });
      }
    },
  };
}
