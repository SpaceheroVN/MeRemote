/* MeRemote Dashboard - Local 2m / Remote 5m, 30s rotating 6-digit code, auto-clear QR */
(function () {
  const BASE_KEY = "mr_host";
  const HOST_CACHE_KEY = "mr_host_status";
  const DEFAULT_HOST = "http://127.0.0.1:8765";
  const NATIVE_HOST = "com.meremote.host";

  let pairMode = localStorage.getItem("mr_pair_mode") || "local";
  let activeSlug = null;
  let qrPollTimer = null;
  let pollTimer = null;
  let toastTimer = null;
  let hostOnline = false;
  let pollBusy = false;
  let lastPendingSig = "";
  let lastSessionsSig = "";
  let lastNotifId = null;
  let lastDriverReport = null;
  let lastNetStatus = null;
  let savedConfigSig = "";
  let cfgOfflineOnly = false;
  let offlineBackoffMs = 3000;
  let nextOfflineProbeAt = 0;
  let langPref = localStorage.getItem("mr_lang") || "auto";
  let themePref = localStorage.getItem("mr_theme") || "auto";
  let lang = "vi";
  let strings = {};
  const dropdownInstances = [];

  const $ = (id) => document.getElementById(id);

  function baseUrl() {
    return (localStorage.getItem(BASE_KEY) || DEFAULT_HOST).replace(/\/$/, "");
  }

  function resolveLang() {
    if (langPref === "auto") {
      lang = (navigator.language || "en").split("-")[0].toLowerCase() === "vi" ? "vi" : "en";
    } else {
      lang = langPref === "vi" ? "vi" : "en";
    }
    document.body.setAttribute("data-lang", lang);
    return lang;
  }

  function t(key, params) {
    let text = strings[key] || (MR_I18N && MR_I18N[lang] && MR_I18N[lang][key]) || (MR_I18N && MR_I18N.en && MR_I18N.en[key]) || key;
    if (params) {
      for (const k in params) text = text.replace("{" + k + "}", String(params[k]));
    }
    return text;
  }

  function showToast(message, kind = "") {
    const el = $("toast");
    el.textContent = message;
    el.className = "toast show" + (kind ? " " + kind : "");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { el.className = "toast"; }, 2600);
  }

  function cleanDirPath(raw) {
    return String(raw || "").replace(/["']/g, "").trim();
  }

  function askConfirm(title, message, okLabel, cancelLabel) {
    return new Promise((resolve) => {
      const modal = $("confirmModal");
      const okBtn = $("confirmOk");
      const cancelBtn = $("confirmCancel");
      $("confirmTitle").textContent = title;
      $("confirmMessage").textContent = message;
      okBtn.textContent = okLabel || t("btn.delete");
      cancelBtn.textContent = cancelLabel || t("btn.cancel");
      modal.classList.remove("hidden");

      const finish = (val) => {
        modal.classList.add("hidden");
        okBtn.removeEventListener("click", onOk);
        cancelBtn.removeEventListener("click", onCancel);
        modal.removeEventListener("click", onBg);
        document.removeEventListener("keydown", onKey);
        resolve(val);
      };
      const onOk = () => finish(true);
      const onCancel = () => finish(false);
      const onBg = (e) => { if (e.target === modal) finish(false); };
      const onKey = (e) => { if (e.key === "Escape") finish(false); };

      okBtn.addEventListener("click", onOk);
      cancelBtn.addEventListener("click", onCancel);
      modal.addEventListener("click", onBg);
      document.addEventListener("keydown", onKey);
      cancelBtn.focus();
    });
  }

  // ---------------- Custom Dropdowns ----------------
  function closeAllDropdowns() {
    for (const d of dropdownInstances) {
      d.menu.hidden = true;
      d.trigger.setAttribute("aria-expanded", "false");
    }
  }

  function enhanceSelect(selectEl) {
    const trigger = document.createElement("button");
    trigger.type = "button";
    trigger.className = "dn-dropdown-trigger";
    trigger.setAttribute("aria-haspopup", "listbox");
    trigger.setAttribute("aria-expanded", "false");

    const labelSpan = document.createElement("span");
    const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    chevron.setAttribute("viewBox", "0 0 24 24");
    chevron.setAttribute("fill", "none");
    chevron.setAttribute("stroke", "currentColor");
    chevron.setAttribute("stroke-width", "2.2");
    chevron.setAttribute("class", "dn-dropdown-chevron");
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", "M6 9l6 6 6-6");
    chevron.appendChild(path);
    trigger.append(labelSpan, chevron);

    const menu = document.createElement("div");
    menu.className = "dn-dropdown-menu";
    menu.setAttribute("role", "listbox");
    menu.hidden = true;

    selectEl.insertAdjacentElement("afterend", trigger);
    document.body.appendChild(menu);

    function sync() {
      const opts = [...selectEl.options];
      const current = opts.find((o) => o.value === selectEl.value) || opts[0];
      labelSpan.textContent = current ? current.textContent : "";
      menu.innerHTML = "";
      for (const opt of opts) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "dn-dropdown-option" + (opt.value === selectEl.value ? " is-selected" : "");
        b.textContent = opt.textContent;
        b.onclick = (e) => {
          e.stopPropagation();
          selectEl.value = opt.value;
          selectEl.dispatchEvent(new Event("change", { bubbles: true }));
          sync();
          closeAllDropdowns();
        };
        menu.appendChild(b);
      }
    }

    trigger.onclick = (e) => {
      e.stopPropagation();
      const willOpen = menu.hidden;
      closeAllDropdowns();
      if (!willOpen) return;
      sync();
      menu.hidden = false;
      const rect = trigger.getBoundingClientRect();
      const menuRect = menu.getBoundingClientRect();
      const spaceBelow = window.innerHeight - rect.bottom;
      const top = spaceBelow >= menuRect.height + 10 ? rect.bottom + 6 : Math.max(8, rect.top - menuRect.height - 6);
      const left = Math.min(rect.left, window.innerWidth - menuRect.width - 8);
      menu.style.top = `${top}px`;
      menu.style.left = `${Math.max(8, left)}px`;
      menu.style.minWidth = `${rect.width}px`;
      trigger.setAttribute("aria-expanded", "true");
    };

    const inst = { selectEl, trigger, menu, sync };
    dropdownInstances.push(inst);
    sync();
    return inst;
  }

  document.addEventListener("click", closeAllDropdowns);
  window.addEventListener("resize", closeAllDropdowns);
  window.addEventListener("scroll", closeAllDropdowns, true);

  function syncAllDropdowns() {
    for (const d of dropdownInstances) d.sync();
  }

  // ---------------- i18n & Theme ----------------
  function applyTheme() {
    document.body.setAttribute("data-theme", themePref);
  }
  function applyLang() {
    resolveLang();
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.getAttribute("data-i18n"));
    });
    document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
      el.setAttribute("placeholder", t(el.getAttribute("data-i18n-placeholder")));
    });
    $("selLang").value = langPref;
    $("selTheme").value = themePref;
    syncAllDropdowns();
    updateHostToggleBtn();
    setPairMode(pairMode);
    if (hostOnline) {
      if (lastDriverReport) renderDrivers(lastDriverReport);
      if (lastNetStatus) renderNetworkStatus(lastNetStatus);
    } else {
      renderHostOfflineState();
    }
    updateQrVlanNote();
    updateSettingsDirtyState();
  }
  async function loadI18n() {
    const l = resolveLang();
    strings = MR_I18N && MR_I18N[l] ? { ...MR_I18N[l] } : {};
    applyLang();
    if (!hostOnline) return;
    try {
      const r = await fetch(baseUrl() + "/api/i18n?lang=" + l, { signal: AbortSignal.timeout(2500) });
      if (r.ok) {
        const j = await r.json();
        if (j.strings) {
          strings = { ...strings, ...j.strings };
          applyLang();
        }
      }
    } catch {}
  }

  // ---------------- API helper ----------------
  async function api(path, opts = {}) {
    const r = await fetch(baseUrl() + path, {
      headers: { "Content-Type": "application/json" },
      signal: AbortSignal.timeout(6000),
      ...opts,
    });
    if (!r.ok) {
      let msg = String(r.status);
      try {
        const err = await r.json();
        msg = err.detail || msg;
      } catch {}
      throw new Error(msg);
    }
    return r.json();
  }

  // ---------------- Host Status & Native Messaging ----------------
  function updateHostToggleBtn() {
    const btn = $("btnToggleHost");
    if (hostOnline) {
      btn.textContent = t("btn.stop_host");
      btn.className = "btn danger btn-sm";
    } else {
      btn.textContent = t("btn.start_host");
      btn.className = "btn primary btn-sm";
    }
  }

  function renderHostOfflineState() {
    lastDriverReport = null;
    lastNetStatus = null;
    const drvBadge = $("driverReadyBadge");
    if (drvBadge) {
      drvBadge.className = "badge neutral";
      drvBadge.textContent = t("status.offline");
    }
    const drvList = $("driverList");
    if (drvList) {
      drvList.innerHTML = "";
      const empty = document.createElement("div");
      empty.className = "driver-empty";
      empty.textContent = t("driver.host_offline");
      drvList.appendChild(empty);
    }
    const netBox = $("netStatusBox");
    const netMeta = $("netMetaList");
    const netMsg = $("netStatusMsg");
    if (netBox && netMeta && netMsg) {
      netBox.className = "net-status-box";
      netMeta.textContent = "";
      netMsg.textContent = t("net.host_offline");
    }
  }

  function renderHostStatus(online, ip = "", port = "") {
    hostOnline = Boolean(online);
    if (hostOnline && ip && port) {
      offlineBackoffMs = 3000;
      nextOfflineProbeAt = 0;
      $("hostInfo").textContent = t("status.host_online", { ip, port });
      $("hostPill").className = "host-pill ok";
      $("hostDot").className = "dot online";
      $("hostDownloadLink").classList.add("hidden");
    } else {
      $("hostInfo").textContent = t("msg.host_not_found");
      $("hostPill").className = "host-pill err";
      $("hostDot").className = "dot";
      renderHostOfflineState();
    }
    updateHostToggleBtn();
    updateSettingsDirtyState(false);
  }

  function applyCachedHostStatus() {
    try {
      const c = JSON.parse(localStorage.getItem(HOST_CACHE_KEY) || "null");
      if (c && Date.now() - (c.ts || 0) < 15000 && c.online && c.ip && c.port) {
        renderHostStatus(true, c.ip, c.port);
      }
    } catch {}
  }

  // Dùng Native Messaging để dò trạng thái máy chủ khi đang tắt, tránh spam lỗi ERR_CONNECTION_REFUSED trên Console.
  async function checkHost(forceHttp = false) {
    if (!forceHttp && !hostOnline) {
      try {
        const resp = await sendNative("status");
        if (resp && resp.ok && !resp.running) {
          localStorage.setItem(HOST_CACHE_KEY, JSON.stringify({ online: false, ts: Date.now() }));
          renderHostStatus(false);
          return;
        }
      } catch {
        // Nếu chưa cài trình khởi động nhanh một chạm, giãn chu kỳ kiểm tra HTTP thay vì spam mỗi 3 giây.
        const now = Date.now();
        if (now < nextOfflineProbeAt) {
          renderHostStatus(false);
          return;
        }
        offlineBackoffMs = Math.min(60000, Math.round(offlineBackoffMs * 1.8));
        nextOfflineProbeAt = now + offlineBackoffMs;
      }
    }
    try {
      const j = await api("/api/ip");
      localStorage.setItem(HOST_CACHE_KEY, JSON.stringify({ online: true, ip: j.ip, port: j.port, ts: Date.now() }));
      renderHostStatus(true, j.ip, j.port);
    } catch {
      localStorage.setItem(HOST_CACHE_KEY, JSON.stringify({ online: false, ts: Date.now() }));
      renderHostStatus(false);
    }
  }

  function sendNative(action) {
    return new Promise((resolve, reject) => {
      if (!chrome || !chrome.runtime || !chrome.runtime.sendNativeMessage) {
        reject(new Error("native_missing"));
        return;
      }
      chrome.runtime.sendNativeMessage(NATIVE_HOST, { action }, (resp) => {
        if (chrome.runtime.lastError) {
          reject(new Error(chrome.runtime.lastError.message || "native_missing"));
        } else {
          resolve(resp || {});
        }
      });
    });
  }

  async function stopHostDirect() {
    try {
      const r = await fetch(baseUrl() + "/api/host/shutdown", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: "{}",
        signal: AbortSignal.timeout(2500),
      });
      return r.ok;
    } catch {
      return false;
    }
  }

  $("btnToggleHost").onclick = async () => {
    const btn = $("btnToggleHost");
    btn.setAttribute("data-loading", "true");
    const action = hostOnline ? "stop" : "start";
    showToast(action === "start" ? t("msg.host_starting") : t("msg.host_stopping"));
    try {
      if (action === "stop") {
        const stoppedDirect = await stopHostDirect();
        if (!stoppedDirect) await sendNative("stop");
      } else {
        await sendNative("start");
      }
      await new Promise((r) => setTimeout(r, action === "stop" ? 900 : 1200));
      offlineBackoffMs = 3000;
      nextOfflineProbeAt = 0;
      await checkHost(action === "start");
      if (hostOnline) {
        await loadI18n();
        await loadConfig();
        await Promise.all([loadDrivers(), loadNetworkStatus(), loadPending(), loadSessions()]);
      }
    } catch (err) {
      $("hostDownloadLink").classList.remove("hidden");
      const detail = err && err.message && err.message !== "native_missing" ? ` (${err.message})` : "";
      showToast(t("error.native_missing") + detail, "err");
    } finally {
      btn.removeAttribute("data-loading");
    }
  };

  // ---------------- Config ----------------
  function currentConfigSig() {
    return JSON.stringify({
      language: $("selLang").value,
      theme: $("selTheme").value,
      mode: $("selMode").value,
      permission: $("selPerm").value,
      fps: parseInt($("selFps").value, 10) || 60,
      jpeg_quality: parseInt($("selQuality").value, 10) || 90,
      stream_scale: parseInt($("selScale").value, 10) || 100,
      ip_public: $("cfgIpPublic").value.trim(),
      download_dir: cleanDirPath($("cfgDownloadDir").value),
      audio_enabled: $("chkAudioEnabled").checked,
    });
  }

  function updateSettingsDirtyState(justSaved = false) {
    const panel = $("panelSettings");
    const statusEl = $("cfgStatus");
    const saveBtn = $("btnSaveCfg");
    if (!panel || !statusEl || !saveBtn) return;

    const dirty = savedConfigSig !== "" && currentConfigSig() !== savedConfigSig;
    panel.classList.toggle("is-dirty", dirty);
    statusEl.classList.remove("hidden");

    if (!hostOnline && savedConfigSig === "") {
      statusEl.className = "badge neutral panel-head-status";
      statusEl.textContent = t("status.offline");
      saveBtn.className = "btn secondary full";
      saveBtn.disabled = false;
    } else if (dirty) {
      statusEl.className = "badge neutral panel-head-status";
      statusEl.textContent = t("setting.unsaved");
      saveBtn.className = "btn primary full";
      saveBtn.disabled = false;
    } else if (cfgOfflineOnly || !hostOnline) {
      statusEl.className = "badge neutral panel-head-status";
      statusEl.textContent = t("setting.offline_saved");
      saveBtn.className = "btn secondary full";
      saveBtn.disabled = false;
    } else {
      statusEl.className = "badge online panel-head-status";
      statusEl.textContent = justSaved ? t("setting.saved") : t("setting.saved_state");
      saveBtn.className = "btn secondary full";
      saveBtn.disabled = savedConfigSig !== "";
    }
  }

  function applyDownloadDirUI(j) {
    const cleaned = cleanDirPath(j.download_dir || "");
    $("cfgDownloadDir").value = cleaned;
    if (j.effective_download_dir) {
      $("cfgDownloadDir").setAttribute("placeholder", j.effective_download_dir);
    }
  }

  async function loadConfig() {
    try {
      const j = await api("/api/config");
      $("selMode").value = j.mode || "both";
      $("selPerm").value = j.permission || "view_only";
      $("selFps").value = String(j.fps || 60);
      $("selQuality").value = String(j.jpeg_quality || 90);
      $("selScale").value = String(j.stream_scale || 100);
      $("cfgIpPublic").value = j.ip_public || "";
      $("chkAudioEnabled").checked = j.audio_enabled !== false;
      applyDownloadDirUI(j);
      if (j.language && ["auto", "vi", "en"].includes(j.language)) {
        langPref = j.language;
        localStorage.setItem("mr_lang", langPref);
      }
      if (j.theme && ["auto", "dark", "light"].includes(j.theme)) {
        themePref = j.theme;
        localStorage.setItem("mr_theme", themePref);
      }
      cfgOfflineOnly = false;
      applyTheme();
      applyLang();
      savedConfigSig = currentConfigSig();
      updateSettingsDirtyState(false);
    } catch {
      cfgOfflineOnly = true;
      savedConfigSig = currentConfigSig();
      updateSettingsDirtyState(false);
    }
  }

  $("cfgDownloadDir").addEventListener("blur", () => {
    const cleaned = cleanDirPath($("cfgDownloadDir").value);
    if ($("cfgDownloadDir").value !== cleaned) {
      $("cfgDownloadDir").value = cleaned;
    }
    updateSettingsDirtyState(false);
  });
  $("cfgDownloadDir").addEventListener("paste", () => {
    setTimeout(() => {
      $("cfgDownloadDir").value = cleanDirPath($("cfgDownloadDir").value);
      updateSettingsDirtyState(false);
    }, 0);
  });

  [
    "selLang",
    "selTheme",
    "selMode",
    "selPerm",
    "selFps",
    "selQuality",
    "selScale",
    "cfgIpPublic",
    "cfgDownloadDir",
    "chkAudioEnabled",
  ].forEach((id) => {
    const el = $(id);
    if (!el) return;
    el.addEventListener("change", () => updateSettingsDirtyState(false));
    el.addEventListener("input", () => updateSettingsDirtyState(false));
  });

  $("btnBrowseDir").onclick = async () => {
    const btn = $("btnBrowseDir");
    btn.setAttribute("data-loading", "true");
    try {
      const r = await fetch(baseUrl() + "/api/files/browse", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        signal: AbortSignal.timeout(120000),
      });
      if (!r.ok) throw new Error(String(r.status));
      const j = await r.json();
      if (j.ok && j.path) {
        $("cfgDownloadDir").value = cleanDirPath(j.path);
        updateSettingsDirtyState(false);
      }
    } catch {
      showToast(t("error.folder_picker_failed"), "err");
    } finally {
      btn.removeAttribute("data-loading");
    }
  };

  $("btnSaveCfg").onclick = async () => {
    const btn = $("btnSaveCfg");
    btn.setAttribute("data-loading", "true");
    langPref = $("selLang").value;
    themePref = $("selTheme").value;
    localStorage.setItem("mr_lang", langPref);
    localStorage.setItem("mr_theme", themePref);
    const cleanDir = cleanDirPath($("cfgDownloadDir").value);
    $("cfgDownloadDir").value = cleanDir;
    const payload = {
      mode: $("selMode").value,
      permission: $("selPerm").value,
      fps: parseInt($("selFps").value, 10) || 60,
      jpeg_quality: parseInt($("selQuality").value, 10) || 90,
      stream_scale: parseInt($("selScale").value, 10) || 100,
      ip_public: $("cfgIpPublic").value.trim(),
      download_dir: cleanDir,
      audio_enabled: $("chkAudioEnabled").checked,
      language: langPref,
      theme: themePref,
    };
    applyTheme();
    await loadI18n();
    try {
      const saved = await api("/api/config", { method: "POST", body: JSON.stringify(payload) });
      applyDownloadDirUI(saved);
      updateQrVlanNote();
      cfgOfflineOnly = false;
      savedConfigSig = currentConfigSig();
      updateSettingsDirtyState(true);
      showToast(t("setting.saved"), "ok");
      loadNetworkStatus();
    } catch {
      cfgOfflineOnly = true;
      savedConfigSig = currentConfigSig();
      updateSettingsDirtyState(false);
    } finally {
      btn.removeAttribute("data-loading");
    }
  };

  // ---------------- Driver Diagnostics & Network / Virtual LAN ----------------
  function updateQrVlanNote() {
    const note = $("qrVlanNote");
    if (!note) return;
    const isGamepadOnly = $("selMode").value === "console_only";
    const show = isGamepadOnly && pairMode === "local";
    note.classList.toggle("hidden", !show);
  }

  function renderDrivers(report) {
    lastDriverReport = report;
    const ready = Boolean(report && report.gamepad_driver_ready);
    const badge = $("driverReadyBadge");
    if (ready) {
      badge.className = "badge online";
      badge.textContent = t("driver.ready");
    } else {
      badge.className = "badge neutral";
      badge.textContent = t("driver.not_ready");
    }

    const list = $("driverList");
    list.innerHTML = "";
    const items = (report && report.drivers) || [];
    for (const d of items) {
      const row = document.createElement("div");
      row.className = "driver-row";

      const name = document.createElement("span");
      name.className = "driver-name";
      name.textContent = d.name;

      const note = document.createElement("span");
      note.className = "driver-note";
      note.textContent = t(d.note_key || "");

      const st = document.createElement("span");
      st.className = "driver-status badge " + (d.status === "running" || d.status === "installed" ? "online" : "neutral");
      if (d.status === "running") {
        st.textContent = t("driver.running");
      } else if (d.status === "installed") {
        st.textContent = t("driver.installed");
      } else if (d.status === "planned") {
        st.textContent = t("driver.planned");
      } else {
        st.textContent = t("driver.missing");
      }

      const actions = document.createElement("div");
      actions.className = "driver-actions";
      if (d.url) {
        const link = document.createElement("a");
        link.className = "btn secondary btn-sm";
        link.href = d.url;
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        const useGuide = d.kind === "custom" || d.id === "winuhid";
        link.textContent = useGuide ? t("driver.guide") : t("driver.download");
        actions.appendChild(link);
      }

      row.append(name, note, st, actions);
      list.appendChild(row);
    }
  }

  function renderNetworkStatus(net) {
    lastNetStatus = net;
    const box = $("netStatusBox");
    const meta = $("netMetaList");
    const msg = $("netStatusMsg");
    if (!box || !meta || !msg || !net) return;

    const parts = [t("net.lan_ip", { ip: net.lan_ip || "-", port: net.port || 8765 })];
    const pubLabel = net.ip_public ? net.ip_public : t("net.not_configured");
    parts.push(t("net.public_ip", { ip: pubLabel }));
    meta.textContent = parts.join(" · ");

    const vlans = net.virtual_lans || [];
    const vlanText = vlans.length
      ? t("net.vlan_detected", { names: vlans.map((v) => `${v.kind} ${v.ip}`).join(", ") })
      : t("net.vlan_none");

    if (net.warning === "no_public_ip") {
      box.className = "net-status-box is-warn";
      msg.textContent = `${t("net.warn_no_public_ip")} ${vlanText}.`;
    } else if (net.warning === "port_closed") {
      box.className = "net-status-box is-warn";
      msg.textContent = `${t("net.warn_port_closed", { port: net.port, ip: net.ip_public })} ${vlanText}.`;
    } else if (net.port_reachable === true) {
      box.className = "net-status-box is-ok";
      msg.textContent = `${t("net.ok_external", { ip: net.ip_public, port: net.port })} · ${vlanText}.`;
    } else {
      box.className = "net-status-box";
      msg.textContent = vlanText;
    }
  }

  async function loadDrivers() {
    try {
      const report = await api("/api/drivers");
      renderDrivers(report);
    } catch {}
  }

  async function loadNetworkStatus() {
    try {
      const net = await api("/api/network/status");
      renderNetworkStatus(net);
    } catch {}
  }

  $("selMode").addEventListener("change", updateQrVlanNote);

  $("btnRefreshDrivers").onclick = async () => {
    const btn = $("btnRefreshDrivers");
    btn.setAttribute("data-loading", "true");
    try {
      if (!hostOnline) {
        offlineBackoffMs = 3000;
        nextOfflineProbeAt = 0;
        await checkHost(true);
      }
      if (hostOnline) {
        await Promise.all([loadDrivers(), loadNetworkStatus()]);
      }
    } finally {
      btn.removeAttribute("data-loading");
    }
  };

  // ---------------- Pair Mode & Auto-Clearing QR with 30s Rotating Code ----------------
  function setPairMode(m) {
    pairMode = m === "remote" ? "remote" : "local";
    localStorage.setItem("mr_pair_mode", pairMode);
    $("segPair").querySelectorAll(".dn-tab").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.value === pairMode);
    });
    if (!activeSlug) {
      $("pairInfo").textContent = pairMode === "local" ? t("pair.local_desc") : t("pair.remote_desc");
    }
    updateQrVlanNote();
    updateSettingsDirtyState();
  }
  $("segPair").addEventListener("click", (e) => {
    const tab = e.target.closest(".dn-tab");
    if (tab) {
      clearActiveQr();
      setPairMode(tab.dataset.value);
    }
  });

  function clearActiveQr(message = "", kind = "") {
    clearInterval(qrPollTimer);
    qrPollTimer = null;
    activeSlug = null;
    $("qrImg").removeAttribute("src");
    $("qrUrl").value = "";
    $("qrCode6").textContent = "------";
    $("qrArea").classList.add("hidden");
    if (message) {
      $("pairInfo").textContent = message;
      $("pairInfo").className = "msg" + (kind ? " " + kind : "");
    } else {
      $("pairInfo").textContent = "";
      $("pairInfo").className = "msg";
    }
  }

  function formatMMSS(sec) {
    const s = Math.max(0, sec);
    return String(Math.floor(s / 60)).padStart(2, "0") + ":" + String(s % 60).padStart(2, "0");
  }

  function updateTotpDisplay(code6, codeRemain, totalRemain, mode = pairMode) {
    const isRemote = mode === "remote";
    $("totpOnly").classList.toggle("hidden", !isRemote);
    $("qrCountdown").textContent = formatMMSS(totalRemain);
    if (isRemote) {
      $("qrCode6").textContent = code6 || "------";
      $("totpCountdown").textContent = t("pair.code_rotate", { seconds: codeRemain });
      const pct = Math.max(0, Math.min(100, (codeRemain / 30) * 100));
      $("totpFill").style.width = `${pct}%`;
      $("totpFill").classList.toggle("warn", codeRemain <= 7);
    } else {
      $("totpCountdown").textContent = t("pending.waiting");
    }
  }

  function startQrWatcher(slug) {
    clearInterval(qrPollTimer);
    qrPollTimer = setInterval(async () => {
      if (!activeSlug || activeSlug !== slug) return;
      try {
        const st = await api(`/api/pair/${encodeURIComponent(slug)}/status`);
        if (st.used) {
          clearActiveQr(t("pair.qr_used"), "ok");
          showToast(t("pair.qr_used"), "ok");
          await loadSessions();
          await loadPending();
          return;
        }
        if (!st.exists || st.expired || st.expires_in <= 0) {
          clearActiveQr(t("pair.qr_expired"), "err");
          return;
        }
        updateTotpDisplay(st.code_6, st.code_expires_in, st.expires_in, st.mode || pairMode);
      } catch {}
    }, 1000);
  }

  $("btnPair").onclick = async () => {
    const btn = $("btnPair");
    btn.setAttribute("data-loading", "true");
    try {
      const j = await api("/api/pair?mode=" + encodeURIComponent(pairMode), { method: "POST" });
      activeSlug = j.slug;
      $("qrImg").src = baseUrl() + "/api/qr/" + encodeURIComponent(j.slug) + "?t=" + Date.now();
      $("qrUrl").value = j.url;
      $("pairInfo").textContent = "";
      $("pairInfo").className = "msg hidden";
      updateTotpDisplay(j.code_6, j.code_expires_in, j.expires_in, j.mode || pairMode);
      updateQrVlanNote();
      $("qrArea").classList.remove("hidden");
      startQrWatcher(j.slug);
    } catch (err) {
      const msgKey = "error." + err.message;
      showToast(strings[msgKey] ? t(msgKey) : t("error.generic", { message: err.message }), "err");
    } finally {
      btn.removeAttribute("data-loading");
    }
  };

  $("btnCopyUrl").onclick = async () => {
    const url = $("qrUrl").value;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      showToast(t("pair.link_copied"), "ok");
    } catch {
      $("qrUrl").focus();
      $("qrUrl").select();
      showToast(t("error.generic", { message: "clipboard" }), "err");
    }
  };

  // ---------------- Pending Approvals ----------------
  function renderPending(list) {
    const box = $("pendingList");
    box.innerHTML = "";
    if (!list.length) {
      const empty = document.createElement("div");
      empty.className = "msg";
      empty.textContent = t("pending.none");
      box.appendChild(empty);
      return;
    }
    const now = Date.now() / 1000;
    for (const p of list) {
      const card = document.createElement("div");
      card.className = "pending-card";

      const top = document.createElement("div");
      top.className = "pending-top";
      const title = document.createElement("div");
      title.className = "pending-number";
      title.textContent = `${t("pending.device")} ${p.device_label || ""}`;
      const typeTag = document.createElement("span");
      typeTag.className = "badge mode";
      typeTag.textContent = p.mode === "remote" ? t("session.type.remote") : t("session.type.local");
      top.append(title, typeTag);

      const meta = document.createElement("div");
      meta.className = "msg";
      if (p.action === "approve") {
        meta.textContent = t("status.approved");
      } else if (p.action === "reject") {
        meta.textContent = t("status.rejected");
      } else if (p.action === "expired") {
        meta.textContent = t("status.expired");
      } else {
        const remain = p.expires_at ? Math.max(0, Math.ceil(p.expires_at - now)) : 0;
        meta.dataset.expiresAt = String(p.expires_at || 0);
        meta.textContent = t("pending.remain", { seconds: remain });
      }

      card.append(top, meta);
      if (p.action === null) {
        const actions = document.createElement("div");
        actions.className = "pending-actions";
        const okBtn = document.createElement("button");
        okBtn.className = "btn primary btn-sm";
        okBtn.textContent = t("btn.allow");
        okBtn.dataset.action = "approve";
        okBtn.dataset.sid = p.session_id;
        const noBtn = document.createElement("button");
        noBtn.className = "btn danger btn-sm";
        noBtn.textContent = t("btn.reject");
        noBtn.dataset.action = "reject";
        noBtn.dataset.sid = p.session_id;
        actions.append(okBtn, noBtn);
        card.appendChild(actions);
      }
      box.appendChild(card);
    }
  }

  $("pendingList").addEventListener("click", async (e) => {
    const btn = e.target.closest("button[data-action]");
    if (!btn) return;
    const { action, sid } = btn.dataset;
    btn.setAttribute("data-loading", "true");
    try {
      await api(`/api/pending/${encodeURIComponent(sid)}/${action}`, { method: "POST" });
      await loadPending();
    } catch (err) {
      showToast(t("error.generic", { message: err.message }), "err");
    }
  });

  function tickPendingCountdowns() {
    const now = Date.now() / 1000;
    document.querySelectorAll("#pendingList [data-expires-at]").forEach((el) => {
      const exp = parseFloat(el.dataset.expiresAt || "0");
      if (!exp) return;
      const remain = Math.max(0, Math.ceil(exp - now));
      el.textContent = remain > 0 ? t("pending.remain", { seconds: remain }) : t("status.expired");
    });
  }

  async function loadPending(force = false) {
    try {
      const j = await api("/api/pending");
      const list = j.pending || [];
      const sig = JSON.stringify(list.map((p) => [p.session_id, p.action, p.mode, p.device_label]));
      if (!force && sig === lastPendingSig) {
        tickPendingCountdowns();
        return;
      }
      lastPendingSig = sig;
      renderPending(list);
    } catch {}
  }

  // ---------------- Sessions Table ----------------
  function ctrlModeLabel(cm) {
    return cm === "gamepad" ? t("mode.gamepad") : t("mode.remote_pc");
  }

  async function loadSessions(force = false) {
    try {
      const j = await api("/api/sessions");
      const online = new Set(j.online || []);
      const list = (j.sessions || []).sort((a, b) => a.number - b.number);
      const sig = JSON.stringify({
        l: list.map((s) => [s.id, s.number, s.player, s.controller_mode, s.permission, Boolean(s.direct_connect), s.status, s.last_action_at, online.has(s.id)]),
      });
      if (!force && sig === lastSessionsSig) return;
      lastSessionsSig = sig;
      const body = $("sessBody");
      body.innerHTML = "";
      if (!list.length) {
        const empty = document.createElement("div");
        empty.className = "sess-empty";
        empty.textContent = t("session.empty");
        body.appendChild(empty);
        return;
      }
      for (const s of list) {
        const isOnline = online.has(s.id);
        const row = document.createElement("div");
        row.className = "sess-row";

        const cNum = document.createElement("div");
        cNum.textContent = `#${s.number}`;

        const cPlayer = document.createElement("div");
        const playerBadge = document.createElement("span");
        playerBadge.className = "badge mode";
        playerBadge.textContent = s.player || `P${s.number}`;
        cPlayer.appendChild(playerBadge);

        const cCode = document.createElement("div");
        const codeBtn = document.createElement("button");
        codeBtn.type = "button";
        codeBtn.className = "dev-code-btn";
        codeBtn.textContent = s.device_code || s.id.slice(0, 6).toUpperCase();
        codeBtn.dataset.action = "copy_link";
        codeBtn.dataset.slug = s.device_slug || "";
        cCode.appendChild(codeBtn);

        const cMode = document.createElement("div");
        const cm = s.controller_mode === "gamepad" ? "gamepad" : "remote";
        const modeBtn = document.createElement("button");
        modeBtn.type = "button";
        modeBtn.className = "btn ghost btn-sm";
        modeBtn.textContent = ctrlModeLabel(cm);
        modeBtn.dataset.action = "ctrl_mode";
        modeBtn.dataset.sid = s.id;
        modeBtn.dataset.mode = cm === "gamepad" ? "remote" : "gamepad";
        cMode.appendChild(modeBtn);

        const cStatus = document.createElement("div");
        const stBadge = document.createElement("span");
        stBadge.className = "badge " + (isOnline ? "online" : "offline");
        stBadge.textContent = isOnline ? t("status.online") : t("status.offline");
        cStatus.appendChild(stBadge);

        const cLast = document.createElement("div");
        const ts = s.last_action_at || s.last_seen;
        cLast.textContent = ts ? new Date(ts * 1000).toLocaleTimeString() : "-";

        const cPerm = document.createElement("div");
        const permBtn = document.createElement("button");
        permBtn.type = "button";
        permBtn.className = "btn ghost btn-sm";
        permBtn.textContent = s.permission === "view_only" ? t("setting.permission.view_only") : t("setting.permission.full_control");
        permBtn.dataset.action = "perm";
        permBtn.dataset.sid = s.id;
        permBtn.dataset.perm = s.permission === "view_only" ? "full_control" : "view_only";
        cPerm.appendChild(permBtn);

        const cDirect = document.createElement("div");
        const directLabel = document.createElement("label");
        directLabel.className = "toggle";
        directLabel.title = t("setting.direct_connect.desc");
        const directChk = document.createElement("input");
        directChk.type = "checkbox";
        directChk.checked = Boolean(s.direct_connect);
        directChk.dataset.action = "direct_connect";
        directChk.dataset.sid = s.id;
        const directSlider = document.createElement("span");
        directSlider.className = "toggle-slider";
        directLabel.append(directChk, directSlider);
        cDirect.appendChild(directLabel);

        // 2 cột hành động ẩn tiêu đề: Ngắt kết nối & Xóa
        const cDisc = document.createElement("div");
        const btnDisc = document.createElement("button");
        btnDisc.type = "button";
        btnDisc.className = "btn secondary btn-sm";
        btnDisc.textContent = t("btn.disconnect");
        btnDisc.disabled = !isOnline;
        btnDisc.dataset.action = "disconnect";
        btnDisc.dataset.sid = s.id;
        cDisc.appendChild(btnDisc);

        const cDel = document.createElement("div");
        const btnDel = document.createElement("button");
        btnDel.type = "button";
        btnDel.className = "btn danger btn-sm";
        btnDel.textContent = t("btn.delete");
        btnDel.dataset.action = "delete";
        btnDel.dataset.sid = s.id;
        cDel.appendChild(btnDel);

        row.append(cNum, cPlayer, cCode, cMode, cStatus, cLast, cPerm, cDirect, cDisc, cDel);
        body.appendChild(row);
      }
    } catch {}
  }

  $("sessBody").addEventListener("change", async (e) => {
    const chk = e.target.closest("input[data-action='direct_connect']");
    if (!chk) return;
    const sid = chk.dataset.sid;
    const enabled = chk.checked;
    chk.disabled = true;
    try {
      await api(`/api/sessions/${encodeURIComponent(sid)}/direct_connect?enabled=${enabled}`, { method: "POST" });
      showToast(t("msg.direct_connect_updated"), "ok");
      await loadSessions(true);
    } catch (err) {
      chk.checked = !enabled;
      showToast(t("error.generic", { message: err.message }), "err");
    } finally {
      chk.disabled = false;
    }
  });

  $("sessBody").addEventListener("click", async (e) => {
    const btn = e.target.closest("button[data-action]");
    if (!btn) return;
    const { action, sid, perm, slug, mode } = btn.dataset;
    if (action === "copy_link") {
      if (!slug) return;
      const link = `${baseUrl()}/d/${slug}`;
      try { await navigator.clipboard.writeText(link); } catch {}
      showToast(t("pair.reusable_copied"), "ok");
      return;
    }
    if (action === "delete") {
      const ok = await askConfirm(t("session.delete_title"), t("session.confirm_delete"), t("btn.delete"), t("btn.cancel"));
      if (!ok) return;
    }
    btn.setAttribute("data-loading", "true");
    try {
      if (action === "perm") {
        await api(`/api/sessions/${encodeURIComponent(sid)}/permission?permission=${encodeURIComponent(perm)}`, { method: "POST" });
        showToast(t("msg.perm_changed"), "ok");
      } else if (action === "ctrl_mode") {
        await api(`/api/sessions/${encodeURIComponent(sid)}/controller_mode?mode=${encodeURIComponent(mode)}`, { method: "POST" });
        showToast(t("msg.mode_changed"), "ok");
      } else if (action === "delete") {
        await api(`/api/sessions/${encodeURIComponent(sid)}`, { method: "DELETE" });
        showToast(t("session.deleted"), "ok");
      } else if (action === "disconnect") {
        await api(`/api/sessions/${encodeURIComponent(sid)}/disconnect`, { method: "POST" });
      }
      await loadSessions();
    } catch (err) {
      showToast(t("error.generic", { message: err.message }), "err");
    }
  });

  $("btnRefreshPending").onclick = loadPending;
  $("btnRefreshSessions").onclick = loadSessions;

  function showExtensionNotification(title, message) {
    try {
      if (chrome && chrome.runtime && chrome.runtime.sendMessage) {
        chrome.runtime.sendMessage({ type: "notify", title, message });
      }
    } catch {}
  }

  async function pollNotifications() {
    try {
      const after = lastNotifId === null ? 0 : lastNotifId;
      const j = await api(`/api/notifications?after=${after}`);
      const latest = typeof j.latest_id === "number" ? j.latest_id : after;
      // Lần đầu mở bảng điều khiển chỉ đồng bộ mốc ID, không bắn lại thông báo cũ.
      if (lastNotifId === null) {
        lastNotifId = latest;
        return;
      }
      const items = j.notifications || [];
      for (const n of items) {
        if (n.id > lastNotifId) lastNotifId = n.id;
        if (n.kind === "direct_login") {
          const modeLabel = n.conn_type === "remote" ? t("session.type.remote") : t("session.type.local");
          const title = t("notify.direct_login_title", { number: n.number });
          const msg = t("notify.direct_login", {
            code: n.device_code || "",
            mode: modeLabel,
          });
          showExtensionNotification(title, msg);
        }
      }
      if (latest > lastNotifId) lastNotifId = latest;
    } catch {}
  }

  async function pollTick() {
    if (document.hidden || pollBusy) return;
    pollBusy = true;
    try {
      const wasOnline = hostOnline;
      await checkHost();
      if (hostOnline) {
        if (!wasOnline) {
          await loadI18n();
          await loadConfig();
          await Promise.all([loadDrivers(), loadNetworkStatus(), loadPending(true), loadSessions(true), pollNotifications()]);
        } else {
          await Promise.all([loadPending(), loadSessions(), pollNotifications(), loadDrivers()]);
        }
      }
    } finally {
      pollBusy = false;
    }
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) pollTick();
  });

  // ---------------- Init ----------------
  document.querySelectorAll("select.dn-native-select").forEach(enhanceSelect);
  applyTheme();
  applyCachedHostStatus();
  loadI18n();
  checkHost().then(() => {
    if (hostOnline) {
      loadI18n();
      loadConfig();
      loadDrivers();
      loadNetworkStatus();
      loadPending(true);
      loadSessions(true);
      pollNotifications();
    }
  });
  clearInterval(pollTimer);
  pollTimer = setInterval(pollTick, 3000);
  setInterval(tickPendingCountdowns, 1000);
})();
