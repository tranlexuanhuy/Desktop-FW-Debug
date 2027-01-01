"use strict";
// Calls to the local FW Deck server.

async function api(path, body) {
  const options = { headers: { "X-Token": TOKEN } };
  if (body !== undefined) Object.assign(options, { method: "POST", body: JSON.stringify(body) });
  const response = await fetch(path, options);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error || response.statusText);
  return data;
}
const attempt = (promise) => promise.catch((error) => notify("⚠ " + error.message));

async function upload(file) {
  const response = await fetch("/api/upload?name=" + encodeURIComponent(file.name), {
    method: "POST", headers: { "X-Token": TOKEN }, body: file,
  });
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

function download(name, text) {
  attempt(api("/api/save", { name, text }).then((d) => notify("Saved to " + d.path)));
}
