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
  const getSkin = () => window.Shared.read(SKIN_KEY, null);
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

  // ---------- 翻譯風格（同一時間只有一個插件能設定；主視窗、遮罩翻譯都會套用）----------
  const STYLE_KEY = "translateStyle";
  const getStyle = () => window.Shared.read(STYLE_KEY, null);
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
  const { esc, AI_ENGINES, styleFor, settings: mainSettings } = window.Shared;

  // 圖示：內建圖示名稱照用；其他當成 emoji 或文字，最多 2 個字。
  // 以前安裝的範例插件用 emoji，換成同一套線條圖示
  const OLD_ICONS = { "slang-core": ["💬", "message-square-quote"], skins: ["🎨", "palette"], "clipboard-translate": ["📋", "clipboard"], "overlay-toggle": ["🎯", "target"], "sticky-note": ["📝", "sticky-note"] };
  function iconOf(id, icon) {
    icon = String(icon || "puzzle");
    if (Object.hasOwn(OLD_ICONS, id) && OLD_ICONS[id][0] === icon) return OLD_ICONS[id][1];
    return window.Icons.has(icon) ? icon : [...icon].slice(0, 2).join("");
  }

  // ---------- 儲存 ----------
  // 匯入的設定檔裡的插件（untrusted）：使用者確認權限之前一律不執行
  let plugins = window.Shared.read(STORE_KEY, []).filter((p) => p && typeof p.code === "string" && /^[a-z0-9][a-z0-9-]{1,39}$/.test(p.id)).map((p) => ({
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
          engine: s.engine, config: s.config, style: styleFor(s.engine),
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
        const all = window.Shared.read("pluginData:" + p.id, {});
        return all[args[0]] ?? null;
      }
      case "storage.set": {
        const key = "pluginData:" + p.id;
        const all = window.Shared.read(key, {});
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
      row.querySelector("button").onclick = async () => {
        const res = await fetch(`examples/${ex.id}.js`).catch(() => null);
        if (!res?.ok) return window.Dock.toast("讀不到範例插件", true);
        beginInstall(await res.text());
      };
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

  // ---------- 範例插件：程式碼在 examples/<id>.js，按「安裝」時才讀 ----------
  const EXAMPLES = [
    {
      id: "slang-core", name: "翻譯品質核心", icon: "message-square-quote", color: "#a855f7",
      description: "俚語模式：情境詞庫包 + AI 潤飾提示詞，讓迷因、遊戲黑話、網路流行語翻得道地",
    },
    {
      id: "skins", name: "外觀皮膚", icon: "palette", color: "#ec4899",
      description: "一鍵換皮膚（電競霓虹、和風、極簡白、賽博龐克、深夜藍），也能自訂顏色、字型和匯入／匯出",
    },
    {
      id: "clipboard-translate", name: "剪貼簿翻譯", icon: "clipboard", color: "#0ea5e9",
      description: "打開時自動翻譯剪貼簿裡的文字，可以一鍵複製結果",
    },
    {
      id: "overlay-toggle", name: "遮罩快速切換", icon: "target", color: "#22c55e",
      description: "不開視窗：按一下就在「鎖定顯示」和「隱藏」之間切換",
    },
    {
      id: "sticky-note", name: "便利貼", icon: "sticky-note", color: "#f59e0b",
      description: "隨手記事，內容自動儲存（不需要任何權限）",
    },
  ];

  // ---------- 啟動 ----------
  for (const p of plugins) if (p.enabled) start(p);
  syncDock();
  window.PluginHost = { toggleManager, install: beginInstall, list: () => plugins.map(({ code, ...m }) => m) };
})();
