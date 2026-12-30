/* MeRemote Controller - Stream background, Gestures, Gamepad, Dual Keyboard, Drawer */
(function () {
  const qs = new URLSearchParams(location.search);
  const remoteModeParam = qs.get("remote") === "1";
  const urlSlot = qs.get("slot") || "p1";
  const devId = qs.get("device_id") || "";
  const devSecret = qs.get("device_secret") || "";
  let joinGrant = qs.get("grant") || "";

  const WS_PROTO = location.protocol === "https:" ? "wss:" : "ws:";
  const BASE = location.origin;
  const $ = (id) => document.getElementById(id);

  let langPref = localStorage.getItem("mr_lang") || "auto";
  let themePref = localStorage.getItem("mr_theme") || "auto";
  let lang = "vi";
  let strings = {};
  let hostConfig = { allows_gamepad: true, allows_remote_input: true, fps: 60, jpeg_quality: 90, stream_scale: 100 };

  let slot = ["p1", "p2", "p3", "p4"].includes(urlSlot) ? urlSlot : "p1";
  let playerLabel = slot.toUpperCase();
  let controlWs = null;
  let screenWs = null;
  let audioWs = null;
  let audioCtx = null;
  let audioGain = null;
  let nextAudioTime = 0;
  let audioEnabled = false;
  let audioQuality = localStorage.getItem("mr_audio_quality") || "32000:2";
  let audioVol = parseInt(localStorage.getItem("mr_audio_vol") || "100", 10);
  if (Number.isNaN(audioVol)) audioVol = 100;
  let lastFrameUrl = null;
  let deviceId = devId || null;
  let deviceSecret = devSecret || null;
  let deviceCode = "";
  let sessionId = null;
  let sessionNumber = null;
  let connType = remoteModeParam ? "remote" : "local";
  let permission = "full_control";
  let activeMode = remoteModeParam ? "remote" : "gamepad";
  let kbMode = "type";
  let editingLayout = false;
  let vibEnabled = localStorage.getItem("mr_vib") !== "0";
  let toastTimer = null;
  const dropdownInstances = [];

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

  function syncAllDropdowns() {
    for (const d of dropdownInstances) d.sync();
  }

  document.addEventListener("click", closeAllDropdowns);
  window.addEventListener("resize", closeAllDropdowns);
  window.addEventListener("scroll", closeAllDropdowns, true);

  // Client-side stream preferences (independent of PC defaults)
  let clientFps = parseInt(localStorage.getItem("mr_client_fps") || "0", 10) || 0;
  let clientQuality = parseInt(localStorage.getItem("mr_client_quality") || "0", 10) || 0;
  let clientScale = parseInt(localStorage.getItem("mr_client_scale") || "100", 10) || 100;
  let orientPref = localStorage.getItem("mr_orient") || "auto";

  // ---------------- i18n & Theme ----------------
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
    $("bubbleType").title = t("ctrl.bubble_type");
    $("bubbleKb").title = t("ctrl.bubble_kb");
    syncAllDropdowns();
    updateDrawerMeta();
  }

  async function loadI18n() {
    const l = resolveLang();
    strings = MR_I18N && MR_I18N[l] ? { ...MR_I18N[l] } : {};
    applyLang();
    try {
      const r = await fetch(`${BASE}/api/i18n?lang=${l}`, { signal: AbortSignal.timeout(2500) });
      if (r.ok) {
        const j = await r.json();
        if (j.strings) {
          strings = { ...strings, ...j.strings };
          applyLang();
        }
      }
    } catch {}
  }

  function showToast(msg, kind = "") {
    const el = $("toast");
    el.textContent = msg;
    el.className = "toast show" + (kind ? " " + kind : "");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { el.className = "toast"; }, 2400);
  }

  function setStatus(txt, online) {
    $("statusBadge").textContent = txt;
    $("connDot").className = "menu-dot" + (online ? " online" : "");
    updateDrawerMeta();
  }

  function updateDrawerMeta() {
    const typeText = connType === "remote" ? t("session.type.remote") : t("session.type.local");
    const numText = sessionNumber ? ` #${sessionNumber}` : "";
    const pText = playerLabel ? ` · ${playerLabel}` : "";
    const codeText = deviceCode ? ` · ${deviceCode}` : "";
    $("drawerMeta").textContent = `${typeText}${numText}${pText}${codeText}`;
  }

  function updateViewOnly() {
    $("viewOnlyBadge").classList.toggle("hidden", permission !== "view_only");
  }

  function vibrate(ms = 22) {
    if (vibEnabled && navigator.vibrate) {
      try { navigator.vibrate(ms); } catch {}
    }
  }

  // ---------------- Drawer ----------------
  function openDrawer() {
    $("drawerBackdrop").classList.remove("hidden");
    $("drawer").classList.remove("hidden");
    $("drawer").setAttribute("aria-hidden", "false");
    loadFiles();
  }
  function closeDrawer() {
    $("drawerBackdrop").classList.add("hidden");
    $("drawer").classList.add("hidden");
    $("drawer").setAttribute("aria-hidden", "true");
  }
  $("btnMenu").onclick = () => {
    if ($("drawer").classList.contains("hidden")) openDrawer();
    else closeDrawer();
  };
  $("btnDrawerClose").onclick = closeDrawer;
  $("drawerBackdrop").onclick = closeDrawer;

  // ---------------- Mode Switching ----------------
  function setMode(mode) {
    if (mode === "remote" && hostConfig.allows_remote_input === false) {
      mode = "gamepad";
    }
    if (mode === "gamepad" && hostConfig.allows_gamepad === false) {
      mode = "remote";
    }
    activeMode = mode === "gamepad" ? "gamepad" : "remote";
    localStorage.setItem("mr_active_mode", activeMode);

    $("tabModeRemote").classList.toggle("is-active", activeMode === "remote");
    $("tabModeGamepad").classList.toggle("is-active", activeMode === "gamepad");
    $("gamepadLayer").classList.toggle("hidden", activeMode !== "gamepad");
    $("bubbleLayer").classList.toggle("hidden", activeMode !== "remote");
    $("remoteGestureHint").classList.toggle("hidden", activeMode !== "remote");
    if (activeMode === "gamepad") {
      closeKeyboard();
    } else if (editingLayout) {
      setEditLayout(false);
    }
  }

  $("tabModeRemote").onclick = () => { setMode("remote"); closeDrawer(); };
  $("tabModeGamepad").onclick = () => { setMode("gamepad"); closeDrawer(); };

  // ---------------- WebSocket Helpers ----------------
  function sendControl(obj) {
    if (!controlWs || controlWs.readyState !== WebSocket.OPEN) return;
    controlWs.send(JSON.stringify(obj));
  }
  // Coalesced high-frequency mouse movement (prevents 240Hz WebSocket flood)
  let pendingMove = null;
  let moveRaf = 0;
  function sendMouseAbs(x, y) {
    pendingMove = { x, y };
    if (!moveRaf) {
      moveRaf = requestAnimationFrame(() => {
        moveRaf = 0;
        if (pendingMove) {
          sendControl({ action: "mouse_move_abs", x: pendingMove.x, y: pendingMove.y });
          pendingMove = null;
        }
      });
    }
  }
  function sendClick(btn = "left") {
    sendControl({ action: btn === "right" ? "mouse_right_click" : "mouse_left_click" });
  }
  function sendDblClick(btn = "left") { sendControl({ action: "mouse_double_click", button: btn }); }
  function sendPress(btn = "left") { sendControl({ action: "mouse_press", button: btn }); }
  function sendRelease(btn = "left") { sendControl({ action: "mouse_release", button: btn }); }
  function sendScroll(delta) { sendControl({ action: "mouse_scroll", delta }); }
  function sendKey(key, down) { sendControl({ action: down ? "key_down" : "key_up", key }); }
  function sendCombo(keys) { sendControl({ action: "key_combo", keys }); }
  function sendType(text) { if (text) sendControl({ action: "type_text", text }); }

  function updateExitFullscreenBtn() {
    $("btnExitFullscreen").classList.toggle("hidden", !document.fullscreenElement);
  }

  function showDisconnectOverlay(message) {
    $("disconnectMsg").textContent = message || t("msg.disconnected_desc");
    updateExitFullscreenBtn();
    $("disconnectOverlay").classList.remove("hidden");
  }

  function hideDisconnectOverlay() {
    $("disconnectOverlay").classList.add("hidden");
  }

  // ---------------- Connect Control WS ----------------
  function connect() {
    if (!devId || !devSecret) {
      setStatus(t("msg.scan_qr"), false);
      return;
    }
    const grantParam = joinGrant ? `&grant=${encodeURIComponent(joinGrant)}` : "";
    const url = `${WS_PROTO}//${location.host}/ws/device?device_id=${encodeURIComponent(devId)}&device_secret=${encodeURIComponent(devSecret)}${grantParam}`;
    joinGrant = "";
    if (qs.has("grant")) {
      qs.delete("grant");
      const clean = qs.toString();
      history.replaceState(null, "", location.pathname + (clean ? "?" + clean : ""));
    }

    if (controlWs) { try { controlWs.close(); } catch {} }
    hideDisconnectOverlay();
    setStatus(t("status.connecting"), false);
    controlWs = new WebSocket(url);

    controlWs.onmessage = (ev) => {
      let m = {};
      try { m = JSON.parse(ev.data); } catch { return; }

      if (m.type === "paired") {
        deviceId = m.device_id;
        deviceSecret = m.device_secret;
        deviceCode = m.device_code || "";
        sessionId = m.session_id;
        sessionNumber = m.number;
        if (m.player) playerLabel = m.player;
        if (m.player_slot) {
          const nextSlot = `p${Math.min(4, Math.max(1, Number(m.player_slot)))}`;
          if (nextSlot !== slot) {
            slot = nextSlot;
            profile = loadProfile();
            renderKeyMap();
          }
        }
        connType = m.conn_type || connType;
        permission = m.permission || "full_control";
        localStorage.setItem("mr_device", JSON.stringify({
          id: deviceId,
          secret: deviceSecret,
          reusable_url: m.reusable_url || "",
        }));
        $("pendingOverlay").classList.add("hidden");
        hideDisconnectOverlay();
        setStatus(t("status.connected"), true);
        updateViewOnly();
        openScreen();
        const serverMode = m.controller_mode === "gamepad" ? "gamepad" : (m.controller_mode === "remote" ? "remote" : "");
        if (serverMode) setMode(serverMode);
        else if (remoteModeParam || connType === "remote") setMode("remote");
        else setMode(localStorage.getItem("mr_active_mode") || "remote");
      } else if (m.type === "mode_changed") {
        if (m.controller_mode === "gamepad" || m.controller_mode === "remote") {
          setMode(m.controller_mode);
          showToast(t("msg.mode_changed"));
        }
      } else if (m.type === "waiting_approval") {
        $("pendingNumber").textContent = "MeRemote";
        $("pendingCode").textContent = "";
        $("pendingMsg").textContent = t("pending.waiting");
        $("pendingOverlay").classList.remove("hidden");
        setStatus(t("status.waiting_approval"), false);
      } else if (m.type === "pending") {
        sessionId = m.session_id;
        sessionNumber = m.number;
        $("pendingNumber").textContent = `${t("pending.number")} #${m.number}`;
        $("pendingCode").textContent = m.code_6;
        $("pendingMsg").textContent = t("pending.waiting");
        $("pendingOverlay").classList.remove("hidden");
        setStatus(t("status.waiting_approval"), false);
      } else if (m.type === "permission_changed") {
        permission = m.permission || "full_control";
        updateViewOnly();
        showToast(t("msg.perm_changed"));
      } else if (m.type === "rejected") {
        $("pendingOverlay").classList.add("hidden");
        setStatus(t("status.rejected"), false);
        showDisconnectOverlay(t("status.rejected"));
      } else if (m.type === "error") {
        const key = "error." + m.message;
        const msg = strings[key] ? t(key) : t("error.generic", { message: m.message });
        setStatus(msg, false);
        showDisconnectOverlay(msg);
      }
    };

    controlWs.onerror = () => setStatus(t("error.host_not_found"), false);
    controlWs.onclose = () => {
      controlWs = null;
      closeScreen();
      closeAudio(false);
      setStatus(t("status.disconnected"), false);
      showDisconnectOverlay(t("msg.disconnected_desc"));
    };
  }

  // ---------------- Screen Stream (DXGI/JPEG -> GPU createImageBitmap Canvas) ----------------
  const screenCanvas = $("screenView");
  const screenCtx = screenCanvas.getContext("2d", { alpha: false, desynchronized: true });

  function closeScreen() {
    if (screenWs) {
      try { screenWs.close(); } catch {}
      screenWs = null;
    }
    if (lastFrameUrl) {
      URL.revokeObjectURL(lastFrameUrl);
      lastFrameUrl = null;
    }
  }

  let frameBusy = false;
  let queuedBlob = null;

  async function renderNextBlob() {
    if (frameBusy || !queuedBlob) return;
    const blob = queuedBlob;
    queuedBlob = null;
    frameBusy = true;

    if (window.createImageBitmap && screenCtx) {
      try {
        const bmp = await createImageBitmap(blob);
        if (screenCanvas.width !== bmp.width || screenCanvas.height !== bmp.height) {
          screenCanvas.width = bmp.width;
          screenCanvas.height = bmp.height;
        }
        screenCtx.drawImage(bmp, 0, 0);
        bmp.close();
        $("screenPlaceholder").classList.add("hidden");
      } catch {}
      frameBusy = false;
      if (queuedBlob) renderNextBlob();
      return;
    }

    // Fallback cho trình duyệt cũ không có createImageBitmap
    const nextUrl = URL.createObjectURL(blob);
    const img = new Image();
    img.onload = () => {
      if (screenCtx) {
        if (screenCanvas.width !== img.naturalWidth || screenCanvas.height !== img.naturalHeight) {
          screenCanvas.width = img.naturalWidth;
          screenCanvas.height = img.naturalHeight;
        }
        screenCtx.drawImage(img, 0, 0);
      }
      if (lastFrameUrl) URL.revokeObjectURL(lastFrameUrl);
      lastFrameUrl = nextUrl;
      $("screenPlaceholder").classList.add("hidden");
      frameBusy = false;
      if (queuedBlob) renderNextBlob();
    };
    img.onerror = () => {
      URL.revokeObjectURL(nextUrl);
      frameBusy = false;
      if (queuedBlob) renderNextBlob();
    };
    img.src = nextUrl;
  }

  function openScreen() {
    if (!sessionId || document.hidden) return;
    closeScreen();
    queuedBlob = null;
    frameBusy = false;
    const url = `${WS_PROTO}//${location.host}/ws/screen?session_id=${encodeURIComponent(sessionId)}&fps=${clientFps}&quality=${clientQuality}&scale=${clientScale}`;
    screenWs = new WebSocket(url);
    screenWs.binaryType = "blob";

    screenWs.onmessage = (ev) => {
      if (typeof ev.data === "string") return;
      // Gửi ack ngay khi nhận frame để encode / mạng / giải mã chạy song song với cửa sổ 2 frame
      if (screenWs && screenWs.readyState === WebSocket.OPEN) {
        try { screenWs.send(new Uint8Array([1])); } catch {}
      }
      queuedBlob = ev.data;
      renderNextBlob();
    };

    screenWs.onclose = () => {
      screenWs = null;
    };
  }

  // ---------------- PC Audio Stream (WASAPI Loopback -> Web Audio API) ----------------
  function setAudioStatus(text, kind = "") {
    const el = $("audioStatus");
    if (!el) return;
    el.textContent = text;
    el.className = "msg" + (kind ? " " + kind : "");
  }

  function ensureAudioCtx() {
    if (!audioCtx) {
      const AC = window.AudioContext || window.webkitAudioContext;
      if (!AC) return null;
      audioCtx = new AC({ latencyHint: "interactive" });
      audioGain = audioCtx.createGain();
      audioGain.gain.value = Math.max(0, Math.min(1, audioVol / 100));
      audioGain.connect(audioCtx.destination);
    }
    if (audioCtx.state === "suspended") {
      audioCtx.resume().catch(() => {});
    }
    return audioCtx;
  }

  function closeAudio(resetToggle = false) {
    if (audioWs) {
      try { audioWs.close(); } catch {}
      audioWs = null;
    }
    nextAudioTime = 0;
    if (resetToggle) {
      audioEnabled = false;
      const chk = $("chkAudio");
      if (chk) chk.checked = false;
    }
    if (!audioEnabled) setAudioStatus(t("ctrl.audio_off"));
  }

  function openAudio() {
    if (!audioEnabled || !sessionId || document.hidden) return;
    if (hostConfig.audio_enabled === false) {
      setAudioStatus(t("ctrl.audio_disabled_host"), "err");
      closeAudio(true);
      return;
    }
    const ctx = ensureAudioCtx();
    if (!ctx) {
      setAudioStatus(t("ctrl.audio_err"), "err");
      return;
    }
    closeAudio(false);
    const [rateStr, chStr] = audioQuality.split(":");
    const reqRate = parseInt(rateStr, 10) || 32000;
    const reqCh = parseInt(chStr, 10) || 2;
    setAudioStatus(t("ctrl.audio_connecting"));

    const url = `${WS_PROTO}//${location.host}/ws/audio?session_id=${encodeURIComponent(sessionId)}&rate=${reqRate}&ch=${reqCh}`;
    const ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    audioWs = ws;
    nextAudioTime = 0;

    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") {
        try {
          const m = JSON.parse(ev.data);
          if (m.type === "error" && m.message === "audio_disabled") {
            setAudioStatus(t("ctrl.audio_disabled_host"), "err");
            closeAudio(true);
          }
        } catch {}
        return;
      }
      if (!audioCtx || !audioGain) return;
      const buf = ev.data;
      if (buf.byteLength <= 8) return;
      const view = new DataView(buf);
      const rate = view.getUint32(0, true);
      const ch = Math.max(1, Math.min(2, view.getUint16(4, true)));
      const pcmBytes = buf.byteLength - 8;
      const totalSamples = Math.floor(pcmBytes / 2);
      const frames = Math.floor(totalSamples / ch);
      if (frames <= 0 || rate <= 0) return;

      const audioBuf = audioCtx.createBuffer(ch, frames, rate);
      const inv = 1 / 32768;
      for (let c = 0; c < ch; c++) {
        const chData = audioBuf.getChannelData(c);
        for (let i = 0; i < frames; i++) {
          chData[i] = view.getInt16(8 + (i * ch + c) * 2, true) * inv;
        }
      }

      const src = audioCtx.createBufferSource();
      src.buffer = audioBuf;
      src.connect(audioGain);

      const now = audioCtx.currentTime;
      // Giữ độ trễ ~40ms, tự bắt kịp nếu mạng giật > 180ms
      if (nextAudioTime < now || nextAudioTime > now + 0.18) {
        nextAudioTime = now + 0.04;
      }
      src.start(nextAudioTime);
      nextAudioTime += audioBuf.duration;
      setAudioStatus(t("ctrl.audio_live", { rate }), "ok");
    };

    ws.onerror = () => {
      if (audioWs === ws) setAudioStatus(t("ctrl.audio_err"), "err");
    };
    ws.onclose = () => {
      if (audioWs === ws) {
        audioWs = null;
        if (!audioEnabled) setAudioStatus(t("ctrl.audio_off"));
      }
    };
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      closeScreen();
      closeAudio(false);
    } else if (sessionId && controlWs && controlWs.readyState === WebSocket.OPEN) {
      openScreen();
      if (audioEnabled) openAudio();
    }
  });

  // ---------------- Stream Orientation ----------------
  function applyOrientation() {
    $("orientSeg").querySelectorAll(".seg-btn").forEach((b) => {
      b.classList.toggle("is-active", b.dataset.orient === orientPref);
    });
    const vp = $("viewport");
    vp.classList.toggle("rot-landscape", orientPref === "landscape" && window.innerHeight > window.innerWidth);
    if (screen.orientation && screen.orientation.lock) {
      if (orientPref === "auto") {
        try { screen.orientation.unlock(); } catch {}
      } else {
        screen.orientation.lock(orientPref === "landscape" ? "landscape" : "portrait").catch(() => {});
      }
    }
  }
  $("orientSeg").addEventListener("click", (e) => {
    const btn = e.target.closest(".seg-btn");
    if (!btn) return;
    orientPref = btn.dataset.orient;
    localStorage.setItem("mr_orient", orientPref);
    applyOrientation();
  });
  window.addEventListener("resize", applyOrientation);

  // ---------------- Remote Canvas Gestures & 2-Finger Pinch Zoom ----------------
  // Tap = left click, Long press = right click, Double tap = double click,
  // 1-finger drag = move/drag, 2-finger pinch = zoom/pan, 2-finger parallel vertical drag = scroll
  const screenImg = $("screenView");
  const resetZoomBtn = $("btnResetZoom");
  const activePointers = new Map();
  let gesture = null;
  let longPressTimer = null;
  let lastTapTime = 0;
  let lastScrollY = null;
  let zoomScale = 1;
  let panX = 0;
  let panY = 0;
  let pinchState = null;

  function clampPan() {
    if (zoomScale <= 1.01) {
      zoomScale = 1;
      panX = 0;
      panY = 0;
      return;
    }
    const vw = window.innerWidth || 1;
    const vh = window.innerHeight || 1;
    const minX = vw - vw * zoomScale;
    const minY = vh - vh * zoomScale;
    panX = Math.max(minX, Math.min(0, panX));
    panY = Math.max(minY, Math.min(0, panY));
  }

  function applyZoomTransform() {
    clampPan();
    if (zoomScale <= 1.01) {
      screenImg.style.transform = "";
      resetZoomBtn.classList.add("hidden");
    } else {
      screenImg.style.transform = `translate3d(${panX}px, ${panY}px, 0) scale(${zoomScale})`;
      resetZoomBtn.textContent = `${Math.round(zoomScale * 100)}%`;
      resetZoomBtn.classList.remove("hidden");
    }
  }

  resetZoomBtn.onclick = () => {
    zoomScale = 1;
    panX = 0;
    panY = 0;
    applyZoomTransform();
  };

  function showRipple(x, y, isRight = false) {
    const r = $("touchRipple");
    r.className = "touch-ripple" + (isRight ? " right" : "");
    r.style.left = `${x}px`;
    r.style.top = `${y}px`;
    void r.offsetWidth;
    r.classList.add("pulse");
  }

  function normPos(clientX, clientY) {
    const rect = screenImg.getBoundingClientRect();
    const natW = screenImg.width || rect.width || 1;
    const natH = screenImg.height || rect.height || 1;
    const imgRatio = natW / natH;
    const boxRatio = rect.width / Math.max(rect.height, 1);
    let drawW = rect.width;
    let drawH = rect.height;
    let offsetX = 0;
    let offsetY = 0;
    if (imgRatio > boxRatio) {
      drawH = rect.width / imgRatio;
      offsetY = (rect.height - drawH) / 2;
    } else {
      drawW = rect.height * imgRatio;
      offsetX = (rect.width - drawW) / 2;
    }
    const nx = (clientX - rect.left - offsetX) / Math.max(drawW, 1);
    const ny = (clientY - rect.top - offsetY) / Math.max(drawH, 1);
    return { x: Math.max(0, Math.min(1, nx)), y: Math.max(0, Math.min(1, ny)) };
  }

  screenImg.addEventListener("pointerdown", (e) => {
    if (activeMode !== "remote") return;
    if (document.activeElement && document.activeElement !== document.body && typeof document.activeElement.blur === "function") {
      document.activeElement.blur();
    }
    e.preventDefault();
    activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });

    if (activePointers.size === 2) {
      clearTimeout(longPressTimer);
      longPressTimer = null;
      if (gesture && gesture.dragging) sendRelease("left");
      gesture = null;
      const pts = [...activePointers.values()];
      const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
      const midX = (pts[0].x + pts[1].x) / 2;
      const midY = (pts[0].y + pts[1].y) / 2;
      lastScrollY = midY;
      pinchState = {
        startDist: Math.max(10, dist),
        startScale: zoomScale,
        startMidX: midX,
        startMidY: midY,
        startPanX: panX,
        startPanY: panY,
        mode: null,
      };
      return;
    }

    const pos = normPos(e.clientX, e.clientY);
    sendMouseAbs(pos.x, pos.y);
    gesture = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      startTime: Date.now(),
      dragging: false,
      longPressed: false,
    };

    clearTimeout(longPressTimer);
    longPressTimer = setTimeout(() => {
      if (gesture && !gesture.dragging && !gesture.longPressed) {
        gesture.longPressed = true;
        sendClick("right");
        showRipple(gesture.startX, gesture.startY, true);
        vibrate(35);
      }
    }, 480);
  }, { passive: false });

  screenImg.addEventListener("pointermove", (e) => {
    if (activeMode !== "remote") return;
    e.preventDefault();
    if (activePointers.has(e.pointerId)) {
      activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    }

    if (activePointers.size === 2) {
      const pts = [...activePointers.values()];
      const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
      const midX = (pts[0].x + pts[1].x) / 2;
      const midY = (pts[0].y + pts[1].y) / 2;

      if (pinchState) {
        const distDelta = Math.abs(dist - pinchState.startDist);
        const moveDist = Math.hypot(midX - pinchState.startMidX, midY - pinchState.startMidY);
        if (!pinchState.mode) {
          if (distDelta > 14 || zoomScale > 1.05) {
            pinchState.mode = "zoom";
          } else if (moveDist > 12) {
            pinchState.mode = "scroll";
          }
        }
        if (pinchState.mode === "zoom") {
          const nextScale = Math.max(1, Math.min(4, pinchState.startScale * (dist / pinchState.startDist)));
          const ratio = nextScale / pinchState.startScale;
          panX = midX - (pinchState.startMidX - pinchState.startPanX) * ratio;
          panY = midY - (pinchState.startMidY - pinchState.startPanY) * ratio;
          zoomScale = nextScale;
          applyZoomTransform();
          return;
        }
      }

      if (lastScrollY !== null) {
        const dy = midY - lastScrollY;
        if (Math.abs(dy) >= 14) {
          sendScroll(dy > 0 ? 1 : -1);
          lastScrollY = midY;
        }
      }
      return;
    }

    const pos = normPos(e.clientX, e.clientY);
    sendMouseAbs(pos.x, pos.y);

    if (gesture && e.pointerId === gesture.pointerId) {
      const dist = Math.hypot(e.clientX - gesture.startX, e.clientY - gesture.startY);
      if (dist > 10 && !gesture.longPressed) {
        clearTimeout(longPressTimer);
        longPressTimer = null;
        if (!gesture.dragging && e.pointerType === "touch") {
          gesture.dragging = true;
          sendPress("left");
        }
      }
    }
  }, { passive: false });

  function finishPointer(e) {
    activePointers.delete(e.pointerId);
    if (activePointers.size < 2) {
      lastScrollY = null;
      pinchState = null;
    }
    if (!gesture || e.pointerId !== gesture.pointerId) return;
    clearTimeout(longPressTimer);
    longPressTimer = null;

    if (gesture.dragging) {
      sendRelease("left");
    } else if (!gesture.longPressed) {
      const now = Date.now();
      if (now - lastTapTime < 340) {
        sendDblClick("left");
        lastTapTime = 0;
      } else {
        sendClick("left");
        lastTapTime = now;
      }
      showRipple(e.clientX, e.clientY, false);
    }
    gesture = null;
  }
  screenImg.addEventListener("pointerup", finishPointer, { passive: false });
  screenImg.addEventListener("pointercancel", finishPointer, { passive: false });
  screenImg.addEventListener("wheel", (e) => {
    if (activeMode !== "remote") return;
    e.preventDefault();
    sendScroll(e.deltaY < 0 ? 1 : -1);
  }, { passive: false });
  screenImg.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    if (activeMode === "remote") sendClick("right");
  });

  // ---------------- Two Draggable Bubbles (Remote Mode) ----------------
  function loadBubblePositions() {
    let saved = {};
    try { saved = JSON.parse(localStorage.getItem("mr_bubbles") || "{}"); } catch {}
    document.querySelectorAll(".float-bubble").forEach((el) => {
      const id = el.dataset.bubble;
      if (saved[id]) {
        el.style.left = `${Math.max(8, Math.min(window.innerWidth - 60, saved[id].x))}px`;
        el.style.top = `${Math.max(8, Math.min(window.innerHeight - 60, saved[id].y))}px`;
        el.style.right = "auto";
        el.style.bottom = "auto";
      }
    });
  }

  function makeDraggableBubble(el, onTap) {
    let start = null;
    let moved = false;
    el.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      el.setPointerCapture(e.pointerId);
      const rect = el.getBoundingClientRect();
      start = { x: e.clientX, y: e.clientY, left: rect.left, top: rect.top };
      moved = false;
    });
    el.addEventListener("pointermove", (e) => {
      if (!start) return;
      const dx = e.clientX - start.x;
      const dy = e.clientY - start.y;
      if (Math.hypot(dx, dy) > 8) moved = true;
      if (moved) {
        const nx = Math.max(8, Math.min(window.innerWidth - el.offsetWidth - 8, start.left + dx));
        const ny = Math.max(8, Math.min(window.innerHeight - el.offsetHeight - 8, start.top + dy));
        el.style.left = `${nx}px`;
        el.style.top = `${ny}px`;
        el.style.right = "auto";
        el.style.bottom = "auto";
      }
    });
    el.addEventListener("pointerup", () => {
      if (!start) return;
      if (moved) {
        const rect = el.getBoundingClientRect();
        let saved = {};
        try { saved = JSON.parse(localStorage.getItem("mr_bubbles") || "{}"); } catch {}
        saved[el.dataset.bubble] = { x: rect.left, y: rect.top };
        localStorage.setItem("mr_bubbles", JSON.stringify(saved));
      } else {
        onTap();
      }
      start = null;
    });
  }

  // ---------------- Dual Keyboard (Text Type & PC Keyboard Emulator) ----------------
  function openKeyboard(mode) {
    kbMode = mode === "emu" ? "emu" : "type";
    $("kbSheet").classList.remove("hidden");
    $("kbTabType").classList.toggle("is-active", kbMode === "type");
    $("kbTabEmu").classList.toggle("is-active", kbMode === "emu");
    $("kbModeType").classList.toggle("hidden", kbMode !== "type");
    $("kbModeEmu").classList.toggle("hidden", kbMode !== "emu");
    $("bubbleType").classList.toggle("active", kbMode === "type");
    $("bubbleKb").classList.toggle("active", kbMode === "emu");
    if (kbMode === "type") setTimeout(() => $("typeInput").focus(), 60);
  }

  function closeKeyboard() {
    $("kbSheet").classList.add("hidden");
    $("bubbleType").classList.remove("active");
    $("bubbleKb").classList.remove("active");
    clearModifiers();
  }

  makeDraggableBubble($("bubbleType"), () => {
    if (!$("kbSheet").classList.contains("hidden") && kbMode === "type") closeKeyboard();
    else openKeyboard("type");
  });
  makeDraggableBubble($("bubbleKb"), () => {
    if (!$("kbSheet").classList.contains("hidden") && kbMode === "emu") closeKeyboard();
    else openKeyboard("emu");
  });
  $("kbTabType").onclick = () => openKeyboard("type");
  $("kbTabEmu").onclick = () => openKeyboard("emu");
  $("btnKbClose").onclick = closeKeyboard;

  function submitTypeInput() {
    const val = $("typeInput").value;
    if (!val) return;
    sendType(val);
    $("typeInput").value = "";
    vibrate(14);
  }
  $("btnSendType").onclick = submitTypeInput;
  $("typeInput").addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      if ($("typeInput").value) submitTypeInput();
      else sendCombo(["enter"]);
    }
  });
  document.querySelectorAll("[data-quick]").forEach((btn) => {
    btn.onclick = () => { sendCombo([btn.dataset.quick]); vibrate(12); };
  });

  // ---------------- 61-Key ANSI 60% Keyboard Emulator ----------------
  const latchedMods = new Set();
  let fnActive = false;
  let capsActive = false;

  const KB_61_ROWS = MR_KB_61_ROWS;

  const emuRows = $("emuRows");
  const emuKeyRefs = [];

  function syncEmuKeyboard() {
    emuKeyRefs.forEach(({ el, def }) => {
      el.classList.toggle("latched", Boolean(def.isMod && latchedMods.has(def.isMod)) || Boolean(def.isCaps && capsActive));
      el.classList.toggle("fn-on", Boolean(def.isFn && fnActive));
      el.classList.toggle("fn-hint", Boolean(fnActive && def.fn));
      if (fnActive && def.fnl) {
        el.textContent = def.fnl;
      } else if (def.k.length === 1 && def.k >= "a" && def.k <= "z") {
        el.textContent = (capsActive || latchedMods.has("shift")) ? def.k.toUpperCase() : def.k.toLowerCase();
      } else {
        el.textContent = def.l;
      }
    });
  }

  function clearModifiers() {
    latchedMods.clear();
    fnActive = false;
    syncEmuKeyboard();
  }

  function triggerEmuKey(def) {
    if (def.isFn) {
      fnActive = !fnActive;
      syncEmuKeyboard();
      vibrate(10);
      return;
    }
    if (def.isMod) {
      if (latchedMods.has(def.isMod)) latchedMods.delete(def.isMod);
      else latchedMods.add(def.isMod);
      syncEmuKeyboard();
      vibrate(10);
      return;
    }
    if (def.isCaps) {
      capsActive = !capsActive;
      sendCombo(["capslock"]);
      syncEmuKeyboard();
      vibrate(10);
      return;
    }
    const targetKey = (fnActive && def.fn) ? def.fn : def.k;
    if (latchedMods.size > 0) {
      sendCombo([...latchedMods, targetKey]);
      latchedMods.clear();
    } else {
      sendCombo([targetKey]);
    }
    if (fnActive && def.fn) fnActive = false;
    syncEmuKeyboard();
    vibrate(12);
  }

  KB_61_ROWS.forEach((row) => {
    const rowEl = document.createElement("div");
    rowEl.className = "emu-row";
    row.forEach((def) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "emu-key" + (def.mod ? " mod-key" : "");
      b.style.setProperty("--u", String(def.u || 1));
      b.textContent = def.l;
      b.addEventListener("pointerdown", (e) => {
        e.preventDefault();
        triggerEmuKey(def);
      }, { passive: false });
      rowEl.appendChild(b);
      emuKeyRefs.push({ el: b, def });
    });
    emuRows.appendChild(rowEl);
  });
  syncEmuKeyboard();

  async function pushClipboardAndPaste(text) {
    if (!text) return;
    try {
      const r = await fetch(`${BASE}/api/clipboard`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ text, paste: true }),
      });
      if (!r.ok) throw new Error(String(r.status));
      showToast(t("msg.clipboard_ok"), "ok");
    } catch {
      sendType(text);
      showToast(t("msg.clipboard_ok"), "ok");
    }
  }

  // Physical keyboard pass-through & Ctrl+V clipboard forwarding
  let capturingKey = null;
  window.addEventListener("paste", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (activeMode !== "remote" || !controlWs || controlWs.readyState !== WebSocket.OPEN) return;
    const text = (e.clipboardData && e.clipboardData.getData("text/plain")) || "";
    if (text) {
      e.preventDefault();
      pushClipboardAndPaste(text);
    }
  });
  window.addEventListener("keydown", async (e) => {
    if (capturingKey) {
      e.preventDefault();
      const k = e.key.toLowerCase();
      profile[capturingKey] = k;
      localStorage.setItem("mr_profile", JSON.stringify(profile));
      capturingKey = null;
      renderKeyMap();
      return;
    }
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (activeMode !== "remote" || !controlWs || controlWs.readyState !== WebSocket.OPEN) return;
    if (e.isComposing || e.key === "Process") return;
    // Ctrl+V / Cmd+V: chuyển nội dung clipboard của thiết bị điều khiển lên máy tính và dán
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "v") {
      if (navigator.clipboard && navigator.clipboard.readText) {
        e.preventDefault();
        try {
          const text = await navigator.clipboard.readText();
          if (text) {
            await pushClipboardAndPaste(text);
            return;
          }
        } catch {}
        sendCombo(["ctrl", "v"]);
      }
      return;
    }
    if (e.key === "Shift" || e.key === "Control" || e.key === "Alt" || e.key === "Meta") {
      sendKey(e.key, true);
      return;
    }
    e.preventDefault();
    sendKey(e.key, true);
  });
  window.addEventListener("keyup", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (activeMode !== "remote" || !controlWs || controlWs.readyState !== WebSocket.OPEN) return;
    sendKey(e.key, false);
  });
  window.addEventListener("compositionend", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (activeMode !== "remote" || !controlWs || controlWs.readyState !== WebSocket.OPEN) return;
    if (e.data) sendType(e.data);
  });

  // ---------------- Gamepad Profile, Opacity, Scale, Drag Layout ----------------
  const DEFAULT_PROFILES = MR_DEFAULT_PROFILES;
  let profile = loadProfile();
  function loadProfile() {
    try {
      const s = JSON.parse(localStorage.getItem("mr_profile") || "null");
      if (s && typeof s === "object") return { ...DEFAULT_PROFILES[slot], ...s };
    } catch {}
    return { ...DEFAULT_PROFILES[slot] };
  }

  document.querySelectorAll(".gp-btn").forEach((btn) => {
    const ctrl = btn.dataset.ctrl;
    let activePid = null;
    btn.addEventListener("pointerdown", (e) => {
      if (editingLayout) return;
      e.preventDefault();
      if (activePid !== null) return;
      activePid = e.pointerId;
      btn.setPointerCapture(e.pointerId);
      btn.classList.add("active");
      sendControl({ action: "press", key: profile[ctrl] || ctrl });
      vibrate(20);
    }, { passive: false });
    const release = (e) => {
      if (activePid !== e.pointerId) return;
      activePid = null;
      btn.classList.remove("active");
      sendControl({ action: "release", key: profile[ctrl] || ctrl });
    };
    btn.addEventListener("pointerup", release);
    btn.addEventListener("pointercancel", release);
  });

  function applyButtonStyle() {
    const op = parseInt(localStorage.getItem("mr_gp_opacity") || "80", 10);
    const sc = parseInt(localStorage.getItem("mr_gp_scale") || "100", 10);
    document.documentElement.style.setProperty("--gp-opacity", String(op / 100));
    document.documentElement.style.setProperty("--gp-scale", String(sc / 100));
    $("rangeOpacity").value = String(op);
    $("rangeScale").value = String(sc);
    $("lblOpacity").textContent = `${op}%`;
    $("lblScale").textContent = `${sc}%`;
  }

  $("rangeOpacity").oninput = () => {
    localStorage.setItem("mr_gp_opacity", $("rangeOpacity").value);
    applyButtonStyle();
  };
  $("rangeScale").oninput = () => {
    localStorage.setItem("mr_gp_scale", $("rangeScale").value);
    applyButtonStyle();
  };

  function applyWidgetPositions() {
    let saved = {};
    try { saved = JSON.parse(localStorage.getItem("mr_gp_pos") || "{}"); } catch {}
    document.querySelectorAll(".gp-widget").forEach((w) => {
      const pos = saved[w.dataset.widget];
      if (pos) {
        w.style.left = `${pos.x}px`;
        w.style.top = `${pos.y}px`;
        w.style.right = "auto";
        w.style.bottom = "auto";
        if (w.id === "wSystem") w.style.transform = `scale(var(--gp-scale))`;
      } else {
        w.style.left = "";
        w.style.top = "";
        w.style.right = "";
        w.style.bottom = "";
        w.style.transform = "";
      }
    });
  }

  document.querySelectorAll(".gp-widget").forEach((w) => {
    let drag = null;
    w.addEventListener("pointerdown", (e) => {
      if (!editingLayout) return;
      e.preventDefault();
      w.setPointerCapture(e.pointerId);
      const rect = w.getBoundingClientRect();
      drag = { x: e.clientX, y: e.clientY, left: rect.left, top: rect.top };
    });
    w.addEventListener("pointermove", (e) => {
      if (!drag) return;
      const nx = Math.max(4, Math.min(window.innerWidth - 40, drag.left + (e.clientX - drag.x)));
      const ny = Math.max(4, Math.min(window.innerHeight - 40, drag.top + (e.clientY - drag.y)));
      w.style.left = `${nx}px`;
      w.style.top = `${ny}px`;
      w.style.right = "auto";
      w.style.bottom = "auto";
      if (w.id === "wSystem") w.style.transform = `scale(var(--gp-scale))`;
    });
    w.addEventListener("pointerup", () => {
      if (!drag) return;
      const rect = w.getBoundingClientRect();
      let saved = {};
      try { saved = JSON.parse(localStorage.getItem("mr_gp_pos") || "{}"); } catch {}
      saved[w.dataset.widget] = { x: rect.left, y: rect.top };
      localStorage.setItem("mr_gp_pos", JSON.stringify(saved));
      drag = null;
    });
  });

  function setEditLayout(on) {
    editingLayout = Boolean(on);
    if (editingLayout && activeMode !== "gamepad") setMode("gamepad");
    $("gamepadLayer").classList.toggle("editing", editingLayout);
    $("editBanner").classList.toggle("hidden", !editingLayout);
    if (editingLayout) closeDrawer();
  }
  $("btnEditLayout").onclick = () => setEditLayout(true);
  $("btnEditDone").onclick = () => setEditLayout(false);
  $("btnResetLayout").onclick = () => {
    localStorage.removeItem("mr_gp_pos");
    localStorage.removeItem("mr_gp_opacity");
    localStorage.removeItem("mr_gp_scale");
    applyButtonStyle();
    applyWidgetPositions();
    showToast(t("btn.reset"), "ok");
  };

  function renderKeyMap() {
    const grid = $("mapGrid");
    grid.innerHTML = "";
    Object.keys(DEFAULT_PROFILES.p1).forEach((ctrl) => {
      const row = document.createElement("div");
      row.className = "map-row";
      const lbl = document.createElement("span");
      lbl.className = "map-label";
      lbl.textContent = ctrl.toUpperCase();
      const inp = document.createElement("input");
      inp.type = "text";
      inp.readOnly = true;
      inp.className = "map-input";
      inp.value = capturingKey === ctrl ? "..." : (profile[ctrl] || ctrl);
      inp.onclick = () => { capturingKey = ctrl; renderKeyMap(); };
      row.append(lbl, inp);
      grid.appendChild(row);
    });
  }

  // ---------------- Drawer Controls ----------------
  $("selClientFps").value = String(clientFps);
  $("selClientQuality").value = String(clientQuality);
  $("selClientScale").value = String(clientScale);

  function updateClientStreamPrefs() {
    clientFps = parseInt($("selClientFps").value, 10) || 0;
    clientQuality = parseInt($("selClientQuality").value, 10) || 0;
    clientScale = parseInt($("selClientScale").value, 10) || 100;
    localStorage.setItem("mr_client_fps", String(clientFps));
    localStorage.setItem("mr_client_quality", String(clientQuality));
    localStorage.setItem("mr_client_scale", String(clientScale));
    if (sessionId) openScreen();
  }
  $("selClientFps").onchange = updateClientStreamPrefs;
  $("selClientQuality").onchange = updateClientStreamPrefs;
  $("selClientScale").onchange = updateClientStreamPrefs;

  // Audio controls
  $("selAudioQuality").value = audioQuality;
  $("rangeAudioVol").value = String(audioVol);
  $("lblAudioVol").textContent = `${audioVol}%`;
  $("chkAudio").onchange = () => {
    audioEnabled = $("chkAudio").checked;
    if (audioEnabled) {
      openAudio();
    } else {
      closeAudio(false);
    }
  };
  $("selAudioQuality").onchange = () => {
    audioQuality = $("selAudioQuality").value;
    localStorage.setItem("mr_audio_quality", audioQuality);
    if (audioEnabled) openAudio();
  };
  $("rangeAudioVol").oninput = () => {
    audioVol = parseInt($("rangeAudioVol").value, 10) || 0;
    localStorage.setItem("mr_audio_vol", String(audioVol));
    $("lblAudioVol").textContent = `${audioVol}%`;
    if (audioGain) audioGain.gain.value = Math.max(0, Math.min(1, audioVol / 100));
  };

  $("chkVib").checked = vibEnabled;
  $("chkVib").onchange = () => {
    vibEnabled = $("chkVib").checked;
    localStorage.setItem("mr_vib", vibEnabled ? "1" : "0");
  };

  $("btnFullscreen").onclick = () => {
    if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    else document.documentElement.requestFullscreen().catch(() => {});
    closeDrawer();
  };

  $("selLang").onchange = () => {
    langPref = $("selLang").value;
    localStorage.setItem("mr_lang", langPref);
    loadI18n();
  };
  $("selTheme").onchange = () => {
    themePref = $("selTheme").value;
    localStorage.setItem("mr_theme", themePref);
    applyTheme();
  };

  // ---------------- Clipboard Transfer ----------------
  $("btnClipPaste").onclick = async () => {
    const text = $("clipText").value;
    if (!text) return;
    await pushClipboardAndPaste(text);
  };
  $("btnClipPull").onclick = async () => {
    try {
      const r = await fetch(`${BASE}/api/clipboard`);
      if (!r.ok) throw new Error(String(r.status));
      const j = await r.json();
      $("clipText").value = j.text || "";
      showToast(t("msg.clipboard_pulled"), "ok");
    } catch (err) {
      showToast(t("error.generic", { message: err.message }), "err");
    }
  };

  // ---------------- File Transfer ----------------
  async function loadFiles() {
    const box = $("fileList");
    try {
      const r = await fetch(`${BASE}/api/files`);
      if (!r.ok) return;
      const j = await r.json();
      box.innerHTML = "";
      const files = j.files || [];
      if (!files.length) {
        const empty = document.createElement("div");
        empty.className = "msg";
        empty.textContent = t("ctrl.files_empty");
        box.appendChild(empty);
        return;
      }
      files.forEach((f) => {
        const item = document.createElement("div");
        item.className = "file-item";
        const name = document.createElement("span");
        name.className = "file-name";
        name.textContent = f.name;
        const link = document.createElement("a");
        link.className = "file-link";
        link.href = `${BASE}/api/files/download/${encodeURIComponent(f.name)}`;
        link.textContent = t("btn.download");
        item.append(name, link);
        box.appendChild(item);
      });
    } catch {}
  }

  $("btnRefreshFiles").onclick = loadFiles;
  $("btnUploadFile").onclick = () => $("fileInput").click();
  $("fileInput").onchange = async () => {
    const files = [...($("fileInput").files || [])];
    if (!files.length) return;
    for (const file of files) {
      try {
        const r = await fetch(`${BASE}/api/files/upload?filename=${encodeURIComponent(file.name)}`, {
          method: "POST",
          body: file,
        });
        if (!r.ok) throw new Error(String(r.status));
        showToast(t("msg.upload_ok"), "ok");
      } catch (err) {
        showToast(t("error.generic", { message: err.message }), "err");
      }
    }
    $("fileInput").value = "";
    loadFiles();
  };

  document.addEventListener("fullscreenchange", updateExitFullscreenBtn);

  // ---------------- Disconnect & Reconnect ----------------
  $("btnDisconnect").onclick = () => {
    sendControl({ action: "release_all" });
    closeScreen();
    closeAudio(true);
    if (controlWs) { try { controlWs.close(); } catch {} controlWs = null; }
    closeDrawer();
    setStatus(t("status.disconnected"), false);
    showDisconnectOverlay(t("msg.disconnected_desc"));
  };
  $("btnReconnect").onclick = () => {
    connect();
  };
  $("btnExitFullscreen").onclick = () => {
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(() => {});
    }
  };

  // ---------------- Init ----------------
  async function init() {
    document.querySelectorAll("select.dn-native-select").forEach(enhanceSelect);
    applyTheme();
    await loadI18n();
    applyButtonStyle();
    applyWidgetPositions();
    applyOrientation();
    loadBubblePositions();
    renderKeyMap();
    try {
      const r = await fetch(`${BASE}/api/config`);
      if (r.ok) hostConfig = await r.json();
    } catch {}
    syncAllDropdowns();
    setMode(activeMode);
    connect();
  }
  init();
})();
