/* MeRemote Popup */
(function () {
  const BASE_KEY = "mr_host";
  const HOST_CACHE_KEY = "mr_host_status";
  const DEFAULT_HOST = "http://127.0.0.1:8765";
  const NATIVE_HOST = "com.meremote.host";

  const statusEl = document.getElementById("status");
  const statusBox = document.getElementById("statusBox");
  const dot = document.getElementById("hostDot");
  const btnToggleHost = document.getElementById("btnToggleHost");
  const downloadHostLink = document.getElementById("downloadHostLink");

  let hostOnline = false;

  function baseUrl() {
    return (localStorage.getItem(BASE_KEY) || DEFAULT_HOST).replace(/\/$/, "");
  }

  function resolveLang() {
    let l = localStorage.getItem("mr_lang") || "auto";
    if (l === "auto") {
      l = (navigator.language || "en").split("-")[0].toLowerCase() === "vi" ? "vi" : "en";
    }
    document.body.setAttribute("data-lang", l);
    return l;
  }

  function t(key, params) {
    const l = resolveLang();
    let text = (MR_I18N && MR_I18N[l] && MR_I18N[l][key]) || (MR_I18N && MR_I18N.en && MR_I18N.en[key]) || key;
    if (params) {
      for (const k in params) text = text.replace("{" + k + "}", String(params[k]));
    }
    return text;
  }

  function applyTheme() {
    document.body.setAttribute("data-theme", localStorage.getItem("mr_theme") || "auto");
  }

  function applyLang() {
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.getAttribute("data-i18n"));
    });
    updateToggleButton();
  }

  function updateToggleButton() {
    if (hostOnline) {
      btnToggleHost.textContent = t("btn.stop_host");
      btnToggleHost.className = "btn danger";
    } else {
      btnToggleHost.textContent = t("btn.start_host");
      btnToggleHost.className = "btn primary";
    }
  }

  async function checkHost() {
    try {
      const r = await fetch(baseUrl() + "/api/ip", { signal: AbortSignal.timeout(2500) });
      if (!r.ok) throw new Error(String(r.status));
      const j = await r.json();
      hostOnline = true;
      localStorage.setItem(HOST_CACHE_KEY, JSON.stringify({ online: true, ip: j.ip, port: j.port, ts: Date.now() }));
      statusEl.textContent = t("status.host_online", { ip: j.ip, port: j.port });
      statusBox.className = "status-box ok";
      dot.className = "dot online";
      downloadHostLink.classList.add("hidden");
    } catch {
      hostOnline = false;
      localStorage.setItem(HOST_CACHE_KEY, JSON.stringify({ online: false, ts: Date.now() }));
      statusEl.textContent = t("msg.host_not_found");
      statusBox.className = "status-box err";
      dot.className = "dot";
    }
    updateToggleButton();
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
          return;
        }
        resolve(resp || {});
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

  btnToggleHost.onclick = async () => {
    btnToggleHost.disabled = true;
    const action = hostOnline ? "stop" : "start";
    statusEl.textContent = action === "start" ? t("msg.host_starting") : t("msg.host_stopping");
    statusBox.className = "status-box";
    try {
      if (action === "stop") {
        const stoppedDirect = await stopHostDirect();
        if (!stoppedDirect) await sendNative("stop");
      } else {
        await sendNative("start");
      }
      await new Promise((r) => setTimeout(r, action === "stop" ? 900 : 1200));
      await checkHost();
    } catch (err) {
      const detail = err && err.message && err.message !== "native_missing" ? ` (${err.message})` : "";
      statusEl.textContent = t("error.native_missing") + detail;
      statusBox.className = "status-box err";
      downloadHostLink.classList.remove("hidden");
    } finally {
      btnToggleHost.disabled = false;
    }
  };

  document.getElementById("open").onclick = () => {
    window.open(chrome.runtime.getURL("dashboard/dashboard.html"));
  };
  document.getElementById("test").onclick = checkHost;

  applyTheme();
  applyLang();
  checkHost();
})();
