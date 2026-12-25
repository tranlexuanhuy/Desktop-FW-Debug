"use strict";

// Embedded Linux boards over SSH: terminal, Deploy & Run, logs and file copy.

let sshScreen;
let sshOpen = false;
let followAfterDeploy = false;

const LINUX_FIELDS = ["host", "user", "port", "key", "build", "files", "dest", "restart", "log-cmd"];

function linuxConfig() {
  const value = (id) => $("#l-" + id).value.trim();
  const port = Number(value("port") || 0);
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error("Cổng SSH không hợp lệ");
  return {
    target: { host: value("host"), user: value("user"), port, key: value("key") },
    deploy: {
      build: value("build"), files: value("files").split("\n").map((f) => f.trim()).filter(Boolean),
      dest: value("dest"), restart: value("restart"), log: value("log-cmd"),
    },
  };
}

const rememberForm = () => store("linux-form", Object.fromEntries(
  ["dir", "push-dest", "pull-path", ...LINUX_FIELDS].map((id) => [id, $("#l-" + id).value])));

function fillLinux({ target, deploy }) {
  const values = {
    host: target.host, user: target.user, port: target.port || "", key: target.key, build: deploy.build,
    files: deploy.files.join("\n"), dest: deploy.dest, restart: deploy.restart, "log-cmd": deploy.log,
  };
  for (const [id, value] of Object.entries(values)) $("#l-" + id).value = value;
  rememberForm();
}

async function loadLinuxProject(dir) {
  const data = await api("/api/linux/load", { dir });
  // A project without saved settings keeps the board already typed in.
  const current = linuxConfig();
  if (!data.saved && !data.config.target.host) data.config.target = current.target;
  $("#l-dir").value = dir;
  fillLinux(data.config);
  $("#l-note").textContent = data.saved ? "Đã đọc fwdeck.toml của dự án."
    : "Dự án chưa có fwdeck.toml. Ô nào đoán được đã điền sẵn, bổ sung rồi bấm “Lưu vào dự án”.";
  const recent = [dir, ...load("linux-recent", []).filter((d) => d !== dir)].slice(0, 6);
  store("linux-recent", recent);
  fillRecent();
}

const fillRecent = () =>
  $("#l-recent").replaceChildren(...load("linux-recent", []).map((d) => el("option", { value: d })));

// Build and remote commands often come from a file in the project, so each new
// set is shown once before it runs.
async function trusted(body) {
  const { commands } = await api("/api/linux/plan", body);
  const key = JSON.stringify([body.dir, commands]);
  const known = load("linux-trusted", []);
  if (known.includes(key)) return true;
  if (!(await ask(`Lần đầu chạy các lệnh này. Kiểm tra trước khi đồng ý:\n\n${commands.join("\n\n")}`))) return false;
  store("linux-trusted", [...known, key].slice(-30));
  return true;
}

async function linuxRun(action, extra = {}) {
  const body = { action, dir: $("#l-dir").value.trim(), config: linuxConfig(), ...extra };
  rememberForm();
  if (["deploy", "restart", "log"].includes(action) && !(await trusted(body))) return;
  // Set only once the run really starts, so a cancelled deploy leaves nothing armed.
  if (!["log", "journal", "dmesg", "restart"].includes(action)) followAfterDeploy = action === "deploy";
  await api("/api/linux/run", body);
}

function linuxEvent(event) {
  if (event.channel === "ssh") {
    if (event.kind === "raw") return sshScreen.write(fromBase64(event.text));
    if (event.kind === "closed") {
      setSsh(false);
      sshScreen.write(new TextEncoder().encode("\r\n[Phiên SSH đã đóng]\r\n"));
    }
    return;
  }
  const log = event.channel === "linux" ? $("#l-out") : $("#l-board");
  if (event.kind === "done") {
    if (event.channel === "linux" && followAfterDeploy) {
      followAfterDeploy = false;
      if (event.text === "ok" && $("#l-log-cmd").value.trim()) attempt(linuxRun("log"));
    }
    return;
  }
  append(log, logLine(event));
  if (/Host key verification failed|REMOTE HOST IDENTIFICATION/.test(event.text))
    notify("⚠ Khoá của board chưa được tin cậy. Mở Terminal SSH một lần để xác nhận.");
  else if (/Permission denied \(publickey/.test(event.text))
    notify("⚠ Board chưa nhận khoá SSH. Chạy ssh-copy-id user@ip một lần.");
}

function setSsh(open) {
  sshOpen = open;
  const button = $("#l-connect");
  button.textContent = open ? "● Đang kết nối · Ngắt" : "Kết nối";
  button.classList.toggle("on", open);
}

async function toggleSsh() {
  if (sshOpen) return api("/api/pty/close", {});
  const config = linuxConfig();
  rememberForm();
  sshScreen.clear();
  sshScreen.focus();
  setSsh(true);
  try {
    await api("/api/pty/open", { config, ...sshScreen.size() });
  } catch (error) {
    setSsh(false);
    throw error;
  }
}

async function pushFiles(list) {
  for (const file of list) {
    const response = await fetch("/api/upload?name=" + encodeURIComponent(file.name),
      { method: "POST", headers: { "X-Token": TOKEN }, body: file });
    const data = await response.json();
    if (!response.ok) throw new Error(data.error);
    await linuxRun("push", { file: data.id, dest: $("#l-push-dest").value.trim() });
    // One copy at a time on this channel: wait for it before the next file.
    if (list.length > 1) await new Promise((resolve) => setTimeout(resolve, 1500));
  }
}

function startLinux() {
  sshScreen = makeTerm(
    queued((data) => (sshOpen ? api("/api/pty/send", { data }) : Promise.resolve())),
    (cols, rows) => sshOpen && api("/api/pty/resize", { cols, rows }).catch(() => {}));
  $("#l-term").append(sshScreen.node);

  const saved = load("linux-form", {});
  for (const [id, value] of Object.entries(saved)) $("#l-" + id).value = value;
  fillRecent();

  $("#l-pick").onclick = () => attempt(api("/api/pick-folder", {}).then(({ dir }) => dir && loadLinuxProject(dir)));
  $("#l-dir").onkeydown = (e) => { if (e.key === "Enter") attempt(loadLinuxProject($("#l-dir").value.trim())); };
  $("#l-connect").onclick = () => attempt(toggleSsh());
  $$("[data-linux]").forEach((button) => (button.onclick = () => {
    const action = button.dataset.linux;
    if (action === "deploy") $("#l-out").replaceChildren();
    else if (action !== "restart") $("#l-board").replaceChildren();
    attempt(linuxRun(action));
  }));
  $("#l-save").onclick = () => attempt((async () => {
    await api("/api/linux/save", { dir: $("#l-dir").value.trim(), config: linuxConfig() });
    rememberForm();
    notify("Đã lưu fwdeck.toml và fwdeck.local.toml (IP, không nên commit)");
  })());
  $("#l-stop").onclick = () => {
    followAfterDeploy = false;
    for (const channel of ["linux", "linux-log"]) attempt(api("/api/stop", { channel }));
  };

  const drop = $("#l-drop"), input = $("#l-file");
  drop.onclick = () => input.click();
  input.onchange = () => { attempt(pushFiles([...input.files]).finally(() => (input.value = ""))); };
  drop.ondragover = (e) => { e.preventDefault(); drop.classList.add("over"); };
  drop.ondragleave = () => drop.classList.remove("over");
  drop.ondrop = (e) => { e.preventDefault(); drop.classList.remove("over"); attempt(pushFiles([...e.dataTransfer.files])); };
  $("#l-pull").onclick = () => attempt(linuxRun("pull", { path: $("#l-pull-path").value }));
}
