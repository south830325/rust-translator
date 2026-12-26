// Dock 插件系統
//
// 一個插件 = 一個 .js 檔，內容是呼叫一次 plugin({...})：
//
//   plugin({
//     id: "my-plugin",            // 小寫英數與 -，2~40 字
//     name: "我的插件",
//     version: "1.0.0",
//     description: "一句話說明",
//     icon: "puzzle",              // 內建圖示名稱（見 icons.js），或 emoji、1~2 個字
//     color: "#0ea5e9",           // 圖示底色
//     permissions: ["translate"], // translate / clipboard / overlay / network / style / theme
//     panel: true,                // false = 點了只執行 open()，不開視窗
//     setup(api) {},              // 載入時執行一次（可省略）
//     open(api) {},               // 點插件圖示時執行；可以在 document.body 畫自己的介面
//   });
//
// 安全設計：
// - 每個插件跑在自己的 <iframe sandbox="allow-scripts">（不同來源），碰不到 Dock 頁面、
//   Tauri 的 invoke，也讀不到其他插件或程式的 localStorage。
// - 頁面的 Content-Security-Policy 預設禁止任何網路連線；只有宣告 "network" 權限的插件可以連 https。
// - 插件只能透過 postMessage 呼叫下面 API 列出的功能，而且每次呼叫都會檢查它有沒有該權限。

(() => {
  const { invoke, emit } = window.Dock;

  const MAX_PINNED = 4;
  const STORE_KEY = "plugins";

  const PERMS = {
    translate: { label: "使用翻譯", desc: "用你在主視窗設定的翻譯引擎翻譯文字" },
    clipboard: { label: "剪貼簿", desc: "讀取和寫入剪貼簿" },
    overlay: { label: "控制遮罩", desc: "編輯、鎖定、隱藏工作區域遮罩，或全部刷新" },
    network: { label: "連上網路", desc: "可以連到外部網站（資料可能被送出去）", net: true },
    style: { label: "翻譯風格", desc: "在 AI 翻譯時附加額外指示和詞庫（例如俚語模式）；停用或移除插件時自動取消" },
    theme: { label: "外觀皮膚", desc: "改變翻譯視窗、Dock、工作區域和譯文的顏色與字型；停用或移除插件時恢復預設" },
  };

  // ---------- 外觀皮膚（同一時間只有一個插件的皮膚生效；三個視窗都會套用，見 skin.js）----------
  const SKIN_KEY = "skin";
  const getSkin = () => {
    try { return JSON.parse(localStorage.getItem(SKIN_KEY) || "null"); } catch (e) { return null; }
  };
  function setSkin(p, v) {
    const skin = window.Skin.clean(v);
    if (!skin || (!Object.keys(skin.colors).length && !skin.font && !skin.tlFont && !skin.css && !skin.tlEffect && !skin.tlWeight && !skin.corners)) {
      throw "皮膚沒有可用的設定（顏色要寫成 #rrggbb）";
    }
    localStorage.setItem(SKIN_KEY, JSON.stringify({ ...skin, owner: p.id, ownerName: p.name }));
    window.Skin.apply(); // 這個視窗（Dock）收不到自己的 storage 事件
  }
  function clearSkinOf(id) {
    if (getSkin()?.owner === id) {
      localStorage.removeItem(SKIN_KEY);
      window.Skin.apply();
    }
  }

  // 會套用翻譯風格（俚語模式等）的 AI 引擎
  const AI_ENGINES = ["openai", "gemini", "claude"];

  // ---------- 翻譯風格（同一時間只有一個插件能設定；主視窗、遮罩翻譯都會套用）----------
  const STYLE_KEY = "translateStyle";
  const getStyle = () => {
    try { return JSON.parse(localStorage.getItem(STYLE_KEY) || "null"); } catch (e) { return null; }
  };
  function setStyle(p, v) {
    if (!v || typeof v !== "object") throw "style.set 需要一個物件 { label, prompt, glossary }";
    const prompt = String(v.prompt || "").slice(0, 2000);
    const glossary = (Array.isArray(v.glossary) ? v.glossary : [])
      .filter((g) => Array.isArray(g) && g.length >= 2)
      .map(([a, b]) => [String(a).trim().slice(0, 80), String(b).trim().slice(0, 120)])
      .filter(([a, b]) => a && b)
      .slice(0, 2000);
    if (!prompt.trim() && !glossary.length) throw "指示和詞庫至少要有一個";
    localStorage.setItem(STYLE_KEY, JSON.stringify({
      owner: p.id, ownerName: p.name, icon: p.icon,
      label: String(v.label || p.name).slice(0, 40), prompt, glossary,
    }));
  }
  // 插件停用、移除時，取消它設定的風格
  function clearStyleOf(id) {
    if (getStyle()?.owner === id) localStorage.removeItem(STYLE_KEY);
  }

  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  // 圖示：內建圖示名稱照用；其他當成 emoji 或文字，最多 2 個字。
  // 以前安裝的範例插件用 emoji，換成同一套線條圖示
  const OLD_ICONS = { "slang-core": ["💬", "message-square-quote"], skins: ["🎨", "palette"], "clipboard-translate": ["📋", "clipboard"], "overlay-toggle": ["🎯", "target"], "sticky-note": ["📝", "sticky-note"] };
  function iconOf(id, icon) {
    icon = String(icon || "puzzle");
    if (Object.hasOwn(OLD_ICONS, id) && OLD_ICONS[id][0] === icon) return OLD_ICONS[id][1];
    return window.Icons.has(icon) ? icon : [...icon].slice(0, 2).join("");
  }

  // ---------- 儲存 ----------
  function load() {
    try { return JSON.parse(localStorage.getItem(STORE_KEY) || "[]"); } catch (e) { return []; }
  }
  // 匯入的設定檔裡的插件（untrusted）：使用者確認權限之前一律不執行
  let plugins = load().filter((p) => p && typeof p.code === "string" && /^[a-z0-9][a-z0-9-]{1,39}$/.test(p.id)).map((p) => ({
    ...p,
    icon: iconOf(p.id, p.icon),
    permissions: (Array.isArray(p.permissions) ? p.permissions : []).filter((k) => Object.hasOwn(PERMS, k)),
    color: /^#[0-9a-f]{6}$/i.test(p.color) ? p.color : "#0ea5e9",
    enabled: !!p.enabled && !p.untrusted,
  })); // { id, name, version, description, icon, color, permissions, panel, code, enabled, pinned }
  const save = () => localStorage.setItem(STORE_KEY, JSON.stringify(plugins));
  const find = (id) => plugins.find((p) => p.id === id);

  // ---------- 驗證插件資料 ----------
  const HEX = /^#[0-9a-f]{6}$/i;
  function validate(meta) {
    if (!meta || typeof meta !== "object") throw "插件沒有呼叫 plugin({...})";
    const id = String(meta.id || "");
    if (!/^[a-z0-9][a-z0-9-]{1,39}$/.test(id)) throw "id 只能用小寫英文、數字和 -（2~40 字）";
    const name = String(meta.name || "").trim();
    if (!name || name.length > 30) throw "name 必填，最多 30 字";
    const perms = Array.isArray(meta.permissions) ? meta.permissions.map(String) : [];
    const unknown = perms.filter((p) => !PERMS[p]);
    if (unknown.length) throw `不認識的權限：${unknown.join("、")}`;
    const icon = iconOf(id, meta.icon);
    return {
      id, name,
      version: String(meta.version || "1.0.0").slice(0, 20),
      description: String(meta.description || "").slice(0, 120),
      icon,
      color: HEX.test(meta.color || "") ? meta.color : "#0ea5e9",
      permissions: [...new Set(perms)],
      panel: meta.panel !== false,
    };
  }

  const tileBg = (color) => shade(color, -0.28);
  function shade(hex, k) {
    const n = parseInt(hex.slice(1), 16);
    const f = (v) => Math.max(0, Math.min(255, Math.round(v + (k < 0 ? v * k : (255 - v) * k))));
    return "#" + [n >> 16, (n >> 8) & 255, n & 255].map((v) => f(v).toString(16).padStart(2, "0")).join("");
  }

  // ---------- 隔離執行環境 ----------
  // 插件 iframe 裡預先載入的程式：提供 plugin() 和 api，所有 api 都轉成 postMessage 給 Dock
  const RUNTIME = `(() => {
    for (const k of ["__TAURI__", "__TAURI_INTERNALS__", "__TAURI_IPC__", "__TAURI_METADATA__"]) {
      try { delete window[k]; } catch (e) {}
      try { Object.defineProperty(window, k, { value: undefined, configurable: false, writable: false }); } catch (e) {}
    }
    let seq = 0, def = null, manualSize = false;
    const pending = new Map();
    const host = window.parent;
    const call = (method, ...args) => new Promise((resolve, reject) => {
      const id = ++seq;
      pending.set(id, { resolve, reject });
      host.postMessage({ __plugin: 1, id, method, args }, "*");
    });
    const api = Object.freeze({
      translate: (text, opts) => call("translate", String(text), opts || {}),
      notify: (text) => call("notify", String(text)),
      settings: () => call("settings"),
      theme: Object.freeze({ get: () => call("theme.get"), set: (v) => call("theme.set", v), clear: () => call("theme.clear") }),
      style: Object.freeze({ get: () => call("style.get"), set: (v) => call("style.set", v), clear: () => call("style.clear") }),
      clipboard: Object.freeze({ readText: () => call("clipboard.read"), writeText: (t) => call("clipboard.write", String(t)) }),
      overlay: Object.freeze({
        mode: () => call("overlay.mode"), edit: () => call("overlay.edit"), lock: () => call("overlay.lock"),
        hide: () => call("overlay.hide"), refreshAll: () => call("overlay.refreshAll"),
      }),
      storage: Object.freeze({ get: (k) => call("storage.get", String(k)), set: (k, v) => call("storage.set", String(k), v) }),
      ui: Object.freeze({ close: () => call("ui.close"), resize: (h) => { manualSize = true; return call("ui.resize", Number(h)); } }),
    });
    // 等頁面的 body 建好才執行插件，插件才能直接操作 document.body
    const ready = document.readyState === "loading"
      ? new Promise((r) => addEventListener("DOMContentLoaded", r, { once: true }))
      : Promise.resolve();
    const run = (fn) => ready.then(() => fn(api)).catch((e) => call("error", String((e && e.message) || e)));
    addEventListener("message", (e) => {
      if (e.source !== host) return;
      const m = e.data || {};
      if (m.__host === 1 && pending.has(m.id)) {
        const p = pending.get(m.id); pending.delete(m.id);
        "error" in m ? p.reject(new Error(m.error)) : p.resolve(m.result);
      } else if (m.__host === "open" && def && typeof def.open === "function") {
        run(def.open);
      }
    });
    addEventListener("error", (e) => call("error", String(e.message)));
    // 視窗高度自動配合內容（插件自己呼叫 api.ui.resize 後就不再自動調整）
    ready.then(() => {
      if (window.__PROBE__) return;
      let last = 0, raf = 0;
      const fit = () => {
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(() => {
          const h = Math.ceil(document.body.scrollHeight + 24); // body 上下 padding
          if (!manualSize && Math.abs(h - last) > 2) { last = h; call("ui.resize", h); }
        });
      };
      new ResizeObserver(fit).observe(document.body);
      new MutationObserver(fit).observe(document.body, { childList: true, subtree: true, characterData: true });
    });
    window.plugin = (d) => {
      if (def) return;
      def = d || {};
      host.postMessage({ __plugin: 1, register: {
        id: def.id, name: def.name, version: def.version, description: def.description,
        icon: def.icon, color: def.color, permissions: def.permissions, panel: def.panel,
      } }, "*");
      if (!window.__PROBE__ && typeof def.setup === "function") run(def.setup);
    };
  })();`;

  // 插件畫面的預設樣式（和 Dock 一致的深色風格）
  const BASE_CSS = `
    :root { color-scheme: dark; }
    html, body { margin: 0; background: transparent; color: #e8eaf2;
      font: 13px/1.5 system-ui, -apple-system, "Segoe UI", "PingFang TC", "Microsoft JhengHei", sans-serif; }
    body { padding: 12px; }
    button { font: inherit; color: #e8eaf2; background: rgba(255,255,255,.08); border: 1px solid rgba(255,255,255,.14);
      border-radius: 7px; padding: 5px 10px; cursor: pointer; }
    button:hover { background: rgba(255,255,255,.16); }
    button.primary { background: #0ea5e9; border-color: #0ea5e9; color: #fff; }
    textarea, input, select { font: inherit; color: #e8eaf2; background: rgba(0,0,0,.3);
      border: 1px solid rgba(255,255,255,.14); border-radius: 7px; padding: 6px 8px; box-sizing: border-box; outline: none; }
    textarea:focus, input:focus { border-color: #38bdf8; }
    textarea { width: 100%; resize: vertical; }
    .muted { color: #94a3b8; font-size: 12px; }
    .row { display: flex; gap: 8px; align-items: center; }
    .box { background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.08); border-radius: 8px; padding: 8px 10px; }
  `;

  function srcdoc(code, { network, probe }) {
    const csp = network
      ? "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob: https:; connect-src https:; font-src data: https:"
      : "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:";
    // 程式碼裡的 </script 會提早結束 <script>，轉成 <\/script（在 JS 字串、註解、正規式裡意思不變）
    const safe = (s) => s.replace(/<\/script/gi, "<\\/script");
    return `<!DOCTYPE html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}">` +
      `<style>${BASE_CSS}</style>` +
      (probe ? "<script>window.__PROBE__ = true;</script>" : "") +
      `<script>${safe(RUNTIME)}</script><script>${safe(code)}</script>`;
  }

  function makeFrame(code, opts) {
    const f = document.createElement("iframe");
    // 只允許執行程式；沒有 allow-same-origin，所以是完全隔離的來源
    f.setAttribute("sandbox", "allow-scripts");
    f.setAttribute("referrerpolicy", "no-referrer");
    f.srcdoc = srcdoc(code, opts);
    return f;
  }

  // ---------- 執行中的插件 ----------
  const running = new Map(); // id -> { frame, meta }
  let activeId = null;

  function start(p) {
    if (running.has(p.id)) return;
    const frame = makeFrame(p.code, { network: p.permissions.includes("network") });
    frame.className = "hidden";
    frame.dataset.id = p.id;
    const r = { frame, error: "", loaded: false, onLoad: [] };
    // 一建立就記錄「載入完成」，之後開啟時才知道能不能馬上送訊息
    frame.addEventListener("load", () => {
      r.loaded = true;
      for (const fn of r.onLoad.splice(0)) fn();
    }, { once: true });
    running.set(p.id, r);
    $("pluginFrames").appendChild(frame);
  }
  function stop(id) {
    const r = running.get(id);
    if (!r) return;
    r.frame.remove();
    running.delete(id);
    if (activeId === id) { activeId = null; $("pluginView").hidden = true; }
  }

  function openPlugin(id) {
    const p = find(id);
    if (!p || !p.enabled) return;
    start(p);
    const r = running.get(id);
    const send = () => r.frame.contentWindow?.postMessage({ __host: "open" }, "*");
    if (p.panel) {
      for (const f of $("pluginFrames").children) f.classList.toggle("hidden", f !== r.frame);
      activeId = id;
      window.Icons.put($("pvIcon"), p.icon);
      $("pvIcon").style.background = tileBg(p.color);
      $("pvName").textContent = p.name;
      window.Dock.openPopover($("pluginView"), p.pinned ? "plugin:" + id : "plugins");
    }
    // 新建立的 iframe 要等載入完成才收得到訊息
    if (r.loaded) send();
    else r.onLoad.push(send);
  }

  // ---------- 插件呼叫 API（每次都檢查權限）----------
  function activeStyle() {
    const s = getStyle();
    return s ? { prompt: s.prompt || "", glossary: s.glossary || [] } : null;
  }

  function mainSettings() {
    let s = {};
    try { s = JSON.parse(localStorage.getItem("settings") || "{}"); } catch (e) { /* 設定損毀就用預設值 */ }
    const engine = s.engine || "google_free";
    return { engine, config: s.configs?.[engine] ?? {}, source: s.source || "auto", target: s.target || "zh-TW" };
  }

  const need = (p, perm) => {
    if (!p.permissions.includes(perm)) throw `這個插件沒有「${PERMS[perm].label}」權限`;
  };

  async function handle(p, method, args) {
    switch (method) {
      case "translate": {
        need(p, "translate");
        const [text, opts] = args;
        if (!text.trim()) throw "沒有要翻譯的文字";
        if (text.length > 5000) throw "文字太長（上限 5000 字）";
        const s = mainSettings();
        const res = await invoke("translate", { req: {
          text, source: String(opts.source || s.source), target: String(opts.target || s.target),
          engine: s.engine, config: s.config, style: AI_ENGINES.includes(s.engine) ? activeStyle() : null,
        } });
        return { text: res.text, engine: res.engine, detectedSource: res.detectedSource ?? null };
      }
      case "style.get": {
        need(p, "style");
        const st = getStyle();
        // 只回傳是否由自己設定、目前的引擎；不透露別的插件的內容
        return { active: !!st, mine: st?.owner === p.id, by: st ? st.ownerName : null, aiEngine: AI_ENGINES.includes(mainSettings().engine) };
      }
      case "style.set": need(p, "style"); setStyle(p, args[0]); return null;
      case "theme.get": {
        need(p, "theme");
        const sk = getSkin();
        return { active: !!sk, mine: sk?.owner === p.id, name: sk ? sk.name : null, by: sk ? sk.ownerName : null };
      }
      case "theme.set": need(p, "theme"); setSkin(p, args[0]); return null;
      case "theme.clear": need(p, "theme"); clearSkinOf(p.id); return null;
      case "style.clear": need(p, "style"); clearStyleOf(p.id); return null;
      case "notify":
        window.Dock.toast(`${p.name}：${args[0].slice(0, 200)}`);
        return null;
      case "settings": {
        const s = mainSettings();
        return { source: s.source, target: s.target, engine: s.engine }; // 不包含 API Key
      }
      case "clipboard.read":
        need(p, "clipboard");
        return await invoke("plugin:clipboard-manager|read_text");
      case "clipboard.write":
        need(p, "clipboard");
        await invoke("plugin:clipboard-manager|write_text", { text: args[0].slice(0, 100000) });
        return null;
      case "overlay.mode": need(p, "overlay"); return window.Dock.getOverlayMode();
      case "overlay.edit": need(p, "overlay"); await invoke("overlay_show", { edit: true }); return null;
      case "overlay.lock": need(p, "overlay"); await invoke("overlay_show", { edit: false }); return null;
      case "overlay.hide": need(p, "overlay"); await invoke("overlay_hide"); return null;
      case "overlay.refreshAll": need(p, "overlay"); await emit("ocr-refresh-all"); return null;
      case "storage.get": {
        const all = JSON.parse(localStorage.getItem("pluginData:" + p.id) || "{}");
        return all[args[0]] ?? null;
      }
      case "storage.set": {
        const key = "pluginData:" + p.id;
        const all = JSON.parse(localStorage.getItem(key) || "{}");
        if (args[1] === undefined || args[1] === null) delete all[args[0]];
        else all[args[0]] = args[1];
        const json = JSON.stringify(all);
        if (json.length > 200000) throw "插件儲存空間已滿（上限約 200 KB）";
        localStorage.setItem(key, json);
        return null;
      }
      case "ui.close":
        if (activeId === p.id) window.Dock.closePopovers();
        return null;
      case "ui.resize": {
        const r = running.get(p.id);
        if (r) r.frame.style.height = Math.max(80, Math.min(560, Math.round(args[0]) || 300)) + "px";
        window.Dock.placePopover($("pluginView"), $("pluginView").dataset.anchor);
        return null;
      }
      case "error": {
        const r = running.get(p.id);
        if (r) r.error = args[0].slice(0, 200);
        window.Dock.toast(`${p.name} 發生錯誤：${args[0].slice(0, 120)}`, true);
        renderList();
        return null;
      }
      default:
        throw `不支援的功能：${method}`;
    }
  }

  // 只接受「自己建立的 iframe」送來的訊息，用 e.source 判斷是哪個插件（插件無法假冒別人）
  addEventListener("message", async (e) => {
    const m = e.data;
    if (!m || m.__plugin !== 1) return;
    if (probe && e.source === probe.frame.contentWindow) {
      if (m.register) probe.done(m.register);
      return;
    }
    const entry = [...running.entries()].find(([, r]) => r.frame.contentWindow === e.source);
    if (!entry || m.register) return;
    const p = find(entry[0]);
    if (!p || typeof m.method !== "string" || !Array.isArray(m.args)) return;
    const reply = (body) => e.source.postMessage({ __host: 1, id: m.id, ...body }, "*");
    try {
      reply({ result: await handle(p, m.method, m.args) });
    } catch (err) {
      reply({ error: String(err?.message || err) });
    }
  });

  // ---------- 安裝 ----------
  let probe = null; // 正在檢查的插件（只讀取資料，不執行 setup）

  function inspect(code) {
    return new Promise((resolve, reject) => {
      if (probe) probe.frame.remove();
      const frame = makeFrame(code, { network: false, probe: true });
      frame.style.display = "none";
      const timer = setTimeout(() => { cleanup(); reject("讀不到插件資料：程式要呼叫 plugin({...})，也請確認沒有語法錯誤"); }, 4000);
      const cleanup = () => { clearTimeout(timer); frame.remove(); probe = null; };
      probe = { frame, done: (meta) => { cleanup(); try { resolve(validate(meta)); } catch (err) { reject(err); } } };
      document.body.appendChild(frame);
    });
  }

  async function beginInstall(code) {
    code = String(code || "");
    if (!code.trim()) return window.Dock.toast("沒有程式碼", true);
    if (code.length > 300000) return window.Dock.toast("檔案太大（上限 300 KB）", true);
    let meta;
    try {
      meta = await inspect(code);
    } catch (err) {
      return window.Dock.toast(`無法安裝：${err}`, true);
    }
    if ($("pluginPanel").hidden) {
      renderList();
      renderExamples();
      window.Dock.openPopover($("pluginPanel"), "plugins");
    }
    showConfirm(meta, code);
  }

  function showConfirm(meta, code) {
    const old = find(meta.id);
    const box = $("pluginConfirm");
    const perms = meta.permissions.length
      ? `<ul>${meta.permissions.map((k) => `<li class="${PERMS[k].net ? "warn" : ""}"><b>${PERMS[k].label}</b>：${PERMS[k].desc}</li>`).join("")}</ul>`
      : `<div class="none">${window.Icons.svg("check")}不需要任何權限</div>`;
    box.innerHTML = `
      <div class="ex"><span class="plug-tile"></span>
        <div class="ex-text"><h3></h3><div></div></div></div>
      <div class="muted" style="font-size:12px;color:#94a3b8">這個插件要求：</div>
      ${perms}
      <div class="pi-row">
        <button class="pbtn primary" data-act="ok">${old ? "更新" : "安裝"}</button>
        <button class="pbtn" data-act="cancel">取消</button>
      </div>`;
    const tile = box.querySelector(".plug-tile");
    window.Icons.put(tile, meta.icon);
    tile.style.background = tileBg(meta.color);
    box.querySelector("h3").textContent = `${meta.name}  v${meta.version}`;
    box.querySelector(".ex-text div:last-child").textContent =
      (old ? `已安裝 v${old.version}，將更新。` : "") + (meta.description || "");
    box.hidden = false;
    $("pluginInstall").hidden = true;
    box.querySelector('[data-act="ok"]').onclick = () => {
      install(meta, code);
      closeConfirm();
    };
    box.querySelector('[data-act="cancel"]').onclick = closeConfirm;
    window.Dock.placePopover($("pluginPanel"), "plugins");
  }
  function closeConfirm() {
    $("pluginConfirm").hidden = true;
    $("pluginInstall").hidden = false;
    $("piPasteBox").hidden = true;
    $("piCode").value = "";
    window.Dock.placePopover($("pluginPanel"), "plugins");
  }

  function install(meta, code) {
    const old = find(meta.id);
    stop(meta.id);
    const p = { ...meta, code, enabled: old && !old.untrusted ? old.enabled : true, pinned: old ? old.pinned : false };
    plugins = old ? plugins.map((x) => (x.id === p.id ? p : x)) : [...plugins, p];
    save();
    if (!p.permissions.includes("style")) clearStyleOf(p.id); // 新版本不再要求風格權限
    if (!p.permissions.includes("theme")) clearSkinOf(p.id);
    if (p.enabled) start(p);
    syncDock();
    renderList();
    renderExamples();
    window.Dock.toast(`${old ? "已更新" : "已安裝"}「${p.name}」`);
  }

  // ---------- 管理介面 ----------
  let removeArmed = null;

  function renderList() {
    const list = $("pluginList");
    if (!plugins.length) {
      list.innerHTML = `<div class="empty">還沒有安裝插件。可以從下面的範例開始。</div>`;
      return;
    }
    const pinnedCount = plugins.filter((p) => p.pinned).length;
    list.innerHTML = "";
    for (const p of plugins) {
      const row = document.createElement("div");
      row.className = "plug" + (p.enabled ? "" : " off");
      row.innerHTML = `
        <span class="plug-tile"></span>
        <div>
          <div class="plug-name"></div>
          <div class="plug-desc"></div>
          <div class="plug-perms">${p.permissions.map((k) => `<span class="perm ${PERMS[k].net ? "net" : ""}">${PERMS[k].label}</span>`).join("")}</div>
          <div class="plug-actions">
            <button class="pbtn small primary" data-act="open" ${p.enabled ? "" : "disabled"}>${p.panel ? "開啟" : "執行"}</button>
            <button class="pbtn small" data-act="pin" ${!p.pinned && pinnedCount >= MAX_PINNED ? "disabled" : ""}>${p.pinned ? "取消釘選" : "釘到 Dock"}</button>
            <button class="pbtn small" data-act="toggle">${p.enabled ? "停用" : p.untrusted ? "檢查並啟用" : "啟用"}</button>
            <button class="pbtn small ${removeArmed === p.id ? "danger" : ""}" data-act="remove">${removeArmed === p.id ? "再按一次移除" : "移除"}</button>
          </div>
          ${running.get(p.id)?.error ? `<div class="plug-err">${window.Icons.svg("triangle-alert")}${esc(running.get(p.id).error)}</div>` : ""}
        </div>`;
      const tile = row.querySelector(".plug-tile");
      window.Icons.put(tile, p.icon);
      tile.style.background = tileBg(p.color);
      row.querySelector(".plug-name").textContent = p.name;
      row.querySelector(".plug-name").insertAdjacentHTML("beforeend", `<small>v${esc(p.version)}</small>`);
      row.querySelector(".plug-desc").textContent = p.description;
      row.addEventListener("click", (e) => {
        const act = e.target.dataset?.act;
        if (act) action(p.id, act);
      });
      list.appendChild(row);
    }
  }

  function action(id, act) {
    const p = find(id);
    if (!p) return;
    if (act === "open") return openPlugin(id);
    if (act === "pin") {
      p.pinned = !p.pinned;
    } else if (act === "toggle") {
      if (p.untrusted) return beginInstall(p.code); // 匯入的插件：先顯示權限讓使用者確認
      p.enabled = !p.enabled;
      if (p.enabled) start(p); else { stop(id); clearStyleOf(id); clearSkinOf(id); }
    } else if (act === "remove") {
      if (removeArmed !== id) {
        removeArmed = id;
        setTimeout(() => { if (removeArmed === id) { removeArmed = null; renderList(); } }, 3000);
        return renderList();
      }
      removeArmed = null;
      stop(id);
      clearStyleOf(id);
      clearSkinOf(id);
      plugins = plugins.filter((x) => x.id !== id);
      localStorage.removeItem("pluginData:" + id);
      window.Dock.toast(`已移除「${p.name}」`);
    }
    save();
    syncDock();
    renderList();
    window.Dock.placePopover($("pluginPanel"), "plugins");
  }

  // 釘選的插件出現在 Dock 上
  function syncDock() {
    window.Dock.setPluginItems(
      plugins.filter((p) => p.pinned && p.enabled).slice(0, MAX_PINNED).map((p) => ({
        id: "plugin:" + p.id,
        text: p.icon,
        bg: tileBg(p.color),
        label: p.name,
        hint: "插件",
        active: () => activeId === p.id && !$("pluginView").hidden,
        run: () => (activeId === p.id && !$("pluginView").hidden ? window.Dock.closePopovers() : openPlugin(p.id)),
      })),
    );
  }

  function renderExamples() {
    const box = $("pluginExamples");
    box.innerHTML = "";
    for (const ex of EXAMPLES) {
      const row = document.createElement("div");
      row.className = "ex";
      row.innerHTML = `<span class="plug-tile"></span><div class="ex-text"><div></div><div></div></div>
        <button class="pbtn small">${find(ex.id) ? "重新安裝" : "安裝"}</button>`;
      const tile = row.querySelector(".plug-tile");
      window.Icons.put(tile, ex.icon);
      tile.style.background = tileBg(ex.color);
      row.querySelector(".ex-text div:first-child").textContent = ex.name;
      row.querySelector(".ex-text div:last-child").textContent = ex.description;
      row.querySelector("button").onclick = () => beginInstall(ex.code);
      box.appendChild(row);
    }
  }

  function toggleManager() {
    const pop = $("pluginPanel");
    if (!pop.hidden) return window.Dock.closePopovers();
    renderList();
    renderExamples();
    window.Dock.openPopover(pop, "plugins");
  }

  // ---------- 安裝介面的按鈕 ----------
  // 開檔案選擇視窗會讓 Dock 失去焦點，期間不要自動關閉卡片
  $("piFile").onclick = () => {
    window.Dock.setHoldOpen(true);
    addEventListener("focus", () => setTimeout(() => window.Dock.setHoldOpen(false), 300), { once: true });
    $("piFileInput").click();
  };
  $("piFileInput").onchange = async (e) => {
    const file = e.target.files[0];
    e.target.value = "";
    window.Dock.setHoldOpen(false);
    if (file) beginInstall(await file.text());
  };
  $("piPaste").onclick = () => {
    $("piPasteBox").hidden = !$("piPasteBox").hidden;
    window.Dock.placePopover($("pluginPanel"), "plugins");
    if (!$("piPasteBox").hidden) $("piCode").focus();
  };
  $("piPasteGo").onclick = () => beginInstall($("piCode").value);
  $("pvClose").onclick = () => window.Dock.closePopovers();

  // ---------- 範例插件 ----------
  const EXAMPLES = [
    {
      id: "slang-core", name: "翻譯品質核心", icon: "message-square-quote", color: "#a855f7",
      description: "俚語模式：情境詞庫包 + AI 潤飾提示詞，讓迷因、遊戲黑話、網路流行語翻得道地",
      code: `// 翻譯品質核心（俚語與網路用語）
// - 情境詞庫包：勾選領域標籤（二次元/動漫、歐美遊戲圈、Reddit/推特迷因、日文網路流行語）
// - AI 潤飾提示詞：開啟「俚語模式」後，用 AI 引擎翻譯時自動在後台附加指示
// 只會把「這段文字裡真的有出現」的詞送給 AI（由主程式過濾），不會每次都塞整本詞庫。
let refreshSlang = null; // setup 裡設定，open 時呼叫

plugin({
  id: "slang-core",
  name: "翻譯品質核心",
  version: "1.0.2",
  description: "俚語模式：情境詞庫包 + AI 潤飾提示詞，讓迷因、遊戲黑話、網路流行語翻得道地",
  icon: "message-square-quote",
  color: "#a855f7",
  permissions: ["style"],

  setup(api) {
    const PACKS = [
      {
        id: "anime", name: "二次元/動漫", hint: "二次元、動漫、輕小說與宅圈用語",
        terms: {
          "推し": "本命／推（最支持的角色或偶像）",
          "推し活": "推活（應援本命的各種活動）",
          "ツンデレ": "傲嬌", "tsundere": "傲嬌",
          "ヤンデレ": "病嬌", "yandere": "病嬌",
          "クーデレ": "冷嬌",
          "萌え": "萌", "moe": "萌",
          "尊い": "太神聖了／好尊",
          "てぇてぇ": "好尊好香",
          "waifu": "老婆（最愛的女角色）",
          "husbando": "老公（最愛的男角色）",
          "isekai": "異世界轉生作品", "異世界転生": "異世界轉生",
          "senpai": "學長／學姊（前輩）",
          "notice me senpai": "學長看我一眼",
          "chuunibyou": "中二病", "中二病": "中二病",
          "神回": "神回（超精彩的一集）",
          "作画崩壊": "作畫崩壞",
          "聖地巡礼": "聖地巡禮",
          "オタク": "阿宅／宅宅", "otaku": "阿宅",
          "weeb": "哈日宅（略帶嘲諷）",
          "filler": "填充回（原作沒有的原創劇情）",
          "best girl": "我婆（本作最佳女角）",
          "plot armor": "主角光環",
          "fanservice": "福利鏡頭（賣肉）",
          "shipping": "嗑 CP", "ship them": "嗑他們這對",
          "OTP": "本命 CP",
          "canon": "官方設定（官配）",
          "light novel": "輕小說",
        },
      },
      {
        id: "gaming", name: "歐美遊戲圈", hint: "歐美遊戲社群、電競與實況的黑話",
        terms: {
          "GG": "GG（打得好／認輸）",
          "GG EZ": "GG 太簡單了（嘲諷）",
          "nerf": "削弱", "buff": "加強",
          "OP": "超強、太超過（論壇中則是「原 PO」）",
          "meta": "版本強勢套路",
          "noob": "菜鳥", "n00b": "菜鳥", "newbie": "新手",
          "carry": "帶飛（Carry）",
          "gank": "抓人（Gank）",
          "aggro": "仇恨（吸引火力）",
          "tank": "坦（坦克）",
          "DPS": "輸出",
          "kite": "風箏（邊打邊拉開距離）",
          "clutch": "關鍵時刻逆轉",
          "smurf": "開小號炸魚",
          "camping": "蹲點",
          "rage quit": "氣到直接退出",
          "grind": "肝（重複刷）",
          "farm": "刷（農）",
          "loot": "戰利品（掉寶）",
          "respawn": "重生",
          "AFK": "掛機",
          "lag": "延遲（Lag）",
          "one-shot": "一招秒殺",
          "speedrun": "速通",
          "P2W": "課金才能贏", "pay-to-win": "課金才能贏",
          "skill issue": "技術問題（就是你太菜）",
          "git gud": "練好再來",
          "cheese": "逃課打法",
          "tryhard": "認真魔人",
          "throwing": "送頭（把優勢玩掉）", "feed": "送頭",
          "backseat": "指揮大師（在旁邊亂指揮）",
        },
      },
      {
        id: "memes", name: "Reddit/推特迷因", hint: "Reddit、推特（X）上的英文迷因與網路用語",
        terms: {
          "based": "說得好、有種",
          "cringe": "尷尬到腳趾摳地",
          "cope": "嘴硬、自我安慰", "copium": "自我安慰劑",
          "seethe": "氣噗噗",
          "ratio": "回覆比原文還多讚（被打臉）",
          "no cap": "不騙你、認真的", "cap": "唬爛",
          "sus": "可疑、很怪",
          "mid": "普普通通",
          "W": "贏麻了、讚", "L": "輸了、遜",
          "lowkey": "其實有點", "highkey": "超級、明著",
          "IYKYK": "懂的都懂",
          "TL;DR": "太長不看",
          "FOMO": "錯失恐懼",
          "ELI5": "用最簡單的方式解釋",
          "main character energy": "主角氣場",
          "rent free": "在腦中揮之不去",
          "touch grass": "去外面走走（別再上網了）",
          "simp": "舔狗",
          "NPC": "路人（像 NPC 一樣）",
          "it's giving": "很有…的感覺",
          "slay": "殺瘋了、太強了",
          "stan": "死忠粉",
          "ok boomer": "好喔老人家",
          "delulu": "幻想過頭",
          "rizz": "撩人功力",
          "the ick": "突然下頭",
          "vibe check": "氣氛檢查",
          "GOAT": "史上最強（GOAT）",
          "this is fine": "沒事沒事（其實一團糟）",
          "doomscrolling": "停不下來地滑負面新聞",
          "shitpost": "廢文",
          "karma farming": "洗讚",
        },
      },
      {
        id: "jpnet", name: "日文網路流行語", hint: "日本網路（2ch、推特、實況）的流行語",
        terms: {
          "草": "笑死（網路用語「草」＝大笑；一般的「草」照常翻譯）",
          "www": "哈哈哈（笑死）",
          "ワロタ": "笑死我了", "ワロス": "笑死",
          "おつ": "辛苦了",
          "乙": "辛苦了（網路用語「乙」；乙女等一般詞不適用）",
          "リア充": "現充",
          "ぼっち": "邊緣人",
          "陰キャ": "邊緣宅（陰沉角色）", "陽キャ": "社交咖（現充）",
          "炎上": "炎上（被網友圍攻）",
          "オワコン": "過氣了、已經涼了",
          "エモい": "好有感覺（好 emo）",
          "ガチ勢": "認真派（硬派玩家）", "ガチ": "認真的、真的",
          "ヤバい": "超扯／不妙（依語氣）",
          "詰んだ": "完蛋了（GG 了）",
          "ググれカス": "自己去 Google 啦",
          "ドヤ顔": "得意臉",
          "メシウマ": "別人倒楣我超爽",
          "しか勝たん": "只有…最棒",
          "それな": "就是說啊",
          "あざす": "謝啦",
          "パリピ": "派對咖",
          "沼": "坑（入坑）",
          "ネタバレ": "劇透（爆雷）",
          "神ゲー": "神作遊戲", "クソゲー": "糞作",
          "中の人": "中之人（配音員／真人）",
          "kwsk": "詳細說說",
          "ktkr": "來了來了！",
          "wktk": "期待到心跳加速",
          "orz": "跪了（orz）",
        },
      },
    ];

    const LANG = {
      "zh-TW": "台灣繁體中文", "zh-CN": "簡體中文（中國大陸用語）", en: "英文", ja: "日文",
      ko: "韓文", fr: "法文", de: "德文", es: "西班牙文",
    };
    const DEFAULT_PROMPT =
      "請將以下內容翻譯為{目標語言}，保留網路迷因、遊戲黑話與口語語氣，不要直譯；" +
      "用該社群實際會說的講法，語氣跟原文一樣輕鬆或嗆。";

    let cfg = { on: false, tags: ["anime", "gaming", "memes", "jpnet"], custom: "", prompt: DEFAULT_PROMPT };
    let target = "zh-TW";
    let aiEngine = true;

    const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

    document.body.innerHTML = \`
      <style>
        h3 { margin: 0 0 6px; font-size: 13px; color: #c4b5fd; }
        .switch { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 8px; }
        .switch b { font-size: 14px; }
        .tog { position: relative; width: 42px; height: 24px; border-radius: 12px; background: #475569; border: none; padding: 0; cursor: pointer; flex: none; }
        .tog::after { content: ""; position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: 50%; background: #fff; transition: left .15s; }
        .tog.on { background: #a855f7; } .tog.on::after { left: 21px; }
        .tags { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-bottom: 10px; }
        .tag { display: flex; gap: 6px; align-items: center; padding: 6px 8px; border-radius: 8px; cursor: pointer;
               background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.1); font-size: 12px; }
        .tag input { margin: 0; accent-color: #a855f7; }
        .tag.on { border-color: #a855f7; background: rgba(168,85,247,.15); }
        .tag small { color: #94a3b8; margin-left: auto; }
        textarea { font-size: 12px; }
        .sec { margin-bottom: 10px; }
        .warn { color: #fbbf24; font-size: 12px; margin: 0 0 8px; }
        .ok { color: #86efac; font-size: 12px; margin: 0 0 8px; }
        details { font-size: 12px; } summary { cursor: pointer; color: #94a3b8; }
        pre { white-space: pre-wrap; margin: 6px 0 0; max-height: 140px; overflow: auto; font: 11px/1.45 ui-monospace, Consolas, monospace; }
        .linkbtn { background: none; border: none; color: #93c5fd; padding: 0; font-size: 12px; }
      </style>
      <div class="switch">
        <div><b>俚語模式</b><div class="muted">AI 翻譯時自動附加下面的指示和詞庫</div></div>
        <button id="tog" class="tog" title="開／關俚語模式"></button>
      </div>
      <p id="state" class="muted"></p>
      <div class="sec">
        <h3>情境詞庫包（領域標籤）</h3>
        <div id="tags" class="tags"></div>
      </div>
      <div class="sec">
        <h3>自訂詞庫 <span class="muted">每行一個：原文 = 譯法（會蓋過詞庫包）</span></h3>
        <textarea id="custom" rows="3" placeholder="例如：&#10;copium = 精神勝利法&#10;推し = 我推"></textarea>
      </div>
      <div class="sec">
        <h3>AI 潤飾提示詞 <button id="reset" class="linkbtn">還原預設</button></h3>
        <textarea id="prompt" rows="3"></textarea>
        <div class="muted">{目標語言} 會自動換成主視窗選的目標語言</div>
      </div>
      <details><summary>預覽會附加給 AI 的內容</summary><pre id="preview"></pre></details>
    \`;
    const $ = (id) => document.getElementById(id);

    function renderTags() {
      $("tags").innerHTML = PACKS.map((p) => \`
        <label class="tag \${cfg.tags.includes(p.id) ? "on" : ""}" title="\${esc(p.hint)}">
          <input type="checkbox" data-id="\${p.id}" \${cfg.tags.includes(p.id) ? "checked" : ""}>
          \${esc(p.name)} <small>\${Object.keys(p.terms).length}</small>
        </label>\`).join("");
    }

    function parseCustom() {
      return cfg.custom.split("\\n")
        .map((l) => l.split("="))
        .filter((p) => p.length >= 2)
        .map(([a, ...b]) => [a.trim(), b.join("=").trim()])
        .filter(([a, b]) => a && b);
    }

    // 詞庫的譯法是台灣繁中用語：目標是繁中直接用、簡中請 AI 換成大陸說法、其他語言就不附詞庫
    function build() {
      const lang = LANG[target] || target;
      const packs = PACKS.filter((p) => cfg.tags.includes(p.id));
      let prompt = (cfg.prompt.trim() || DEFAULT_PROMPT).split("{目標語言}").join(lang);
      if (packs.length) {
        prompt += \`\\n這段文字可能來自：\${packs.map((p) => p.hint).join("、")}。遇到這些圈子的用語，請用\${lang}玩家或網友實際會說的講法。\`;
      }
      const useGlossary = target === "zh-TW" || target === "zh-CN";
      if (target === "zh-CN") prompt += "\\n詞庫的譯法是台灣用語，請換成中國大陸網路上的常用說法。";
      const map = new Map();
      if (useGlossary) {
        for (const p of packs) {
          for (const [k, v] of Object.entries(p.terms)) {
            const key = k.toLowerCase();
            const old = map.get(key);
            map.set(key, old && old[1] !== v ? [old[0], \`\${old[1]}；\${v}\`] : [k, v]);
          }
        }
      }
      for (const [k, v] of parseCustom()) map.set(k.toLowerCase(), [k, v]); // 自訂優先
      return { label: "俚語模式", prompt, glossary: [...map.values()] };
    }

    function render() {
      $("tog").classList.toggle("on", cfg.on);
      const st = $("state");
      if (!cfg.on) { st.className = "muted"; st.textContent = "目前關閉：翻譯照一般方式進行。"; }
      else if (!aiEngine) { st.className = "warn"; st.textContent = "已開啟，但主視窗的翻譯引擎不是 AI 引擎（「AI 翻譯（OpenAI 相容）」或「Google Gemini」），一般引擎無法接受指示，所以不會生效。"; }
      else { st.className = "ok"; st.textContent = "已開啟：AI 翻譯時會自動附加指示，詞庫只會送出這段文字裡有出現的詞。"; }
      const s = build();
      const n = s.glossary.length;
      $("preview").textContent = \`【指示】\\n\${s.prompt}\\n\\n【詞庫】共 \${n} 個詞\${n ? "，例如：\\n" + s.glossary.slice(0, 8).map(([a, b]) => \`- \${a} → \${b}\`).join("\\n") : (target === "zh-TW" || target === "zh-CN" ? "" : "（目標語言不是中文，只附加指示）")}\`;
    }

    let timer = 0;
    async function apply() {
      clearTimeout(timer);
      await api.storage.set("cfg", cfg);
      if (cfg.on) await api.style.set(build());
      else await api.style.clear();
    }
    const applySoon = () => { render(); clearTimeout(timer); timer = setTimeout(apply, 400); };

    async function refresh() {
      const s = await api.settings();
      target = s.target;
      aiEngine = (await api.style.get()).aiEngine; // 主程式判斷（OpenAI 相容、Gemini…）
      render();
      if (cfg.on) await api.style.set(build()); // 目標語言可能改了
    }

    $("tog").onclick = async () => {
      cfg.on = !cfg.on;
      render();
      await apply();
      api.notify(cfg.on ? "俚語模式已開啟" : "俚語模式已關閉");
    };
    $("tags").onchange = (e) => {
      const id = e.target.dataset.id;
      if (!id) return;
      cfg.tags = e.target.checked ? [...new Set([...cfg.tags, id])] : cfg.tags.filter((t) => t !== id);
      renderTags();
      applySoon();
    };
    $("custom").oninput = (e) => { cfg.custom = e.target.value; applySoon(); };
    $("prompt").oninput = (e) => { cfg.prompt = e.target.value; applySoon(); };
    $("reset").onclick = () => { cfg.prompt = DEFAULT_PROMPT; $("prompt").value = cfg.prompt; applySoon(); };

    refreshSlang = refresh;
    (async () => {
      const saved = await api.storage.get("cfg");
      if (saved) cfg = { ...cfg, ...saved };
      renderTags();
      $("custom").value = cfg.custom;
      $("prompt").value = cfg.prompt;
      await refresh();
    })();
  },

  // 每次打開時重新讀主視窗設定（目標語言、引擎可能改了）
  open() {
    if (refreshSlang) refreshSlang();
  },
});`,
    },
    {
      id: "skins", name: "外觀皮膚", icon: "palette", color: "#ec4899",
      description: "一鍵換皮膚（電競霓虹、和風、極簡白、賽博龐克、深夜藍），也能自訂顏色、字型和匯入／匯出",
      code: `// 外觀皮膚：一鍵換皮膚、自訂顏色與字型、匯入／匯出（分享給朋友）
// 皮膚會套用到翻譯視窗、Dock 和卡片、工作區域工具列、蓋在原文上的譯文。
// 停用或移除這個插件，就恢復預設外觀。
let skinsRefresh = null;

plugin({
  id: "skins",
  name: "外觀皮膚",
  version: "1.0.1",
  description: "一鍵換皮膚（電競霓虹、和風、極簡白、賽博龐克、深夜藍），也能自訂顏色、字型和匯入／匯出",
  icon: "palette",
  color: "#ec4899",
  permissions: ["theme", "clipboard"],

  setup(api) {
    const PRESETS = [
      { id: "default", name: "預設", desc: "原本的樣子", swatch: ["#2563eb", "#f6f7f9", "#161a2e"] },
      {
        id: "neon", name: "電競霓虹", desc: "深色 + 螢光綠，譯文發光",
        skin: {
          colors: { accent: "#22ff88", bg: "#0b0f14", card: "#121821", text: "#e6fff2", muted: "#7fa39a", border: "#1f3b33", panel: "#08120d", panelText: "#d1fae5" },
          font: "Segoe UI, Microsoft JhengHei", tlWeight: "700", tlEffect: "glow", corners: "square",
        },
      },
      {
        id: "wafuu", name: "和風", desc: "米色和紙 + 朱紅，明朝體",
        skin: {
          colors: { accent: "#c0392b", bg: "#f5efe3", card: "#fbf7ef", text: "#3b2f2a", muted: "#8a7b6b", border: "#e0d4bf", panel: "#3b2f2a", panelText: "#f5efe3" },
          font: "Yu Mincho, Noto Serif TC, PMingLiU, serif", tlFont: "Yu Mincho, Noto Serif TC, PMingLiU, serif", tlWeight: "600", tlEffect: "none", corners: "square",
        },
      },
      {
        id: "minimal", name: "極簡白", desc: "全白、黑色重點，乾淨",
        skin: {
          colors: { accent: "#111111", bg: "#ffffff", card: "#ffffff", text: "#111111", muted: "#6b7280", border: "#e5e7eb", panel: "#ffffff", panelText: "#111111" },
          tlWeight: "500", tlEffect: "none", corners: "normal",
        },
      },
      {
        id: "cyber", name: "賽博龐克", desc: "黑 + 螢光黃與青，粗體描邊",
        skin: {
          colors: { accent: "#fcee0a", bg: "#0d0d12", card: "#16161f", text: "#f5f5f5", muted: "#8b8ba3", border: "#2c2c3d", panel: "#111118", panelText: "#00f0ff" },
          font: "Consolas, Segoe UI, Microsoft JhengHei", tlWeight: "800", tlEffect: "outline", corners: "square",
        },
      },
      {
        id: "midnight", name: "深夜藍", desc: "深藍、柔和，晚上不刺眼",
        skin: {
          colors: { accent: "#60a5fa", bg: "#0f172a", card: "#1e293b", text: "#e2e8f0", muted: "#94a3b8", border: "#334155", panel: "#0f172a", panelText: "#e2e8f0" },
          tlWeight: "500", tlEffect: "shadow", corners: "round",
        },
      },
    ];
    const LABELS = { accent: "重點色", bg: "視窗背景", card: "卡片", text: "文字", muted: "次要文字", border: "邊框", panel: "Dock／工具列", panelText: "Dock 文字" };
    const DEFAULT_COLORS = { accent: "#2563eb", bg: "#f6f7f9", card: "#ffffff", text: "#1f2328", muted: "#6b7280", border: "#d9dde3", panel: "#161a2e", panelText: "#e8eaf2" };

    let cfg = { active: "default", custom: null };
    const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
    const swatch = (p) => p.swatch || [p.skin.colors.accent, p.skin.colors.bg, p.skin.colors.panel];

    document.body.innerHTML = \`
      <style>
        h3 { margin: 12px 0 6px; font-size: 13px; color: #f9a8d4; }
        .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
        .sk { padding: 7px 8px; border-radius: 9px; cursor: pointer; background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.1); }
        .sk:hover { background: rgba(255,255,255,.1); }
        .sk.on { border-color: #ec4899; background: rgba(236,72,153,.15); }
        .sk b { font-size: 12.5px; display: block; }
        .sk small { color: #94a3b8; font-size: 10.5px; display: block; margin-top: 2px; line-height: 1.3; }
        .dots { display: flex; gap: 3px; margin-top: 5px; }
        .dots i { width: 14px; height: 14px; border-radius: 50%; border: 1px solid rgba(255,255,255,.25); }
        .colors { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 10px; }
        .colors label { display: flex; align-items: center; justify-content: space-between; font-size: 12px; color: #cbd5e1; }
        .colors input { width: 30px; height: 22px; padding: 0; border: 1px solid rgba(255,255,255,.2); border-radius: 5px; background: none; cursor: pointer; }
        .row { display: flex; gap: 6px; align-items: center; margin-top: 6px; font-size: 12px; color: #cbd5e1; }
        .row select { flex: 1; font-size: 12px; padding: 3px 6px; }
        .btns { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; }
        textarea { font: 11px/1.4 ui-monospace, Consolas, monospace; margin-top: 6px; }
        #msg { font-size: 11.5px; margin-top: 6px; min-height: 15px; }
        #msg.ok { color: #86efac; } #msg.err { color: #fca5a5; }
      </style>
      <h3 style="margin-top:0">皮膚</h3>
      <div id="grid" class="grid"></div>

      <h3>自訂</h3>
      <div id="colors" class="colors"></div>
      <div class="row">譯文效果
        <select id="tlEffect"><option value="none">無</option><option value="shadow">陰影</option><option value="outline">描邊</option><option value="glow">發光</option></select>
        粗細
        <select id="tlWeight"><option value="400">一般</option><option value="500">中等</option><option value="700">粗</option><option value="800">特粗</option></select>
      </div>
      <div class="row">圓角
        <select id="corners"><option value="square">方</option><option value="normal">一般</option><option value="round">圓</option></select>
      </div>
      <div class="btns"><button id="applyCustom" class="primary">套用自訂</button></div>

      <h3>分享</h3>
      <div class="btns">
        <button id="export">匯出目前皮膚</button>
        <button id="import">匯入…</button>
      </div>
      <textarea id="json" rows="4" placeholder="匯出：皮膚的內容會顯示在這裡並複製到剪貼簿&#10;匯入：把朋友給的皮膚內容貼在這裡，再按「匯入…」"></textarea>
      <div id="msg"></div>
    \`;
    const $ = (id) => document.getElementById(id);
    const msg = (t, kind = "") => { $("msg").textContent = t; $("msg").className = kind; };

    function renderGrid() {
      const list = [...PRESETS, ...(cfg.custom ? [{ id: "custom", name: cfg.custom.name || "自訂", desc: "你自己調的", skin: cfg.custom }] : [])];
      $("grid").innerHTML = list.map((p) => \`
        <div class="sk \${cfg.active === p.id ? "on" : ""}" data-id="\${p.id}">
          <b>\${esc(p.name)}</b><small>\${esc(p.desc)}</small>
          <div class="dots">\${swatch(p).map((c) => \`<i style="background:\${c}"></i>\`).join("")}</div>
        </div>\`).join("");
    }

    // 自訂區塊顯示目前皮膚的值（從預設皮膚開始調也可以）
    function fillCustom(skin) {
      const colors = { ...DEFAULT_COLORS, ...(skin?.colors || {}) };
      $("colors").innerHTML = Object.entries(LABELS).map(([k, label]) =>
        \`<label>\${label}<input type="color" data-k="\${k}" value="\${colors[k]}"></label>\`).join("");
      $("tlEffect").value = skin?.tlEffect || "none";
      $("tlWeight").value = skin?.tlWeight || "500";
      $("corners").value = skin?.corners || "normal";
    }
    function customFromForm() {
      const colors = {};
      for (const i of $("colors").querySelectorAll("input")) colors[i.dataset.k] = i.value;
      return { name: "自訂", colors, tlEffect: $("tlEffect").value, tlWeight: $("tlWeight").value, corners: $("corners").value };
    }
    const currentSkin = () => cfg.active === "custom" ? cfg.custom : PRESETS.find((p) => p.id === cfg.active)?.skin || null;

    async function use(id, skin) {
      try {
        if (id === "default") await api.theme.clear();
        else await api.theme.set({ name: skin.name || PRESETS.find((p) => p.id === id)?.name, ...skin });
        cfg.active = id;
        await api.storage.set("cfg", cfg);
        renderGrid();
        fillCustom(currentSkin());
        msg(id === "default" ? "已恢復預設外觀" : \`已套用「\${skin.name || PRESETS.find((p) => p.id === id).name}」\`, "ok");
      } catch (e) {
        msg(String(e), "err");
      }
    }

    $("grid").onclick = (e) => {
      const card = e.target.closest(".sk");
      if (!card) return;
      const id = card.dataset.id;
      use(id, id === "custom" ? cfg.custom : PRESETS.find((p) => p.id === id).skin);
    };
    $("applyCustom").onclick = () => {
      cfg.custom = customFromForm();
      use("custom", cfg.custom);
    };

    // 匯出：皮膚的 JSON（不含任何個人資料）
    $("export").onclick = async () => {
      const skin = currentSkin();
      if (!skin) return msg("目前是預設外觀，沒有東西可以匯出", "err");
      const name = cfg.active === "custom" ? (cfg.custom.name || "自訂") : PRESETS.find((p) => p.id === cfg.active).name;
      const text = JSON.stringify({ app: "mask-translator", kind: "skin", version: 1, ...skin, name });
      $("json").value = text;
      try { await api.clipboard.writeText(text); msg("已複製到剪貼簿，傳給朋友貼到「匯入」就能用", "ok"); }
      catch (e) { msg("請手動複製上面的內容", "ok"); }
    };
    // 匯入：貼上的 JSON → 存成「自訂」並套用
    $("import").onclick = async () => {
      let text = $("json").value.trim();
      if (!text) {
        try { text = (await api.clipboard.readText()).trim(); } catch (e) { /* 沒權限就算了 */ }
      }
      if (!text) return msg("先把皮膚內容貼到上面的框框", "err");
      let j;
      try { j = JSON.parse(text); } catch (e) { return msg("內容不是正確的皮膚格式", "err"); }
      if (j.app !== "mask-translator" || j.kind !== "skin") return msg("這不是 Mask Translator 的皮膚", "err");
      const skin = { ...j };
      delete skin.app; delete skin.kind; delete skin.version;
      skin.name = String(skin.name || "匯入的皮膚").slice(0, 30);
      cfg.custom = skin;
      await use("custom", skin);
    };

    skinsRefresh = async () => {
      // 皮膚可能被別的插件換掉了
      const st = await api.theme.get();
      if (st.active && !st.mine && cfg.active !== "default") msg(\`目前用的是「\${st.by}」插件的皮膚\`);
    };

    (async () => {
      const saved = await api.storage.get("cfg");
      if (saved) cfg = { ...cfg, ...saved };
      renderGrid();
      fillCustom(currentSkin());
      // 重新啟用插件、切換設定檔後：把選好的皮膚套回去（除非別的插件的皮膚正在用）
      if (cfg.active !== "default" && currentSkin()) {
        const st = await api.theme.get();
        if (!st.active || st.mine) await api.theme.set({ name: currentSkin().name || PRESETS.find((p) => p.id === cfg.active)?.name, ...currentSkin() }).catch(() => {});
      }
      await skinsRefresh();
    })();
  },

  open() {
    if (skinsRefresh) skinsRefresh();
  },
});`,
    },
    {
      id: "clipboard-translate", name: "剪貼簿翻譯", icon: "clipboard", color: "#0ea5e9",
      description: "打開時自動翻譯剪貼簿裡的文字，可以一鍵複製結果",
      code: `plugin({
  id: "clipboard-translate",
  name: "剪貼簿翻譯",
  version: "1.0.1",
  description: "打開時自動翻譯剪貼簿裡的文字，可以一鍵複製結果",
  icon: "clipboard",
  color: "#0ea5e9",
  permissions: ["translate", "clipboard"],

  setup() {
    document.body.innerHTML = \`
      <div class="muted">原文（可以直接修改）</div>
      <textarea id="src" rows="4" placeholder="複製一段文字後再打開這個插件"></textarea>
      <div class="row" style="margin:8px 0">
        <button id="read">讀取剪貼簿</button>
        <button id="go" class="primary">翻譯</button>
      </div>
      <div class="muted">譯文</div>
      <div id="out" class="box" style="min-height:60px;white-space:pre-wrap"></div>
      <div class="row" style="margin-top:8px">
        <button id="copy">複製譯文</button>
        <span id="msg" class="muted"></span>
      </div>\`;
  },

  async open(api) {
    const $ = (id) => document.getElementById(id);
    const msg = (t) => ($("msg").textContent = t);
    const read = async () => {
      try { $("src").value = await api.clipboard.readText(); }
      catch (e) { msg("讀不到剪貼簿：" + e.message); }
    };
    const go = async () => {
      if (!$("src").value.trim()) return msg("沒有文字");
      msg("翻譯中…");
      try {
        const r = await api.translate($("src").value);
        $("out").textContent = r.text;
        msg("完成 · " + r.engine);
      } catch (e) { msg(e.message); }
    };
    $("read").onclick = read;
    $("go").onclick = go;
    $("copy").onclick = async () => {
      try { await api.clipboard.writeText($("out").textContent); msg("已複製"); }
      catch (e) { msg(e.message); }
    };
    await read();
    if ($("src").value.trim()) await go();
  },
});`,
    },
    {
      id: "overlay-toggle", name: "遮罩快速切換", icon: "target", color: "#22c55e",
      description: "不開視窗：按一下就在「鎖定顯示」和「隱藏」之間切換",
      code: `plugin({
  id: "overlay-toggle",
  name: "遮罩快速切換",
  version: "1.0.1",
  description: "不開視窗：按一下就在「鎖定顯示」和「隱藏」之間切換",
  icon: "target",
  color: "#22c55e",
  permissions: ["overlay"],
  panel: false,

  async open(api) {
    if ((await api.overlay.mode()) === "hidden") {
      await api.overlay.lock();
      await api.notify("遮罩已顯示並鎖定");
    } else {
      await api.overlay.hide();
      await api.notify("遮罩已隱藏");
    }
  },
});`,
    },
    {
      id: "sticky-note", name: "便利貼", icon: "sticky-note", color: "#f59e0b",
      description: "隨手記事，內容自動儲存（不需要任何權限）",
      code: `plugin({
  id: "sticky-note",
  name: "便利貼",
  version: "1.0.1",
  description: "隨手記事，內容自動儲存（不需要任何權限）",
  icon: "sticky-note",
  color: "#f59e0b",
  permissions: [],

  async setup(api) {
    document.body.innerHTML = \`
      <textarea id="note" rows="10" placeholder="寫點什麼…"></textarea>
      <div id="saved" class="muted" style="margin-top:6px">&nbsp;</div>\`;
    const note = document.getElementById("note");
    note.value = (await api.storage.get("text")) || "";
    let t;
    note.oninput = () => {
      clearTimeout(t);
      t = setTimeout(async () => {
        await api.storage.set("text", note.value);
        document.getElementById("saved").textContent = "已儲存 " + new Date().toLocaleTimeString();
      }, 400);
    };
  },

  open() {
    document.getElementById("note").focus();
  },
});`,
    },
  ];

  // ---------- 啟動 ----------
  for (const p of plugins) if (p.enabled) start(p);
  syncDock();
  window.PluginHost = { toggleManager, install: beginInstall, list: () => plugins.map(({ code, ...m }) => m) };
})();
