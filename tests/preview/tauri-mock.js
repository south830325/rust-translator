// 預覽專用：用瀏覽器模擬 Tauri 的 window.__TAURI__（invoke 與事件）。
// 真正的程式裡這些呼叫會進到 Rust；這裡全部轉給外層預覽頁面處理。
(function () {
  const label = /overlay\.html/.test(location.pathname) ? "overlay"
    : /dock\.html/.test(location.pathname) ? "dock" : "main";

  // 有些瀏覽環境不允許 localStorage，就改用外層頁面提供的共用記憶體版本
  try {
    localStorage.setItem("__t", "1");
    localStorage.removeItem("__t");
  } catch (e) {
    try {
      Object.defineProperty(window, "localStorage", { value: parent.__PREVIEW__.storage, configurable: true });
    } catch (_) { /* 改不了就用原本的 */ }
  }

  window.__TAURI__ = parent.__PREVIEW__.tauriFor(window, label);
})();
