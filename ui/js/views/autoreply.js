"use strict";
// Auto-reply rules dialog.

let rules = [];

function renderRules() {
  $("#r-rows").replaceChildren(...rules.map((rule) => {
    const enabled = el("input", { type: "checkbox", checked: rule.enabled, title: "On / off" });
    const pattern = el("input", { value: rule.pattern, placeholder: "when you see… (e.g. login:)" });
    const reply = el("input", { value: rule.reply, placeholder: "send… (e.g. admin)" });
    const regex = el("input", { type: "checkbox", checked: rule.regex });
    enabled.onchange = () => (rule.enabled = enabled.checked);
    pattern.oninput = () => (rule.pattern = pattern.value);
    reply.oninput = () => (rule.reply = reply.value);
    regex.onchange = () => (rule.regex = regex.checked);
    return el("div", { className: "rule" }, enabled, pattern, "→", reply,
      el("label", {}, regex, " regex"),
      el("button", { textContent: "✕", onclick: () => { rules = rules.filter((r) => r !== rule); renderRules(); } }));
  }));
  if (!rules.length) $("#r-rows").append(el("p", { className: "hint", textContent: "No rules yet." }));
}

const newRule = () => ({ pattern: "", reply: "", regex: false, enabled: true });
$("#open-rules").onclick = () => attempt(api("/api/autoreply").then((d) => {
  rules = d.rules.length ? d.rules : [newRule()];
  renderRules();
  $("#rules").showModal();
}));
$("#r-add").onclick = () => { rules.push(newRule()); renderRules(); };
$("#r-cancel").onclick = () => $("#rules").close();
$("#r-save").onclick = () => attempt(api("/api/autoreply", { rules: rules.filter((r) => r.pattern) }).then(() => {
  $("#rules").close();
  notify("Auto-reply rules saved");
}));
