/* MeRemote Service Worker - hiển thị thông báo gốc của trình duyệt */
chrome.runtime.onInstalled.addListener(() => {
  // Khởi tạo tiện ích.
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg && msg.type === "notify" && chrome.notifications) {
    chrome.notifications.create(
      "mr-" + Date.now() + "-" + Math.random().toString(16).slice(2, 6),
      {
        type: "basic",
        iconUrl: chrome.runtime.getURL("assets/icon-48.png"),
        title: msg.title || "MeRemote",
        message: msg.message || "",
        priority: 1,
        silent: false,
      },
      (id) => sendResponse({ ok: Boolean(id) })
    );
    return true;
  }
});
