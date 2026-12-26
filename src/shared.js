// ---------- 三個視窗共用：讀設定、跳脫 HTML、AI 引擎清單 ----------
// 設定存在 localStorage（三個視窗同源）。內容可能損壞或來自匯入的設定檔，
// 所以一律用 Shared.read 讀：讀不懂就當作沒有，不能讓視窗打不開。
(() => {
  const isObject = (v) => !!v && typeof v === "object" && !Array.isArray(v);

  /** 讀 JSON；內容損壞、或型別和 fallback 不同（物件／陣列）時回傳 fallback */
  function read(key, fallback) {
    const raw = localStorage.getItem(key);
    if (raw === null) return fallback;
    let v;
    try { v = JSON.parse(raw); } catch (e) { v = undefined; }
    const ok = Array.isArray(fallback) ? Array.isArray(v) : isObject(v);
    if (!ok && v !== null) window.ErrLog?.warn(`設定「${key}」內容損壞，改用預設值`);
    return ok ? v : fallback;
  }

  // 會套用翻譯風格（俚語模式等）的 AI 引擎；新增 AI 引擎只要改這裡
  const AI_ENGINES = ["openai", "gemini", "claude"];

  /** 主視窗的翻譯設定 */
  function settings() {
    const s = read("settings", {});
    const engine = typeof s.engine === "string" && s.engine ? s.engine : "google_free";
    return {
      engine,
      config: isObject(s.configs?.[engine]) ? s.configs[engine] : {},
      source: s.source || "auto",
      target: s.target || "zh-TW",
      ocrEngine: s.ocrEngine || "",
    };
  }

  /** 要附加的翻譯風格（插件設定）；這個引擎不是 AI、或沒有設定時回傳 null */
  function styleFor(engine) {
    if (!AI_ENGINES.includes(engine)) return null;
    const s = read("translateStyle", {});
    return s.prompt || s.glossary?.length ? { prompt: s.prompt || "", glossary: s.glossary || [] } : null;
  }

  /** 工作區域的存檔；位置或大小不對的區域直接略過 */
  function areas() {
    const a = read("workAreas", {});
    const num = (v) => typeof v === "number" && Number.isFinite(v);
    const list = Array.isArray(a.regions) ? a.regions : [];
    return {
      ...a,
      defaults: isObject(a.defaults) ? a.defaults : {},
      regions: list.filter((r) => isObject(r) && r.id && [r.x, r.y, r.w, r.h].every(num))
        .map((r) => ({ ...r, id: String(r.id), name: String(r.name ?? "區域") })).slice(0, 20),
    };
  }

  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  window.Shared = { read, isObject, AI_ENGINES, settings, styleFor, areas, esc };
})();
