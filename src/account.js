// ---------- 帳戶與設定檔（Dock 的「帳戶與設定檔」卡片）----------
// 設定檔：每組各自保存下面 PROFILE_KEYS 的 localStorage 內容；切換時存起目前的、載入目標的，然後所有視窗重新載入。
// API 金鑰（settings.configs）所有設定檔共用，不跟著切換。
// 雲端同步：登入 Google / Microsoft 後，把全部設定檔存到自己雲端硬碟的 App 專用資料夾（account.rs）。
//           勾選「一起同步 API 金鑰」時，金鑰用同步密碼加密（PBKDF2 + AES-GCM）後才上傳。
(() => {
  const { invoke, emit } = window.Dock;
  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  // ---------- 設定檔 ----------
  const PROFILE_KEYS = ["settings", "workAreas", "shortcuts", "dock", "translateStyle", "plugins", "skin"];
  const isProfileKey = (k) => PROFILE_KEYS.includes(k) || k.startsWith("pluginData:");
  const newId = () => "p" + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);

  function loadProfiles() {
    let p = null;
    try { p = JSON.parse(localStorage.getItem("profiles") || "null"); } catch (e) { /* 損毀就重建 */ }
    if (!p || !Array.isArray(p.list) || !p.list.length) p = { active: "default", list: [{ id: "default", name: "預設", data: null }] };
    if (!p.list.some((x) => x.id === p.active)) p.active = p.list[0].id;
    return p;
  }
  let profiles = loadProfiles();
  const saveProfiles = () => localStorage.setItem("profiles", JSON.stringify(profiles));
  saveProfiles();
  const activeProfile = () => profiles.list.find((x) => x.id === profiles.active);

  // 目前的設定（不含 API 金鑰）
  function snapshot() {
    const data = {};
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (isProfileKey(k)) data[k] = localStorage.getItem(k);
    }
    if (data.settings) {
      try {
        const s = JSON.parse(data.settings);
        delete s.configs;
        data.settings = JSON.stringify(s);
      } catch (e) { /* 照原樣保存 */ }
    }
    return data;
  }
  // 把設定檔寫回 localStorage（API 金鑰保留目前的）
  function restore(data) {
    let configs = {};
    try { configs = JSON.parse(localStorage.getItem("settings") || "{}").configs || {}; } catch (e) { /* 沒有金鑰 */ }
    const remove = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (isProfileKey(k)) remove.push(k);
    }
    remove.forEach((k) => localStorage.removeItem(k));
    for (const [k, v] of Object.entries(data || {})) if (isProfileKey(k) && typeof v === "string") localStorage.setItem(k, v);
    let s = {};
    try { s = JSON.parse(localStorage.getItem("settings") || "{}"); } catch (e) { /* 用空白設定 */ }
    s.configs = configs;
    localStorage.setItem("settings", JSON.stringify(s));
  }

  // 切換後所有視窗重新載入（先隱藏遮罩，避免畫面和設定不一致）
  async function reloadAll(notice) {
    localStorage.setItem("profileNotice", notice);
    await invoke("overlay_hide").catch(() => {});
    await emit("profile-changed");
    location.reload();
  }

  async function switchTo(id) {
    if (id === profiles.active) return;
    const target = profiles.list.find((x) => x.id === id);
    if (!target) return;
    activeProfile().data = snapshot();
    restore(target.data);
    target.data = null; // 使用中的設定檔，內容就在 localStorage 裡
    profiles.active = id;
    saveProfiles();
    await reloadAll(`已切換到設定檔「${target.name}」`);
  }

  function addCopy() {
    if (profiles.list.length >= 20) return window.Dock.toast("最多 20 組設定檔", true);
    let n = profiles.list.length + 1;
    while (profiles.list.some((x) => x.name === `設定檔 ${n}`)) n++;
    profiles.list.push({ id: newId(), name: `設定檔 ${n}`, data: snapshot() });
    saveProfiles();
    renderProfiles();
    window.Dock.toast(`已建立「設定檔 ${n}」（複製目前的設定），點一下就能切換`);
  }

  let renaming = null;
  let delArmed = null;
  function renderProfiles() {
    $("profList").innerHTML = profiles.list.map((p) => {
      const active = p.id === profiles.active;
      const name = renaming === p.id
        ? `<input value="${esc(p.name)}" maxlength="24" data-rename="${p.id}">`
        : esc(p.name);
      return `<div class="prof ${active ? "active" : ""}" data-id="${p.id}" title="${active ? "使用中" : "點一下切換到這組設定"}">
        <span class="pf-name">${name}</span>
        ${active ? '<span class="pf-tag">使用中</span>' : '<button data-act="use">切換</button>'}
        <button data-act="rename" title="重新命名">✎</button>
        ${active ? "" : `<button class="del ${delArmed === p.id ? "armed" : ""}" data-act="del" title="刪除">${delArmed === p.id ? "確定刪除" : "✕"}</button>`}
      </div>`;
    }).join("");
    const input = $("profList").querySelector("input[data-rename]");
    if (input) { input.focus(); input.select(); }
    window.Dock.placePopover($("accountPanel"), "account");
  }
  function finishRename(input, commit) {
    if (renaming === null) return; // Enter 之後的 focusout
    const p = profiles.list.find((x) => x.id === input.dataset.rename);
    const name = input.value.trim().slice(0, 24);
    if (commit && p && name) { p.name = name; saveProfiles(); }
    renaming = null;
    renderProfiles();
  }

  $("profList").addEventListener("click", (e) => {
    const row = e.target.closest(".prof");
    if (!row || e.target.closest("input")) return;
    const id = row.dataset.id;
    const act = e.target.closest("button")?.dataset.act || "use";
    if (act === "use") return switchTo(id);
    if (act === "rename") { renaming = id; return renderProfiles(); }
    if (act === "del") {
      if (delArmed !== id) {
        delArmed = id;
        setTimeout(() => { if (delArmed === id) { delArmed = null; renderProfiles(); } }, 3000);
        return renderProfiles();
      }
      delArmed = null;
      profiles.list = profiles.list.filter((x) => x.id !== id);
      saveProfiles();
      renderProfiles();
    }
  });
  $("profList").addEventListener("keydown", (e) => {
    if (!e.target.dataset.rename) return;
    if (e.key === "Enter") finishRename(e.target, true);
    if (e.key === "Escape") { e.stopPropagation(); finishRename(e.target, false); }
  });
  $("profList").addEventListener("focusout", (e) => { if (e.target.dataset.rename) finishRename(e.target, true); });
  $("profNew").onclick = addCopy;

  // 匯出／匯入（單一設定檔，不含 API 金鑰）
  $("profExport").onclick = () => {
    const p = activeProfile();
    const blob = new Blob([JSON.stringify({ app: "mask-translator", kind: "profile", version: 1, name: p.name, data: snapshot() }, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `Mask Translator 設定檔 - ${p.name.replace(/[\\/:*?"<>|]/g, "")}.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 5000);
  };
  // 別人的設定檔可能帶插件：先停用並標記，使用者在插件管理確認權限後才會執行
  function holdPlugins(data) {
    let list = [];
    try { list = JSON.parse(data.plugins || "[]"); } catch (e) { /* 損毀就當作沒有 */ }
    if (!Array.isArray(list)) list = [];
    list = list.filter((p) => p && typeof p === "object").map((p) => ({ ...p, enabled: false, untrusted: true }));
    data.plugins = JSON.stringify(list);
    return list.length;
  }
  $("profImport").onclick = () => {
    window.Dock.setHoldOpen(true);
    addEventListener("focus", () => setTimeout(() => window.Dock.setHoldOpen(false), 300), { once: true });
    $("profImportInput").click();
  };
  $("profImportInput").onchange = async (e) => {
    const file = e.target.files[0];
    e.target.value = "";
    window.Dock.setHoldOpen(false);
    if (!file) return;
    try {
      const j = JSON.parse(await file.text());
      if (j.app !== "mask-translator" || j.kind !== "profile" || typeof j.data !== "object") throw 0;
      const data = Object.fromEntries(Object.entries(j.data).filter(([k, v]) => isProfileKey(k) && typeof v === "string"));
      if (profiles.list.length >= 20) throw "最多 20 組設定檔";
      const held = holdPlugins(data);
      profiles.list.push({ id: newId(), name: String(j.name || "匯入的設定檔").slice(0, 24), data });
      saveProfiles();
      renderProfiles();
      window.Dock.toast(`已匯入「${j.name}」，點一下就能切換${held ? `。裡面的 ${held} 個插件先停用，要到「插件」確認權限後才會執行` : ""}`);
    } catch (err) {
      window.Dock.toast(typeof err === "string" ? err : "這不是 Mask Translator 的設定檔", true);
    }
  };

  // ---------- 帳戶 ----------
  let providers = [];
  let account = null; // { provider, email, name }
  try { account = JSON.parse(localStorage.getItem("account") || "null"); } catch (e) { account = null; }
  let busy = "";
  const PROVIDER_STYLE = { google: { icon: "G", bg: "#ea4335" }, microsoft: { icon: "M", bg: "#2563eb" } };

  const clients = () => {
    let c = {};
    try { c = JSON.parse(localStorage.getItem("accountClients") || "{}"); } catch (e) { /* 空白 */ }
    return c;
  };
  const customFor = (id) => {
    const c = clients();
    return id === "google"
      ? { clientId: c.googleId || null, clientSecret: c.googleSecret || null }
      : { clientId: c.microsoftId || null, clientSecret: null };
  };
  const configured = (p) => p.builtin || !!customFor(p.id).clientId;

  function renderAccount() {
    const box = $("acBox");
    if (account) {
      const st = PROVIDER_STYLE[account.provider] || { icon: "?", bg: "#64748b" };
      const initial = [...(account.name || account.email || "?")][0].toUpperCase();
      box.innerHTML = `<div class="ac-user">
          <div class="ac-avatar" style="background:${st.bg}">${esc(initial)}</div>
          <div class="u-text">${esc(account.name || account.email)}<small>${esc(account.email)} · ${account.provider === "google" ? "Google" : "Microsoft"}</small></div>
          <button id="acLogout" class="pbtn small">登出</button>
        </div>`;
      $("acLogout").onclick = logout;
    } else {
      box.innerHTML = `<div class="ac-login">${providers.map((p) => `
          <button class="pbtn" data-login="${p.id}" ${configured(p) && !busy ? "" : "disabled"}>
            <b style="color:${PROVIDER_STYLE[p.id].bg}">${PROVIDER_STYLE[p.id].icon}</b> 用 ${p.name} 帳戶登入</button>`).join("")}
        </div>
        <p class="ac-note ${busy ? "" : ""}" id="acMsg">${busy || (providers.some(configured)
          ? "登入後可以把設定同步到你自己的雲端硬碟（Google 雲端硬碟 / OneDrive 的 App 專用資料夾）。"
          : "尚未設定用戶端 ID：依 README「帳戶與雲端同步」申請後，填到下方「進階」。設定檔不用登入也能使用。")}</p>`;
      for (const b of box.querySelectorAll("[data-login]")) b.onclick = () => login(b.dataset.login);
    }
    $("syncBox").hidden = !account;
    $("syncPass").hidden = !$("syncKeys").checked;
    window.Dock.placePopover($("accountPanel"), "account");
    window.Dock.refreshItems();
  }

  async function login(id) {
    busy = "請在開啟的瀏覽器完成登入（5 分鐘內）…";
    renderAccount();
    window.Dock.setHoldOpen(true); // 瀏覽器搶走焦點時不要關卡片
    try {
      account = await invoke("account_login", { provider: id, custom: customFor(id) });
      localStorage.setItem("account", JSON.stringify(account));
      window.Dock.toast(`已登入：${account.email}`);
    } catch (err) {
      busy = "";
      renderAccount();
      $("acMsg").textContent = String(err);
      $("acMsg").classList.add("error");
      return;
    } finally {
      window.Dock.setHoldOpen(false);
    }
    busy = "";
    renderAccount();
  }

  async function logout() {
    try { await invoke("account_logout", { provider: account.provider }); } catch (e) { /* 照樣登出 */ }
    account = null;
    localStorage.removeItem("account");
    renderAccount();
    window.Dock.toast("已登出");
  }

  // ---------- 加密（同步密碼）----------
  const enc = new TextEncoder();
  const b64 = (buf) => btoa(String.fromCharCode(...new Uint8Array(buf)));
  const unb64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
  async function keyFrom(pass, salt) {
    const base = await crypto.subtle.importKey("raw", enc.encode(pass), "PBKDF2", false, ["deriveKey"]);
    return crypto.subtle.deriveKey({ name: "PBKDF2", salt, iterations: 210000, hash: "SHA-256" }, base,
      { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  }
  async function encrypt(obj, pass) {
    const salt = crypto.getRandomValues(new Uint8Array(16));
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, await keyFrom(pass, salt), enc.encode(JSON.stringify(obj)));
    return { alg: "PBKDF2-SHA256-210000/AES-256-GCM", salt: b64(salt), iv: b64(iv), data: b64(data) };
  }
  async function decrypt(box, pass) {
    try {
      const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: unb64(box.iv) }, await keyFrom(pass, unb64(box.salt)), unb64(box.data));
      return JSON.parse(new TextDecoder().decode(plain));
    } catch (e) {
      throw "同步密碼不對，API 金鑰沒有下載（其他設定已下載）";
    }
  }

  // ---------- 雲端同步 ----------
  function syncMsg(msg, kind = "") {
    $("syncMsg").textContent = msg;
    $("syncMsg").className = "ac-note " + kind;
  }
  const currentConfigs = () => {
    try { return JSON.parse(localStorage.getItem("settings") || "{}").configs || {}; } catch (e) { return {}; }
  };

  // 金鑰在認證管理員裡：上傳前才取出來（馬上用同步密碼加密）
  async function configsWithKeys() {
    const configs = currentConfigs();
    const keys = await invoke("secrets_export");
    for (const [id, k] of Object.entries(keys)) configs[id] = { ...configs[id], ...k };
    for (const c of Object.values(configs)) delete c.saved;
    return configs;
  }

  async function upload() {
    const withKeys = $("syncKeys").checked;
    const pass = $("syncPass").value;
    if (withKeys && pass.length < 6) return syncMsg("同步密碼至少 6 個字", "error");
    syncMsg("上傳中…");
    try {
      activeProfile().data = snapshot();
      const bundle = {
        app: "mask-translator", kind: "sync", version: 1, updatedAt: new Date().toISOString(),
        active: profiles.active,
        profiles: profiles.list.map((p) => ({ id: p.id, name: p.name, data: p.data })),
        keys: withKeys ? await encrypt(await configsWithKeys(), pass) : null,
      };
      activeProfile().data = null;
      await invoke("cloud_upload", { provider: account.provider, custom: customFor(account.provider), data: JSON.stringify(bundle) });
      localStorage.setItem("lastSync", bundle.updatedAt);
      syncMsg(`已上傳 ${profiles.list.length} 組設定檔${withKeys ? "和加密的 API 金鑰" : ""}（${new Date().toLocaleString()}）`, "ok");
    } catch (err) {
      activeProfile().data = null;
      syncMsg(String(err), "error");
    }
  }

  let downArmed = false;
  async function download() {
    if (!downArmed) {
      downArmed = true;
      $("syncDown").textContent = "確定覆蓋本機？";
      $("syncDown").classList.add("danger");
      setTimeout(() => { downArmed = false; $("syncDown").textContent = "從雲端下載"; $("syncDown").classList.remove("danger"); }, 3000);
      return;
    }
    downArmed = false;
    $("syncDown").textContent = "從雲端下載";
    $("syncDown").classList.remove("danger");
    syncMsg("下載中…");
    try {
      const text = await invoke("cloud_download", { provider: account.provider, custom: customFor(account.provider) });
      if (!text) return syncMsg("雲端還沒有資料：先在一台電腦按「上傳到雲端」", "error");
      const b = JSON.parse(text);
      if (b.app !== "mask-translator" || b.kind !== "sync" || !Array.isArray(b.profiles)) throw "雲端的資料格式不對";
      // 先留一份本機備份
      activeProfile().data = snapshot();
      localStorage.setItem("profilesBackup", JSON.stringify(profiles));
      let keyMsg = "";
      if (b.keys) {
        const pass = $("syncPass").value;
        if (!pass) keyMsg = "（雲端有加密的 API 金鑰：勾選「一起同步 API 金鑰」並輸入同步密碼，再下載一次）";
        else {
          const configs = await decrypt(b.keys, pass).catch((e) => { keyMsg = "（" + e + "）"; return null; });
          if (configs) {
            const s = JSON.parse(localStorage.getItem("settings") || "{}");
            // 以雲端的為準；雲端沒有的引擎保留本機的
            const mine = s.configs || {};
            for (const [id, c] of Object.entries(configs)) {
              const saved = (mine[id]?.saved || []).filter((k) => !c[k]);
              mine[id] = saved.length ? { ...c, saved } : c;
            }
            s.configs = mine; // 主視窗重新載入時會把金鑰搬進認證管理員
            localStorage.setItem("settings", JSON.stringify(s));
          }
        }
      }
      profiles = {
        active: b.profiles.some((p) => p.id === b.active) ? b.active : b.profiles[0].id,
        list: b.profiles.slice(0, 20).map((p) => ({ id: String(p.id), name: String(p.name).slice(0, 24), data: p.data || {} })),
      };
      const act = activeProfile();
      restore(act.data);
      act.data = null;
      saveProfiles();
      localStorage.setItem("lastSync", b.updatedAt);
      await reloadAll(`已從雲端下載 ${profiles.list.length} 組設定檔${keyMsg}`);
    } catch (err) {
      activeProfile().data = null;
      syncMsg(String(err), "error");
    }
  }

  $("syncUp").onclick = upload;
  $("syncDown").onclick = download;
  $("syncKeys").onchange = () => { $("syncPass").hidden = !$("syncKeys").checked; window.Dock.placePopover($("accountPanel"), "account"); };

  // 進階：自訂用戶端 ID
  const CID = { cidGoogle: "googleId", csGoogle: "googleSecret", cidMicrosoft: "microsoftId" };
  for (const [el, key] of Object.entries(CID)) {
    $(el).value = clients()[key] || "";
    $(el).addEventListener("input", (e) => {
      const c = clients();
      c[key] = e.target.value.trim();
      localStorage.setItem("accountClients", JSON.stringify(c));
      if (!account) renderAccount();
    });
  }

  function toggle() {
    const pop = $("accountPanel");
    if (!pop.hidden) return window.Dock.closePopovers();
    renaming = null;
    renderProfiles();
    renderAccount();
    const last = localStorage.getItem("lastSync");
    if (account && !$("syncMsg").textContent && last) syncMsg(`上次同步：${new Date(last).toLocaleString()}`);
    window.Dock.openPopover(pop, "account");
  }

  // 切換設定檔後的提示（重新載入前存的）
  const notice = localStorage.getItem("profileNotice");
  if (notice) {
    localStorage.removeItem("profileNotice");
    setTimeout(() => window.Dock.toast(notice), 400);
  }

  window.Account = {
    toggle,
    hint: () => `${activeProfile()?.name || ""}${account ? " · " + account.email : ""}`,
  };

  (async () => {
    try { providers = await invoke("account_providers"); } catch (e) { providers = []; }
    // 認證管理員裡的登入資料不見了（例如被手動刪除）→ 顯示為未登入
    if (account) {
      const s = await invoke("account_status", { provider: account.provider }).catch(() => null);
      if (!s) { account = null; localStorage.removeItem("account"); }
    }
    window.Dock.refreshItems();
  })();
})();
