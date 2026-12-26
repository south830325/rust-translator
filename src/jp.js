// 日文工具（主視窗和遮罩共用）：假名注音、查詞。
// 注音用 Windows 內建的日文分析器；辭典是 JMdict，第一次查詞時下載（Rust：japanese 模組）。
(() => {
  const T = window.__TAURI__;
  const invoke = T ? T.core.invoke : async () => { throw "預覽模式：沒有 Rust 後端"; };

  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  /** [{t, r}] → 帶 <ruby> 的 HTML */
  const rubyHtml = (parts) =>
    parts.map((p) => (p.r ? `<ruby>${esc(p.t)}<rt>${esc(p.r)}</rt></ruby>` : esc(p.t))).join("");

  /** 文字裡有沒有假名（用來判斷是不是日文） */
  const hasKana = (s) => /[\u3040-\u30ff]/.test(s || "");

  /** 分詞 + 注音：[{ text, parts: [{t, r}] }] */
  const furigana = (text) => invoke("jp_furigana", { text });

  /** 一行一行注音（遮罩的「原文注音」用），回傳每行的 HTML */
  async function lineRuby(lines) {
    return Promise.all(lines.map(async (l) => {
      if (!l.trim()) return "";
      const words = await furigana(l);
      return words.map((w) => rubyHtml(w.parts)).join("");
    }));
  }

  window.JP = {
    esc,
    rubyHtml,
    hasKana,
    furigana,
    lineRuby,
    lookup: (text) => invoke("dict_lookup", { text }),
    status: () => invoke("dict_status"),
    install: () => invoke("dict_install"),
    remove: () => invoke("dict_delete"),
    ATTRIBUTION: "辭典資料：JMdict © EDRDG（CC BY-SA 4.0），經 jmdict-simplified 轉檔",
  };
})();
