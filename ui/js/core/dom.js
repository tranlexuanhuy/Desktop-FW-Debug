"use strict";
// DOM helpers, stored settings and notifications.

const TOKEN = document.querySelector('meta[name="token"]').content;
const BAUDS = [9600, 19200, 38400, 57600, 74880, 115200, 230400, 460800, 921600, 1000000, 1500000, 2000000, 3000000];
const MAX_LINES = 3000;
const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function load(key, fallback) {
  try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch { return fallback; }
}
const store = (key, value) => localStorage.setItem(key, JSON.stringify(value));

function notify(message) {
  const box = $("#toasts");
  if ([...box.children].some((t) => t.textContent === message)) return;
  const toast = el("div", { className: "toast" + (message.startsWith("⚠") ? " bad" : ""), textContent: message });
  box.append(toast);
  setTimeout(() => toast.remove(), 5000);
}

function option(value, label) { return el("option", { value, textContent: label }); }
