"use strict";
// Linux tab: wire up the controls.

function startLinux() {
  sshScreen = makeTerm(
    queued((data) => (sshOpen ? api("/api/pty/send", { data }) : Promise.resolve())),
    (cols, rows) => sshOpen && api("/api/pty/resize", { cols, rows }).catch(() => {}));
  $("#l-term").append(sshScreen.node);

  const saved = load("linux-form", {});
  for (const id of ["dir", "push-dest", ...LINUX_FIELDS]) {
    if (saved[id] !== undefined && $("#l-" + id)) $("#l-" + id).value = saved[id];
  }
  if (saved.build_on) setBuildOn(saved.build_on);
  if (saved.stop) lxStopCmd = saved.stop;
  lxLayout = load("linux-layout", "single");
  updateSourceUi($("#l-dir").value.trim(), null);
  applyLxLayout();

  // Source & Git clone
  $("#l-pick").onclick = () => attempt(api("/api/pick-folder", {}).then(({ dir }) => dir && loadLinuxProject(dir)));
  $("#lx-git-go").onclick = () => attempt(cloneLinuxRepo());
  $("#lx-git-url").onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); attempt(cloneLinuxRepo()); } };

  // Board probe & SSH key install
  $("#lx-retry").onclick = () => attempt(probeLinux(false));
  $("#lx-install-key").onclick = () => attempt(installSshKey());
  $("#l-connect").onclick = () => attempt(toggleSsh());

  // Missing-tool banner actions
  $("#lx-apt").onclick = () => {
    if (!lxMissing.length) return;
    clearStream("out");
    ensureOutVisible();
    setLxTab("out");
    attempt(linuxRun("install", { packages: lxMissing }));
  };
  $("#lx-err-detail").onclick = () => {
    setLxTab("out");
    ensureOutVisible();
    if (lxLastProbeMsg) notify(lxLastProbeMsg);
  };

  // "Commands" popover
  $("#lx-cmd-toggle").onclick = (e) => { e.stopPropagation(); toggleCmdPop(); };
  $("#lx-pop-close").onclick = () => toggleCmdPop(false);
  document.addEventListener("click", (e) => {
    const pop = $("#lx-pop");
    if (!pop.hidden && !pop.contains(e.target) && !e.target.closest("#lx-cmd-toggle")) toggleCmdPop(false);
  });
  $$("#lx-pop [data-build-on]").forEach((b) => (b.onclick = () => { setBuildOn(b.dataset.buildOn); rememberForm(); }));
  $$("#lx-pop input, #lx-pop textarea").forEach((inp) => inp.addEventListener("change", rememberForm));

  // Tabs, split layout & viewport toolbar
  $$("#linux .lx-tabbtn").forEach((b) => (b.onclick = () => setLxTab(b.dataset.rtab)));
  $$("#linux [data-layout]").forEach((b) => (b.onclick = () => {
    lxLayout = b.dataset.layout;
    store("linux-layout", lxLayout);
    applyLxLayout();
  }));

  $("#lx-q").addEventListener("input", (e) => { lxQuery = e.target.value; applyAllFilters(); });
  $("#lx-flt-err").onclick = function () {
    lxFilterErr = !lxFilterErr;
    this.classList.toggle("on", lxFilterErr);
    this.setAttribute("aria-pressed", String(lxFilterErr));
    applyAllFilters();
  };
  $("#lx-flt-warn").onclick = function () {
    lxFilterWarn = !lxFilterWarn;
    this.classList.toggle("on", lxFilterWarn);
    this.setAttribute("aria-pressed", String(lxFilterWarn));
    applyAllFilters();
  };

  $("#lx-btn-ts").onclick = function () {
    const hidden = $("#linux").classList.toggle("hide-ts");
    this.classList.toggle("on", !hidden);
    this.setAttribute("aria-pressed", String(!hidden));
  };
  $("#lx-btn-scroll").onclick = function () {
    lxAutoScroll = !lxAutoScroll;
    this.classList.toggle("on", lxAutoScroll);
    this.setAttribute("aria-pressed", String(lxAutoScroll));
    if (lxAutoScroll) {
      const s = activeStreamEl();
      s.scrollTop = s.scrollHeight;
    }
  };
  $("#lx-btn-copy").onclick = function () {
    const lines = [...activeStreamEl().children].filter((r) => !r.hidden).map((r) => r.dataset.plain).join("\n");
    if (!lines) return;
    navigator.clipboard?.writeText(lines).then(() => {
      notify("Copied");
      this.classList.add("on");
      setTimeout(() => this.classList.remove("on"), 600);
    }, () => notify("⚠ Could not copy"));
  };
  $("#lx-btn-clear").onclick = () => {
    if (lxTab === "ssh") sshScreen.clear();
    else {
      clearStream(lxTab === "log" ? "board" : "out");
      if (lxTab === "out") {
        $("#l-out").hidden = true;
        $("#lx-out-empty").hidden = false;
      }
    }
  };
  $("#lx-btn-max").onclick = function () {
    const on = $("#linux").classList.toggle("lx-max");
    this.classList.toggle("on", on);
    this.setAttribute("aria-pressed", String(on));
  };

  // Escape exits popover & maximize
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    toggleCmdPop(false);
    const lx = $("#linux");
    if (lx.classList.contains("lx-max")) {
      lx.classList.remove("lx-max");
      $("#lx-btn-max").classList.remove("on");
      $("#lx-btn-max").setAttribute("aria-pressed", "false");
    }
  });

  // Actions
  $$("#linux [data-linux]").forEach((button) => (button.onclick = () => {
    const action = button.dataset.linux;
    if (["log", "journal", "dmesg"].includes(action)) {
      clearStream("board");
      setLxTab("log");
    } else {
      clearStream("out");
      ensureOutVisible();
      setLxTab("out");
    }
    attempt(linuxRun(action));
  }));

  $("#l-save").onclick = () => attempt((async () => {
    await api("/api/linux/save", { dir: $("#l-dir").value.trim(), config: linuxConfig() });
    rememberForm();
    notify("Saved fwdeck.toml and fwdeck.local.toml.");
  })());

  $("#l-stop").onclick = () => {
    followAfterDeploy = false;
    $("#lx-log-dot").hidden = true;
    for (const channel of ["linux", "linux-log"]) attempt(api("/api/stop", { channel }));
    if ($("#l-host").value.trim()) {
      api("/api/linux/run", { action: "stop", dir: $("#l-dir").value.trim(), config: linuxConfig() }).catch(() => {});
    }
  };

  // File send & drag-drop
  const drop = $("#l-drop"), input = $("#l-file");
  $("#lx-send").onclick = () => input.click();
  input.onchange = () => { attempt(pushFiles([...input.files]).finally(() => (input.value = ""))); };
  drop.ondragover = (e) => { e.preventDefault(); drop.classList.add("over"); };
  drop.ondragleave = () => drop.classList.remove("over");
  drop.ondrop = (e) => { e.preventDefault(); drop.classList.remove("over"); attempt(pushFiles([...e.dataTransfer.files])); };

  for (const id of ["l-host", "l-user", "l-port", "l-key"]) {
    $("#" + id).addEventListener("input", () => {
      updateTargetLabels();
      scheduleProbe();
    });
  }
}
