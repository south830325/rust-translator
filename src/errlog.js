// ---------- 自動記錄錯誤（三個視窗都載入）----------
// 程式例外、未處理的 Promise 錯誤，以及各處顯示給使用者的錯誤，都送到 Rust 的錯誤記錄（report.rs），
// 「回報問題」時會附上最近的記錄（機密已移除）。
(() => {
  const WIN = /dock\.html/.test(location.pathname) ? "dock" : /overlay\.html/.test(location.pathname) ? "overlay" : "main";
  let last = "", repeat = 0;
  function report(level, message) {
    const msg = String(message || "").slice(0, 2000);
    if (!msg) return;
    // 同一個錯誤連續出現（例如每秒刷新都失敗）只記前 3 次
    if (msg === last) { if (++repeat >= 3) return; } else { last = msg; repeat = 0; }
    try { window.__TAURI__?.core.invoke("report_log", { level, source: WIN, message: msg }).catch(() => {}); } catch (e) { /* 沒有 Tauri（預覽）就算了 */ }
  }
  addEventListener("error", (e) => report("error", `${e.message} (${(e.filename || "").split("/").pop()}:${e.lineno})`));
  addEventListener("unhandledrejection", (e) => report("error", "未處理的錯誤：" + (e.reason?.message || e.reason)));
  window.ErrLog = { error: (m) => report("error", m), warn: (m) => report("warn", m), info: (m) => report("info", m) };
})();
