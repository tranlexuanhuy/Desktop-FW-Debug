"use strict";
// In-page confirm and text prompts.

// In-page dialogs. Resolves to null when cancelled, else the typed text (or "").
function openAsk(message, { input = false, danger = false } = {}) {
  const box = $("#ask");
  const field = $("#ask-input");
  $("#ask-text").textContent = message;
  field.hidden = !input;
  field.value = "";
  $("#ask-ok").className = danger ? "danger solid" : "primary";
  box.returnValue = "";
  box.showModal();
  (input ? field : $("#ask-cancel")).focus();
  return new Promise((resolve) => {
    box.onclose = () => resolve(box.returnValue === "ok" ? field.value : null);
  });
}
const ask = async (message, options) => (await openAsk(message, options)) !== null;
const askText = async (message) => (await openAsk(message, { input: true }))?.trim() || null;
$("#ask-ok").onclick = () => $("#ask").close("ok");
$("#ask-cancel").onclick = () => $("#ask").close("");
$("#ask-input").onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); $("#ask").close("ok"); } };
