// 右側懸浮 Dock 控制台
// 直接用瀏覽器開啟 dock.html 也能預覽（不會呼叫 Rust）。

const TAURI = window.__TAURI__;
const invoke = TAURI ? TAURI.core.invoke : async () => {};
const emit = TAURI ? TAURI.event.emit : async () => {};

const $ = (id) => document.getElementById(id);
const dock = $("dock");
const itemsBox = $("items");
const tip = $("tip");
const panel = $("panel"); // Dock 設定卡片

// 浮出卡片（設定、插件管理、插件視窗）同時只開一個
const popovers = () => [...document.querySelectorAll(".popover")];
const anyPopoverOpen = () => popovers().some((p) => !p.hidden);

const BASE = 46; // 圖示基本大小（px）
const GAP = 8;

// ---------- 設定（存在本機）----------
const settings = {
  opacity: 22,     // 毛玻璃透明度 %，越大越透明
  magnify: 1.55,   // 懸停放大倍率
  autoHide: false,
  edgeHint: true,       // 工作中邊框提示
  edgeColor: "#facc15", // 邊框顏色
  ...JSON.parse(localStorage.getItem("dock") || "{}"),
};
const saveSettings = () => localStorage.setItem("dock", JSON.stringify(settings));

// ---------- 其他視窗的狀態 ----------
let overlayMode = "hidden"; // edit / locked / hidden
let regionCount = (JSON.parse(localStorage.getItem("workAreas") || "{}").regions ?? []).length;

// ---------- 圖示 ----------
const ICON = {
  translate: '<path d="M4 5h8M8 3v2M5.5 5c.8 3 3 5.5 6 7M10.5 5c-.8 3.2-3 6-6.5 8"/><path d="M13 21l4-9 4 9M14.5 18h5"/>',
  areas: '<rect x="3" y="3" width="18" height="18" rx="2" stroke-dasharray="3 2.5"/><path d="M12 8v8M8 12h8"/>',
  lock: '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
  unlock: '<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 7.5-2"/>',
  eye: '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
  eyeOff: '<path d="M3 3l18 18M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4.1M6.6 6.6C3.8 8.4 2 12 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6M9.9 9.9a3 3 0 0 0 4.2 4.2"/>',
  refresh: '<path d="M21 12a9 9 0 1 1-3-6.7L21 8"/><path d="M21 3v5h-5"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  power: '<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  keyboard: '<rect x="2" y="6" width="20" height="13" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 15h10"/>',
  puzzle: '<path d="M9 3h4v2.5a1.5 1.5 0 0 0 3 0V3h3a2 2 0 0 1 2 2v3h-2.5a1.5 1.5 0 0 0 0 3H21v3a2 2 0 0 1-2 2h-3v-2.5a1.5 1.5 0 0 0-3 0V16H9v-3H6.5a1.5 1.5 0 0 1 0-3H9z"/>',
};

// 每個按鈕：做什麼、提示文字、是否「啟用中」、徽章數字
const BASE_ITEMS = [
  { id: "translate", color: "g-blue", label: "翻譯視窗", icon: () => ICON.translate,
    run: () => invoke("main_show") },
  { id: "areas", color: "g-orange", label: "編輯工作區域", icon: () => ICON.areas,
    active: () => overlayMode === "edit", badge: () => regionCount,
    run: () => invoke("overlay_show", { edit: true }) },
  // 鎖頭是開關：未鎖定 → 鎖定；已鎖定 → 解除鎖定（回到編輯模式）
  { id: "lock", color: "g-green",
    label: () => (overlayMode === "locked" ? "解除鎖定" : "鎖定顯示"),
    hint: () => (overlayMode === "locked" ? "回到編輯模式" : "滑鼠可穿透"),
    icon: () => (overlayMode === "locked" ? ICON.lock : ICON.unlock),
    active: () => overlayMode === "locked",
    run: () => invoke("overlay_show", { edit: overlayMode === "locked" }) },
  { id: "toggle", color: "g-purple",
    label: () => (overlayMode === "hidden" ? "顯示遮罩" : "隱藏遮罩"),
    icon: () => (overlayMode === "hidden" ? ICON.eyeOff : ICON.eye),
    run: () => (overlayMode === "hidden" ? invoke("overlay_show", { edit: false }) : invoke("overlay_hide")) },
  { id: "refresh", color: "g-pink", label: "全部刷新", hint: "重新辨識翻譯", icon: () => ICON.refresh,
    run: (el) => {
      emit("ocr-refresh-all");
      el.classList.remove("spin"); void el.offsetWidth; el.classList.add("spin");
    } },
  "divider",
  { id: "plugins", color: "g-teal", label: "插件", hint: "安裝與管理", icon: () => ICON.puzzle,
    active: () => !$("pluginPanel").hidden, run: () => window.PluginHost?.toggleManager() },
  { id: "account", color: "g-amber", label: "帳戶與設定檔", hint: () => window.Account?.hint() || "", icon: () => ICON.user,
    active: () => !$("accountPanel").hidden, run: () => window.Account?.toggle() },
  { id: "keys", color: "g-indigo", label: "全域快捷鍵", hint: "自訂按鍵", icon: () => ICON.keyboard,
    active: () => !$("keysPanel").hidden, run: () => window.Keys?.toggle() },
  { id: "settings", color: "g-gray", label: "Dock 設定", icon: () => ICON.gear,
    active: () => !panel.hidden, run: () => togglePanel() },
  { id: "exit", color: "g-dark", label: () => (exitArmed ? "再按一次結束程式" : "結束程式"), icon: () => ICON.power,
    run: (el) => armExit(el) },
];

// 釘選到 Dock 的插件圖示（由 plugins.js 提供），插在「全部刷新」和分隔線之間
let pluginItems = [];
function itemsList() {
  const i = BASE_ITEMS.indexOf("divider");
  return [...BASE_ITEMS.slice(0, i), ...pluginItems, ...BASE_ITEMS.slice(i)];
}

const val = (v) => (typeof v === "function" ? v() : v);
const anim = []; // { el, cfg, scale, vel, center }

function buildItems() {
  itemsBox.innerHTML = "";
  anim.length = 0;
  for (const cfg of itemsList()) {
    if (cfg === "divider") {
      const d = document.createElement("div");
      d.className = "divider";
      itemsBox.appendChild(d);
      continue;
    }
    const el = document.createElement("div");
    el.className = `item ${cfg.color || ""}`;
    if (cfg.text !== undefined) {
      // 插件圖示：使用者自訂的文字或 emoji（用 textContent，不會被當成 HTML）
      el.innerHTML = `<span class="ptext"></span><span class="ind"></span><span class="badge"></span>`;
      el.querySelector(".ptext").textContent = cfg.text;
      if (cfg.bg) el.style.background = cfg.bg;
    } else {
      el.innerHTML = `<svg viewBox="0 0 24 24"></svg><span class="ind"></span><span class="badge"></span>`;
    }
    el.addEventListener("click", () => cfg.run(el));
    itemsBox.appendChild(el);
    anim.push({ el, cfg, scale: 1, vel: 0, center: 0 });
  }
  refreshItems();
  measureCenters();
}

// 依目前狀態更新圖示、指示條、徽章
function refreshItems() {
  for (const a of anim) {
    const { el, cfg } = a;
    if (cfg.icon) el.querySelector("svg").innerHTML = cfg.icon();
    el.classList.toggle("active", !!cfg.active?.());
    const b = el.querySelector(".badge");
    const n = cfg.badge?.() ?? 0;
    b.textContent = n;
    b.classList.toggle("show", n > 0);
  }
  if (hoverIdx >= 0) showTip(anim[hoverIdx]);
  kick(); // 狀態改變（例如鎖定、區域數量）後更新一次
}

// 每個圖示在「未放大」時的中心 y 座標（相對 Dock），放大計算以此為準，避免放大後位置跳動造成抖動
function measureCenters() {
  let y = 0;
  for (const node of itemsBox.children) {
    if (node.classList.contains("divider")) { y += 10 + GAP; continue; }
    const a = anim.find((x) => x.el === node);
    a.center = y + BASE / 2;
    y += BASE + GAP;
  }
}

// ---------- 物理放大（彈簧動畫）----------
let pointerY = null;   // 滑鼠在 Dock 範圍內時的 y（相對 Dock 未放大時的頂端）
let hoverIdx = -1;

function targetScale(a) {
  if (pointerY === null) return 1;
  const d = Math.abs(pointerY - a.center);
  const range = BASE * 2.4;
  const k = Math.exp(-((d / range) ** 2) * 2.2); // 高斯衰減：越接近滑鼠越大
  return 1 + (settings.magnify - 1) * k;
}

function frame() {
  let moving = false;
  let best = -1, bestD = Infinity;
  anim.forEach((a, i) => {
    const t = targetScale(a);
    // 彈簧：加速度 = 剛度 × 距離 − 阻尼 × 速度
    a.vel = (a.vel + (t - a.scale) * 0.22) * 0.68;
    a.scale += a.vel;
    if (Math.abs(t - a.scale) > 0.001 || Math.abs(a.vel) > 0.001) moving = true;
    else { a.scale = t; a.vel = 0; } // 已經停穩，對齊目標值
    const size = BASE * a.scale;
    a.el.style.width = a.el.style.height = size + "px";
    a.el.style.borderRadius = 13 * a.scale + "px";
    if (pointerY !== null) {
      const d = Math.abs(pointerY - a.center);
      if (d < bestD) { bestD = d; best = i; }
    }
  });

  const newHover = pointerY !== null && bestD < BASE * 0.75 && !anyPopoverOpen() ? best : -1;
  if (newHover !== hoverIdx || newHover >= 0) {
    hoverIdx = newHover;
    if (hoverIdx >= 0) showTip(anim[hoverIdx]); else tip.hidden = true;
  }
  reportHitRects();
  // 閒置時停止動畫迴圈（不再每秒 60 次重算），有滑鼠移動或狀態改變時由 kick() 重新啟動
  if (moving || pointerY !== null || performance.now() < activeUntil) requestAnimationFrame(frame);
  else running = false;
}

let running = false;
let activeUntil = 0;
/** 啟動動畫迴圈，並至少持續 ms 毫秒（讓 CSS 收合 / 展開動畫期間的可點擊範圍也會更新） */
function kick(ms = 400) {
  activeUntil = Math.max(activeUntil, performance.now() + ms);
  if (!running) {
    running = true;
    requestAnimationFrame(frame);
  }
}

function showTip(a) {
  const r = a.el.getBoundingClientRect();
  const hint = a.cfg.hint ? `<small>${val(a.cfg.hint)}</small>` : "";
  tip.textContent = val(a.cfg.label); // 插件名稱是使用者輸入的，用 textContent
  tip.insertAdjacentHTML("beforeend", hint);
  tip.hidden = false;
  tip.style.top = r.top + r.height / 2 + "px";
  tip.style.left = r.left - tip.offsetWidth - 14 + "px";
}

// 滑鼠位置 → pointerY（換算成「未放大的 Dock」座標）
addEventListener("mousemove", (e) => {
  kick();
  const r = dock.getBoundingClientRect();
  const inside = e.clientX > r.left - 30 && e.clientY > r.top - 20 && e.clientY < r.bottom + 20 && !document.body.classList.contains("hidden");
  if (!inside) { pointerY = null; return; }
  const baseHeight = itemsBox.scrollHeight;
  const itemsTop = itemsBox.getBoundingClientRect().top;
  // 放大時 Dock 會變高，按比例換算回未放大座標
  const curHeight = itemsBox.getBoundingClientRect().height;
  const unscaledH = lastBaseHeight || baseHeight;
  pointerY = ((e.clientY - itemsTop) / curHeight) * unscaledH;
  cancelHide();
});
addEventListener("mouseleave", () => { pointerY = null; scheduleHide(); kick(); });

let lastBaseHeight = 0;
function rememberBaseHeight() {
  lastBaseHeight = itemsBox.getBoundingClientRect().height;
}

// ---------- 可點擊範圍回報給 Rust（其餘透明區域讓滑鼠穿透）----------
let lastReport = "";
function reportHitRects() {
  const rects = [];
  if (document.body.classList.contains("hidden")) {
    // 收合時只有右側邊緣一條可以觸發
    const r = dock.getBoundingClientRect();
    rects.push({ x: innerWidth - 8, y: r.top - 40, w: 8, h: r.height + 80 });
  } else {
    const r = dock.getBoundingClientRect();
    const m = pointerY !== null ? 40 : 6; // 滑鼠在上面時放寬範圍，放大過程不會誤判離開
    rects.push({ x: r.left - m, y: r.top - m, w: innerWidth - r.left + m, h: r.height + m * 2 });
  }
  for (const pop of popovers()) {
    if (pop.hidden) continue;
    const p = pop.getBoundingClientRect();
    rects.push({ x: p.left - 6, y: p.top - 6, w: p.width + 12, h: p.height + 12 });
  }
  const key = JSON.stringify(rects.map((r) => [r.x, r.y, r.w, r.h].map(Math.round)));
  if (key === lastReport) return;
  lastReport = key;
  invoke("dock_set_hit_rects", { rects });
}

// ---------- 自動隱藏 ----------
let hideTimer = null;
function scheduleHide() {
  cancelHide();
  if (!settings.autoHide || anyPopoverOpen()) return;
  hideTimer = setTimeout(() => { document.body.classList.add("hidden"); kick(500); }, 700);
}
function cancelHide() {
  clearTimeout(hideTimer);
  hideTimer = null;
}
function reveal() {
  kick(500);
  cancelHide();
  document.body.classList.remove("hidden");
}

// Rust 偵測到滑鼠進入 / 離開可點擊範圍
if (TAURI) {
  TAURI.event.listen("dock-pointer", (e) => {
    if (e.payload) reveal();
    else { pointerY = null; scheduleHide(); }
    kick();
  });
  TAURI.event.listen("overlay-mode", (e) => { overlayMode = e.payload; refreshItems(); });
  TAURI.event.listen("regions-changed", (e) => { regionCount = e.payload.count; refreshItems(); });
}

// ---------- 結束程式：按兩次確認 ----------
let exitArmed = null;
function armExit(el) {
  if (exitArmed) return invoke("app_exit");
  el.classList.add("armed");
  exitArmed = setTimeout(() => { exitArmed = null; el.classList.remove("armed"); refreshItems(); }, 3000);
  refreshItems();
}

// ---------- 設定卡片 ----------
function applySettings() {
  document.documentElement.style.setProperty("--glass", (1 - settings.opacity / 100).toFixed(2));
  $("opacity").value = settings.opacity;
  $("opacityVal").textContent = settings.opacity + "%";
  $("magnify").value = settings.magnify;
  $("magnifyVal").textContent = Number(settings.magnify).toFixed(2) + "x";
  $("autoHide").checked = settings.autoHide;
  $("edgeHint").checked = settings.edgeHint;
  $("edgeColor").value = settings.edgeColor;
}

/** 打開一張浮出卡片，放在指定圖示的左邊（其他卡片會先關掉） */
function openPopover(pop, anchorId) {
  for (const p of popovers()) if (p !== pop) p.hidden = true;
  pop.hidden = false;
  placePopover(pop, anchorId);
  cancelHide();
  refreshItems();
  watchFocus();
}
function placePopover(pop, anchorId) {
  if (pop.hidden) return;
  const anchor = anim.find((a) => a.cfg.id === anchorId) || anim[0];
  const r = anchor.el.getBoundingClientRect();
  const d = dock.getBoundingClientRect();
  const top = Math.max(8, Math.min(innerHeight - pop.offsetHeight - 8, r.top + r.height / 2 - pop.offsetHeight / 2));
  pop.style.top = top + "px";
  pop.style.left = Math.max(8, d.left - pop.offsetWidth - 16) + "px";
  pop.dataset.anchor = anchorId;
  kick();
}
function closePopovers() {
  for (const p of popovers()) p.hidden = true;
  tip.hidden = true;
  scheduleHide();
  refreshItems();
}

function togglePanel(show = panel.hidden) {
  if (show) openPopover(panel, "settings");
  else closePopovers();
}

$("opacity").addEventListener("input", (e) => { settings.opacity = Number(e.target.value); applySettings(); saveSettings(); });
$("magnify").addEventListener("input", (e) => { settings.magnify = Number(e.target.value); applySettings(); saveSettings(); });
$("autoHide").addEventListener("change", (e) => { settings.autoHide = e.target.checked; saveSettings(); });
$("edgeHint").addEventListener("change", (e) => { settings.edgeHint = e.target.checked; saveSettings(); });
$("edgeColor").addEventListener("input", (e) => { settings.edgeColor = e.target.value; saveSettings(); });
addEventListener("keydown", (e) => { if (e.key === "Escape" && anyPopoverOpen()) closePopovers(); });
// 點 Dock 和卡片以外的地方關閉卡片
addEventListener("mousedown", (e) => {
  if (anyPopoverOpen() && !e.target.closest(".popover") && !dock.contains(e.target)) closePopovers();
});

// 點了 Dock 以外的地方（其他程式、桌面）→ 焦點離開 Dock → 關閉卡片。
// Dock 只收得到自己視窗裡的點擊，所以改用「焦點還在不在 Dock 裡」來判斷；
// document.hasFocus() 在焦點位於插件畫面（Dock 裡的 iframe）時也是 true。
let holdOpen = false; // 開檔案選擇視窗時暫時不要關
let focusTimer = null;
let hadFocus = false;
function watchFocus() {
  clearInterval(focusTimer);
  hadFocus = document.hasFocus();
  focusTimer = setInterval(() => {
    if (!anyPopoverOpen()) return clearInterval(focusTimer);
    const has = document.hasFocus();
    // 只有「曾經拿到焦點、後來失去」才關；從沒拿到焦點（例如 Dock 本來就不是作用中視窗）不關
    if (hadFocus && !has && !holdOpen) closePopovers();
    if (has) hadFocus = true;
  }, 400);
}

// ---------- Dock 下方的提示訊息 ----------
let toastTimer = null;
function dockToast(msg, isError = false) {
  const t = $("dockToast");
  t.textContent = msg;
  t.classList.toggle("error", isError);
  t.hidden = false;
  const d = dock.getBoundingClientRect();
  t.style.top = Math.min(innerHeight - 60, d.bottom + 10) + "px";
  t.style.right = "12px";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 3200);
}

// 給 plugins.js 使用的介面
window.Dock = {
  invoke, emit, toast: dockToast, openPopover, placePopover, closePopovers, refreshItems,
  getOverlayMode: () => overlayMode,
  setHoldOpen(v) { holdOpen = v; },
  setPluginItems(items) {
    pluginItems = items;
    buildItems();
    rememberBaseHeight();
    for (const p of popovers()) placePopover(p, p.dataset.anchor);
  },
};

// ---------- 啟動 ----------
applySettings();
buildItems();
rememberBaseHeight();
if (settings.autoHide) document.body.classList.add("hidden");
kick(600);

// ---------- 離線翻譯下載通知（工作區域觸發下載時，主視窗可能沒開）----------
(() => {
  let announced = "";
  window.__TAURI__?.event.listen("offline-progress", ({ payload: p }) => {
    if (p.phase === "download" && announced !== p.label) {
      announced = p.label;
      window.Dock.toast(`第一次使用，正在下載離線語言：${p.label}`);
    } else if (p.phase === "done") {
      announced = "";
      window.Dock.toast(`離線語言下載完成：${p.label}`);
    } else if (p.phase === "error") {
      announced = "";
      window.Dock.toast(`離線語言下載失敗：${p.label}`, true);
    }
  });
})();
