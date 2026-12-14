// ---------- 外觀皮膚：把皮膚設定變成這個視窗的覆蓋樣式 ----------
// 皮膚由插件設定（權限「外觀皮膚」，見 plugins.js 的 theme.set），存在 localStorage("skin")。
// 三個視窗（翻譯視窗、Dock、工作區域）都載入這個檔案，各自套用自己的部分；
// 其他視窗改了皮膚時，靠 storage 事件即時更新。
(() => {
  const WIN = /dock\.html/.test(location.pathname) ? "dock" : /overlay\.html/.test(location.pathname) ? "overlay" : "main";

  const HEX = /^#[0-9a-f]{6}$/i;
  const FONT = /^[\p{L}\p{N} ,'"\-_.]{1,120}$/u;
  const COLOR_KEYS = ["accent", "bg", "card", "text", "muted", "border", "panel", "panelText"];

  // 檢查皮膚內容（插件主機設定前、這裡套用前都會檢查）；不合格的欄位直接丟掉
  function clean(skin) {
    if (!skin || typeof skin !== "object") return null;
    const out = { name: String(skin.name || "未命名皮膚").slice(0, 30), colors: {} };
    for (const k of COLOR_KEYS) if (HEX.test(skin.colors?.[k] || "")) out.colors[k] = skin.colors[k];
    for (const k of ["font", "tlFont"]) if (FONT.test(skin[k] || "")) out[k] = skin[k];
    if (["400", "500", "600", "700", "800"].includes(String(skin.tlWeight))) out.tlWeight = String(skin.tlWeight);
    if (["none", "shadow", "outline", "glow"].includes(skin.tlEffect)) out.tlEffect = skin.tlEffect;
    if (["square", "normal", "round"].includes(skin.corners)) out.corners = skin.corners;
    // 進階 CSS：不能載入外部資源（url、@import），也不能跳出 <style>
    if (typeof skin.css === "string" && skin.css.length <= 8000 && !/url\s*\(|@import|<\/?style|expression\s*\(|javascript:/i.test(skin.css)) {
      out.css = skin.css;
    }
    return out;
  }

  // #rrggbb + 透明度 → rgba()
  const rgba = (hex, a) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  };
  // 淺色面板（白底）時，原本寫死的淺色文字、半透明白按鈕要改成深色
  const isLight = (hex) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.55;
  };
  const font = (f) => f.split(",").map((x) => x.trim()).filter(Boolean).map((x) => (/^["']/.test(x) || /^[a-z-]+$/i.test(x) ? x : `"${x}"`)).join(", ");

  function cssFor(s) {
    const c = s.colors;
    const out = [];
    const radius = { square: 2, normal: null, round: 22 }[s.corners || "normal"];
    if (s.font) out.push(`body, button, input, select, textarea { font-family: ${font(s.font)}, system-ui, sans-serif !important; }`);

    if (WIN === "main") {
      const v = [["--bg", c.bg], ["--card", c.card], ["--text", c.text], ["--muted", c.muted], ["--border", c.border], ["--accent", c.accent]]
        .filter(([, x]) => x).map(([k, x]) => `${k}: ${x} !important;`).join(" ");
      if (v) out.push(`:root { ${v} }`);
      if (c.accent) out.push(`#translate, #pinBtn.active, #langInstall:not(.subtle) { background: ${c.accent} !important; border-color: ${c.accent} !important; color: #fff !important; }`);
      if (radius !== null) out.push(`select, input, button, textarea, #settings, #workbar, #langbar { border-radius: ${Math.min(radius, 14)}px !important; }`);
    }

    if (WIN === "dock") {
      if (c.panel) {
        // Dock 本體保留「毛玻璃透明度」設定（--glass）
        out.push(`#dock { background: color-mix(in srgb, ${c.panel} calc(var(--glass) * 100%), transparent) !important; border-color: ${rgba(c.panel, 0.6)} !important; }`);
        out.push(`#panel, .popover, #tip { background: ${rgba(c.panel, 0.97)} !important; }`);
      }
      if (c.panelText) out.push(`body, #panel, .popover, #tip, .pbtn:not(.primary):not(.danger) { color: ${c.panelText} !important; }`);
      if (c.panel && isLight(c.panel)) {
        const t = c.panelText || "#111827";
        out.push(`.r-label, .krow .k-name, .ac-title, .ac-check, .pv-close, .t-title, h2 { color: ${t} !important; }`);
        out.push(`.pbtn:not(.primary):not(.danger), .ac-input, .prof .pf-name input, .kbtn { background: rgba(0,0,0,.05) !important; border-color: rgba(0,0,0,.16) !important; color: ${t} !important; }`);
        out.push(`.prof, .ac-user, .plug { background: rgba(0,0,0,.04) !important; border-color: rgba(0,0,0,.1) !important; }`);
        out.push(`hr, .popover hr, #panel hr { border-color: rgba(0,0,0,.1) !important; } .divider { background: rgba(0,0,0,.12) !important; }`);
        // 插件的畫面是插件自己畫的（深色），外面墊一塊深色底，字才看得到
        out.push(`#pluginFrames { background: #1b1f2e; border-radius: 12px; padding: 6px; }`);
        out.push(`#panel, .popover, #tip { box-shadow: 0 16px 40px rgba(0,0,0,.18) !important; border-color: rgba(0,0,0,.1) !important; }`);
      }
      if (c.muted) out.push(`#panel p, .popover header p, .t-sub, .ac-note, .key-hint, #tip small { color: ${c.muted} !important; }`);
      if (c.accent) {
        out.push(`.pbtn.primary, .switch input:checked + span { background: ${c.accent} !important; border-color: ${c.accent} !important; }`);
        out.push(`.r-value { color: ${c.accent} !important; }`);
        out.push(`.item .ind { background: ${c.accent} !important; box-shadow: 0 0 8px ${c.accent} !important; }`);
        out.push(`#edgeHandle { background: ${c.accent} !important; box-shadow: 0 0 12px ${c.accent} !important; }`);
      }
      if (radius !== null) out.push(`#dock { border-radius: ${radius + 4}px !important; } .popover, #panel { border-radius: ${radius}px !important; } .item { border-radius: ${Math.max(4, radius - 9)}px !important; }`);
    }

    if (WIN === "overlay") {
      if (c.panel) out.push(`#toolbar, #regionbar { background: ${rgba(c.panel, 0.95)} !important; }`);
      if (c.panelText) out.push(`#toolbar, #regionbar { color: ${c.panelText} !important; }`);
      if (c.panel && isLight(c.panel)) {
        out.push(`#toolbar button:not(.primary):not(.danger), #regionbar button, #regionbar select, #regionbar input:not([type=color]) { background: rgba(0,0,0,.06) !important; border-color: rgba(0,0,0,.16) !important; color: inherit !important; }`);
        out.push(`#toolbar .sep, #regionbar .sep { background: rgba(0,0,0,.15) !important; } #regionbar .rb-num { background: rgba(0,0,0,.08) !important; }`);
        out.push(`#toolbar, #regionbar { box-shadow: 0 8px 28px rgba(0,0,0,.18) !important; border: 1px solid rgba(0,0,0,.08); }`);
      }
      if (c.accent) out.push(`#toolbar button.primary { background: ${c.accent} !important; border-color: ${c.accent} !important; } .region.selected { outline: 1.5px dashed ${c.accent} !important; }`);
      if (radius !== null) out.push(`#toolbar, #regionbar { border-radius: ${radius}px !important; } .tl { border-radius: ${Math.min(radius, 8)}px !important; }`);
      // 蓋在原文上的譯文
      if (s.tlFont) out.push(`.tl span { font-family: ${font(s.tlFont)}, system-ui, sans-serif !important; }`);
      if (s.tlWeight) out.push(`.tl span { font-weight: ${s.tlWeight} !important; }`);
      const fx = {
        none: "none",
        shadow: "0 1px 2px rgba(0,0,0,.55)",
        outline: "-1px -1px 0 rgba(0,0,0,.75), 1px -1px 0 rgba(0,0,0,.75), -1px 1px 0 rgba(0,0,0,.75), 1px 1px 0 rgba(0,0,0,.75)",
        glow: `0 0 4px ${c.accent || "#22d3ee"}, 0 0 8px ${c.accent || "#22d3ee"}`,
      }[s.tlEffect || "none"];
      if (s.tlEffect) out.push(`.tl span { text-shadow: ${fx} !important; }`);
    }

    if (s.css) out.push("/* 皮膚的進階 CSS */\n" + s.css);
    return out.join("\n");
  }

  function apply() {
    let skin = null;
    try { skin = clean(JSON.parse(localStorage.getItem("skin") || "null")); } catch (e) { skin = null; }
    let el = document.getElementById("mt-skin");
    if (!skin) { el?.remove(); return; }
    if (!el) {
      el = document.createElement("style");
      el.id = "mt-skin";
    }
    el.textContent = cssFor(skin);
    // 放在最後，蓋過原本的樣式
    (document.body || document.head || document.documentElement).appendChild(el);
  }

  addEventListener("storage", (e) => { if (e.key === "skin" || e.key === null) apply(); });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", apply);
  else apply();

  window.Skin = { apply, clean, keys: COLOR_KEYS };
})();
