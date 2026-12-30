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

  // ---------------- Hover Tooltips ----------------
  const tipEl = $("floatingTip");
  let activeTipTarget = null;
  function showTooltipFor(target) {
    const key = target.getAttribute("data-i18n-tip");
    if (!key) return;
    const text = t(key);
    if (!text) return;
    tipEl.textContent = text;
    tipEl.classList.add("visible");
    const rect = target.getBoundingClientRect();
    const tipRect = tipEl.getBoundingClientRect();
    let top = rect.top - tipRect.height - 8;
    if (top < 8) top = rect.bottom + 8;
    let left = rect.left + (rect.width - tipRect.width) / 2;
    left = Math.max(10, Math.min(window.innerWidth - tipRect.width - 10, left));
    tipEl.style.top = `${top}px`;
    tipEl.style.left = `${left}px`;
  }
  document.querySelectorAll(".has-tip").forEach((el) => {
    el.addEventListener("mouseenter", () => { activeTipTarget = el; showTooltipFor(el); });
    el.addEventListener("mouseleave", () => { if (activeTipTarget === el) { activeTipTarget = null; tipEl.classList.remove("visible"); } });
  });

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
  }
  async function loadI18n() {
    const l = resolveLang();
    strings = MR_I18N && MR_I18N[l] ? { ...MR_I18N[l] } : {};
    applyLang();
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

  function renderHostStatus(online, ip = "", port = "") {
    hostOnline = Boolean(online);
    if (hostOnline && ip && port) {
      $("hostInfo").textContent = t("status.host_online", { ip, port });
      $("hostPill").className = "host-pill ok";
      $("hostDot").className = "dot online";
      $("hostDownloadLink").classList.add("hidden");
    } else {
      $("hostInfo").textContent = t("msg.host_not_found");
      $("hostPill").className = "host-pill err";
      $("hostDot").className = "dot";
    }
    updateHostToggleBtn();
  }

  function applyCachedHostStatus() {
    try {
      const c = JSON.parse(localStorage.getItem(HOST_CACHE_KEY) || "null");
      if (c && Date.now() - (c.ts || 0) < 15000 && c.online && c.ip && c.port) {
        renderHostStatus(true, c.ip, c.port);
      }
    } catch {}
  }

  async function checkHost() {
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

  $("btnToggleHost").onclick = async () => {
    const btn = $("btnToggleHost");
    btn.setAttribute("data-loading", "true");
    const action = hostOnline ? "stop" : "start";
    showToast(action === "start" ? t("msg.host_starting") : t("msg.host_stopping"));
    try {
      await sendNative(action);
      await new Promise((r) => setTimeout(r, 1500));
      await checkHost();
      if (hostOnline) {
        await loadI18n();
        await loadConfig();
        await loadPending();
        await loadSessions();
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
      applyDownloadDirUI(j);
      if (j.language && ["auto", "vi", "en"].includes(j.language)) {
        langPref = j.language;
        localStorage.setItem("mr_lang", langPref);
      }
      if (j.theme && ["auto", "dark", "light"].includes(j.theme)) {
        themePref = j.theme;
        localStorage.setItem("mr_theme", themePref);
      }
      $("cfgStatus").textContent = "";
      applyTheme();
      applyLang();
    } catch {
      $("cfgStatus").textContent = t("setting.offline_saved");
      $("cfgStatus").className = "msg";
    }
  }

  $("cfgDownloadDir").addEventListener("blur", () => {
    const cleaned = cleanDirPath($("cfgDownloadDir").value);
    if ($("cfgDownloadDir").value !== cleaned) {
      $("cfgDownloadDir").value = cleaned;
    }
  });
  $("cfgDownloadDir").addEventListener("paste", () => {
    setTimeout(() => {
      $("cfgDownloadDir").value = cleanDirPath($("cfgDownloadDir").value);
    }, 0);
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
      language: langPref,
      theme: themePref,
    };
    applyTheme();
    await loadI18n();
    try {
      const saved = await api("/api/config", { method: "POST", body: JSON.stringify(payload) });
      applyDownloadDirUI(saved);
      $("cfgStatus").textContent = t("setting.saved");
      $("cfgStatus").className = "msg ok";
      showToast(t("setting.saved"), "ok");
    } catch {
      $("cfgStatus").textContent = t("setting.offline_saved");
      $("cfgStatus").className = "msg";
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

  function updateTotpDisplay(code6, codeRemain, totalRemain) {
    $("qrCode6").textContent = code6 || "------";
    $("qrCountdown").textContent = formatMMSS(totalRemain);
    $("totpCountdown").textContent = t("pair.code_rotate", { seconds: codeRemain });
    const pct = Math.max(0, Math.min(100, (codeRemain / 30) * 100));
    $("totpFill").style.width = `${pct}%`;
    $("totpFill").classList.toggle("warn", codeRemain <= 7);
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
        updateTotpDisplay(st.code_6, st.code_expires_in, st.expires_in);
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
      updateTotpDisplay(j.code_6, j.code_expires_in, j.expires_in);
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
    try { await navigator.clipboard.writeText(url); }
    catch { $("qrUrl").select(); document.execCommand("copy"); }
    showToast(t("pair.link_copied"), "ok");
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
      const remain = p.expires_at ? Math.max(0, Math.ceil(p.expires_at - now)) : 0;
      const stText = p.action === "approve"
        ? t("status.approved")
        : p.action === "reject"
          ? t("status.rejected")
          : p.action === "expired"
            ? t("status.expired")
            : t("pending.remain", { seconds: remain });
      meta.textContent = stText;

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

  async function loadPending(force = false) {
    try {
      const j = await api("/api/pending");
      const list = j.pending || [];
      const sig = JSON.stringify(list.map((p) => [p.session_id, p.action, p.expires_at ? Math.ceil(p.expires_at - Date.now() / 1000) : 0]));
      if (!force && sig === lastPendingSig) return;
      lastPendingSig = sig;
      renderPending(list);
    } catch {}
  }

  // ---------------- Sessions Table ----------------
  function modeLabel(mode) {
    if (mode === "console_only") return t("setting.mode.console_only");
    if (mode === "remote_only") return t("setting.mode.remote_only");
    return t("setting.mode.both");
  }

  async function loadSessions(force = false) {
    try {
      const j = await api("/api/sessions");
      const online = new Set(j.online || []);
      const list = (j.sessions || []).sort((a, b) => a.number - b.number);
      const sig = JSON.stringify({
        l: list.map((s) => [s.id, s.number, s.mode, s.permission, Boolean(s.direct_connect), s.status, s.last_action_at, online.has(s.id)]),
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

        const cCode = document.createElement("div");
        const codeBtn = document.createElement("button");
        codeBtn.type = "button";
        codeBtn.className = "dev-code-btn";
        codeBtn.textContent = s.device_code || s.id.slice(0, 6).toUpperCase();
        codeBtn.dataset.action = "copy_link";
        codeBtn.dataset.slug = s.device_slug || "";
        cCode.appendChild(codeBtn);

        const cMode = document.createElement("div");
        const modeBadge = document.createElement("span");
        modeBadge.className = "badge mode";
        modeBadge.textContent = modeLabel(s.mode);
        cMode.appendChild(modeBadge);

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

        row.append(cNum, cCode, cMode, cStatus, cLast, cPerm, cDirect, cDisc, cDel);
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
    const { action, sid, perm, slug } = btn.dataset;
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

  async function pollTick() {
    if (document.hidden || pollBusy) return;
    pollBusy = true;
    try {
      await checkHost();
      if (hostOnline) {
        await Promise.all([loadPending(), loadSessions()]);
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
      loadConfig();
      loadPending(true);
      loadSessions(true);
    }
  });
  clearInterval(pollTimer);
  pollTimer = setInterval(pollTick, 3000);
})();
