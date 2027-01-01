"use strict";
// Power view, data part: parse voltage/current and firmware events from log lines.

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
