// 工作區域遮罩 + 自動辨識翻譯
// 在 Tauri 裡執行時透過 window.__TAURI__ 和 Rust / 主視窗溝通；
// 直接用瀏覽器開啟 overlay.html 也能預覽（不會呼叫 Rust）。

const TAURI = window.__TAURI__;
const invoke = TAURI ? TAURI.core.invoke : async () => { throw "預覽模式：沒有 Rust 後端"; };
const emit = TAURI ? TAURI.event.emit : async () => {};

const MAX = 20;
const MIN_SIZE = 16;

const $ = (id) => document.getElementById(id);
const stage = $("stage");
const colorInp = $("color");
const opacityInp = $("opacity");
const radiusInp = $("radius");
const glassInp = $("glass");

// 新區域的預設設定（顏色、透明度、自動翻譯…）
const BASE_DEFAULTS = {
  color: "#3b82f6",
  opacity: 0.35,
  radius: 0,           // 遮罩圓角（px）
  glass: 0,            // 毛玻璃模糊程度（px），0 = 關閉
  refresh: 0,          // 0 = 關閉，-1 = 手動，其他 = 毫秒
  ocrLang: "follow",   // follow = 跟隨主視窗的來源語言
  fontSize: 16,
  tlSize: 0,           // 覆蓋原文的譯文字級（px），0 = 自動（跟原文一樣大）
  showOriginal: false,
  autoSpeak: false,    // 有新譯文時自動朗讀
  display: "inplace", // inplace = 譯文蓋在原文正上方；block = 整塊顯示在區域裡；furigana = 不翻譯，原文漢字標假名
};

// ---------- 狀態 ----------
const saved = JSON.parse(localStorage.getItem("workAreas") || "{}");
const state = {
  regions: (saved.regions ?? []).map((r) => ({ ...BASE_DEFAULTS, ...r })),
  defaults: { ...BASE_DEFAULTS, ...saved.defaults },
  pinLabels: saved.pinLabels ?? false, // false：標籤平時隱藏，滑鼠移進區域才顯示
  frame: saved.frame ?? false, // 遮罩底框（預設關閉）：用不透明的遮罩顏色畫一圈框線（透明度 0 時不畫）
  toolbarPos: saved.toolbarPos ?? null, // 工具列位置 {x, y}；null = 上方中間
  selected: null,
  nextName: saved.nextName ?? 1,
};
let mode = TAURI ? "hidden" : "edit"; // edit / locked / hidden

// 每個區域執行期的資料（不存檔）：辨識到的原文、譯文、錯誤、是否忙碌
const runtime = new Map();
const rt = (id) => {
  if (!runtime.has(id)) runtime.set(id, { text: "", lines: [], lineTrans: null, translated: "", error: "", busy: false, lastRun: 0, key: "" });
  return runtime.get(id);
};

function persist() {
  const { regions, defaults, pinLabels, frame, nextName, toolbarPos } = state;
  localStorage.setItem("workAreas", JSON.stringify({ regions, defaults, pinLabels, frame, nextName, toolbarPos }));
  emit("regions-changed", { count: regions.length });
}

const selected = () => state.regions.find((r) => r.id === state.selected);
const pad = (i) => String(i + 1).padStart(2, "0");

function hexToRgba(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

const escapeHtml = (s) =>
  s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

// ---------- 繪製 ----------
function dotClass(r) {
  const x = rt(r.id);
  if (x.busy) return "dot busy";
  if (x.error) return "dot error";
  return r.refresh !== 0 ? "dot on" : "dot";
}

// 區域一律保持使用者設定的半透明遮罩顏色（翻譯中也一樣）
function regionBg(r) {
  // 毛玻璃開啟時，遮罩顏色畫在模糊畫面的上面（.glass::after），區域本身透明
  return r.glass > 0 ? "transparent" : hexToRgba(r.color, r.opacity);
}

// ---------- 毛玻璃：區域背後畫面的小截圖，模糊後當背景 ----------
function glassView(el, r) {
  let g = el.querySelector(":scope > .glass");
  if (!(r.glass > 0)) { g?.remove(); return; }
  if (!g) {
    g = document.createElement("div");
    g.className = "glass";
    g.innerHTML = '<div class="gimg"></div>';
    el.prepend(g); // 最底層：譯文、標籤都在它上面
  }
  g.style.setProperty("--blur", r.glass + "px");
  g.style.setProperty("--tint", hexToRgba(r.color, r.opacity));
  const thumb = rt(r.id).thumb;
  g.firstChild.style.backgroundImage = thumb ? `url("${thumb}")` : "none";
}
// 底框顏色：遮罩顏色（不透明）；透明度 0 或關閉底框時不畫
function regionFrame(r) {
  return state.frame && r.opacity > 0 ? r.color : "transparent";
}

// 譯文每一行的底色 = 原文背景色 再疊上 遮罩顏色（依透明度混合），
// 這樣譯文的底色和周圍被遮罩染色的畫面一致，不會像挖了一個洞
// 對比度（WCAG）：譯文底色疊了遮罩之後，原本的文字色可能看不清楚（例如白底黑字 + 黑色遮罩）。
// 對比不足 4.5 時改用白色或黑色中對比較高的那個。
function luminance(hex) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}
function readableText(bg, fg) {
  if (contrast(bg, fg) >= 4.5) return fg;
  return contrast(bg, "#ffffff") >= contrast(bg, "#111111") ? "#ffffff" : "#111111";
}

function blendHex(base, over, a) {
  const p = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const [b, o] = [p(base), p(over)];
  return "#" + b.map((v, i) => Math.round(v * (1 - a) + o[i] * a).toString(16).padStart(2, "0")).join("");
}

// 覆蓋原文和原文注音都是一行一行蓋在原文上
const perLine = (r) => r.display === "inplace" || r.display === "furigana";

// 覆蓋原文：每一行譯文放在原文那一行的位置，用原文的背景色蓋住原文
function inplaceHtml(r) {
  const x = rt(r.id);
  let html = "";
  if (x.lineTrans) {
    x.lines.forEach((l, i) => {
      const t = x.lineTrans[i] ?? "";
      if (!t.trim()) return;
      const bg = blendHex(l.bg, r.color, r.opacity);
      const ruby = x.lineRuby ? x.lineRuby[i] : null;
      html += `<div class="tl${ruby != null ? " ruby" : ""}" style="left:calc(${l.x * 100}% - 2px);top:calc(${l.y * 100}% - 2px);` +
        `width:calc(${l.w * 100}% + 4px);height:calc(${l.h * 100}% + 4px);background:${bg};color:${readableText(bg, l.fg)}">` +
        `<span>${ruby != null ? ruby : escapeHtml(t)}</span></div>`;
    });
  }
  if (x.error) html += `<div class="tl-err">${window.Icons.svg("triangle-alert")}${escapeHtml(x.error)}</div>`;
  return html;
}

// 每行字體大小配合原文那一行的高度，太長就縮小到放得下
function fitLines(el) {
  const id = el.closest(".region")?.dataset.id;
  const r = state.regions.find((x) => String(x.id) === id);
  const fixed = r?.tlSize > 0;
  for (const box of el.querySelectorAll(".tl")) {
    const span = box.firstElementChild;
    if (fixed) {
      // 指定字級：字照指定的大小，底色框跟著字變大（至少蓋住原文那一行）
      box.classList.add("fixed");
      box.style.minWidth = box.style.width;
      box.style.minHeight = box.style.height;
      box.style.width = "auto";
      box.style.height = "auto";
      span.style.fontSize = r.tlSize + "px";
      continue;
    }
    // 原文注音：假名在字的上方，字要小一點才放得下
    let size = Math.max(9, Math.round(box.clientHeight * (box.classList.contains("ruby") ? 0.56 : 0.78)));
    span.style.fontSize = size + "px";
    while (size > 9 && span.scrollWidth > box.clientWidth - 2) {
      size -= 1;
      span.style.fontSize = size + "px";
    }
  }
}

function resultHtml(r) {
  const x = rt(r.id);
  if (r.refresh === 0 && !x.translated && !x.lineTrans && !x.error) return "";
  if (perLine(r) && (x.lineTrans || (x.error && !x.translated))) return "";
  let html = "";
  if (r.showOriginal && x.text) html += `<div class="orig">${escapeHtml(x.text)}</div>`;
  if (x.translated) html += escapeHtml(x.translated);
  else if (x.text && !x.error) html += escapeHtml(x.text);
  if (x.error) html += `<div class="err">${window.Icons.svg("triangle-alert")}${escapeHtml(x.error)}</div>`;
  if (!html && x.lastRun) html = `<div class="empty">（沒有辨識到文字）</div>`;
  return html;
}

// 只更新單一區域的結果與狀態點（自動刷新時用，不會打斷拖曳或改名）
function updateRegionView(r) {
  const el = stage.querySelector(`.region[data-id="${r.id}"]`);
  if (!el) return;
  el.querySelector(".result").innerHTML = resultHtml(r);
  const ip = el.querySelector(".inplace");
  ip.innerHTML = perLine(r) ? inplaceHtml(r) : "";
  fitLines(ip);
  el.style.background = regionBg(r);
  el.style.borderRadius = (r.radius || 0) + "px";
  glassView(el, r);
  el.style.setProperty("--frame", regionFrame(r));
  el.querySelector(".dot").className = dotClass(r);
}

// 只更新單一區域的位置與大小
function applyGeom(r) {
  const el = stage.querySelector(`.region[data-id="${r.id}"]`);
  if (!el) return;
  el.style.left = r.x + "px";
  el.style.top = r.y + "px";
  el.style.width = r.w + "px";
  el.style.height = r.h + "px";
}

function render() {
  stage.innerHTML = "";
  state.regions.forEach((r, i) => {
    const el = document.createElement("div");
    el.className = "region" + (r.id === state.selected ? " selected" : "") + (r.id === hoverId ? " hover" : "");
    el.dataset.id = r.id;
    Object.assign(el.style, {
      left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px",
      background: regionBg(r),
      borderRadius: (r.radius || 0) + "px",
    });
    el.style.setProperty("--frame", regionFrame(r));
    el.style.setProperty("--r", (r.radius || 0) + "px");
    glassView(el, r);

    const result = document.createElement("div");
    result.className = "result";
    result.style.fontSize = r.fontSize + "px";
    result.innerHTML = resultHtml(r);
    el.appendChild(result);

    const inplace = document.createElement("div");
    inplace.className = "inplace";
    inplace.innerHTML = perLine(r) ? inplaceHtml(r) : "";
    el.appendChild(inplace);

    const label = document.createElement("div");
    label.className = "label";
    label.dataset.id = r.id;
    label.innerHTML = `<span class="grip">${window.Icons.svg("grip-vertical")}</span><span class="${dotClass(r)}"></span>` +
      `<span class="num">${pad(i)}</span><span class="nm">${escapeHtml(r.name)}</span>`;
    // 鎖定模式才顯示的「解鎖」按鈕：回到編輯模式
    const unlock = document.createElement("button");
    unlock.className = "unlock";
    unlock.innerHTML = window.Icons.svg("lock-open") + "解鎖";
    unlock.addEventListener("pointerdown", (e) => e.stopPropagation());
    unlock.addEventListener("click", () => invoke("overlay_show", { edit: true }));
    label.appendChild(unlock);
    el.appendChild(label);

    // 沒有關閉按鈕：選取區域後按 Delete（或 Backspace）刪除

    for (const dir of ["nw", "n", "ne", "e", "se", "s", "sw", "w"]) {
      const h = document.createElement("div");
      h.className = "handle";
      h.dataset.dir = dir;
      el.appendChild(h);
    }
    stage.appendChild(el);
  });

  for (const ip of stage.querySelectorAll(".inplace")) fitLines(ip);

  const count = state.regions.length;
  $("count").textContent = count;
  $("count").parentElement.classList.toggle("full", count >= MAX);
  $("hint").hidden = count > 0;
  document.body.classList.toggle("pin-labels", state.pinLabels);
  $("labels").checked = state.pinLabels;
  $("frame").checked = state.frame;
  reportHit();
  syncControls();
}

// 工具列顯示「選取的區域」的設定；沒選取時顯示新區域的預設值
function syncControls() {
  const r = selected();
  const src = r ?? state.defaults;
  colorInp.value = src.color;
  opacityInp.value = Math.round(src.opacity * 100);
  $("opacityText").textContent = opacityInp.value + "%";
  radiusInp.value = src.radius || 0;
  $("radiusText").textContent = radiusInp.value;
  glassInp.value = src.glass || 0;
  $("glassText").textContent = +glassInp.value ? glassInp.value : "關";

  $("regionbar").hidden = !r;
  if (r) {
    const i = state.regions.indexOf(r);
    $("rbNum").textContent = pad(i);
    // 正在輸入時不要覆寫，以免游標跳掉
    if (document.activeElement !== $("rbNameInput")) $("rbNameInput").value = r.name;
    $("rbRefresh").value = String(r.refresh);
    $("rbLang").value = r.ocrLang;
    // 覆蓋原文看 tlSize（0 = 自動），區塊模式看 fontSize
    $("rbFont").value = String(perLine(r) ? r.tlSize || 0 : r.fontSize);
    $("rbDisplay").value = r.display;
    $("rbOriginal").checked = r.showOriginal;
    $("rbSpeak").checked = !!r.autoSpeak;
    $("rbSay").classList.toggle("on", sayingId === r.id);
  }
  placeBars();
}

// ---------- 編輯動作 ----------
function removeRegion(id) {
  state.regions = state.regions.filter((r) => r.id !== id);
  runtime.delete(id);
  if (state.selected === id) state.selected = null;
  render();
  persist();
}

// 改名：只有名稱變成輸入框，前面的編號保持不變
function rename(r, label) {
  const nm = label.querySelector(".nm");
  if (!nm) return;
  const input = document.createElement("input");
  input.className = "nm-input";
  input.value = r.name;
  input.maxLength = 40;
  const fit = () => (input.style.width = Math.max(4, [...input.value].length + 2) + "em");
  fit();
  input.addEventListener("input", fit);
  nm.replaceWith(input);
  label.classList.add("editing");
  input.focus();
  input.select();
  const finish = (ok) => {
    if (ok && input.value.trim()) r.name = input.value.trim(); // 清空 = 保留原本的名稱
    render();
    persist();
  };
  input.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") input.blur();
    if (e.key === "Escape") { input.value = r.name; input.blur(); }
  });
  input.addEventListener("blur", () => finish(true), { once: true });
  input.addEventListener("pointerdown", (e) => e.stopPropagation());
}

let toastTimer;
function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 2200);
}

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

// ---------- 滑鼠：拉出新區域 / 移動 / 縮放 ----------
// ---------- 鎖定模式：滑鼠在哪個區域、哪裡可以點，回報給 Rust ----------
let hoverId = null;
let dragging = false;

function reportHit() {
  const regions = state.regions.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }));
  let interactive = [];
  if (dragging) {
    interactive = [{ x: 0, y: 0, w: innerWidth, h: innerHeight }]; // 拖曳中整個畫面都接收滑鼠，避免拖到一半斷掉
  } else if (hoverId) {
    const lab = stage.querySelector(`.region[data-id="${hoverId}"] .label`);
    if (lab) {
      const b = lab.getBoundingClientRect();
      interactive = [{ x: b.left - 4, y: b.top - 4, w: b.width + 8, h: b.height + 8 }];
    }
  }
  const key = JSON.stringify([regions, interactive.map((r) => [r.x, r.y, r.w, r.h].map(Math.round))]);
  if (key === lastHitKey) return;
  lastHitKey = key;
  invoke("overlay_set_hit", { regions, interactive }).catch(() => { lastHitKey = ""; });
}
let lastHitKey = "";

function setHover(id) {
  if (id === hoverId) return;
  hoverId = id;
  for (const el of stage.querySelectorAll(".region")) el.classList.toggle("hover", el.dataset.id === id);
  reportHit();
}

// 鎖定模式下拖曳標籤 = 移動區域
function lockedDrag(e) {
  const regionEl = e.target.closest(".region");
  if (!regionEl || !e.target.closest(".label")) return;
  e.preventDefault();
  const r = state.regions.find((x) => x.id === regionEl.dataset.id);
  const o = { ...r }, sx = e.clientX, sy = e.clientY;
  dragging = true;
  reportHit();
  const move = (ev) => {
    r.x = clamp(o.x + ev.clientX - sx, 0, innerWidth - o.w);
    r.y = clamp(o.y + ev.clientY - sy, 0, innerHeight - o.h);
    regionEl.style.left = r.x + "px";
    regionEl.style.top = r.y + "px";
  };
  const up = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
    dragging = false;
    persist();
    render();
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", up);
}

stage.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;
  if (mode === "locked") return lockedDrag(e);
  if (mode !== "edit") return;
  const W = innerWidth, H = innerHeight;
  const regionEl = e.target.closest(".region");
  const startX = e.clientX, startY = e.clientY;
  let onMove, onUp;

  if (regionEl) {
    const r = state.regions.find((x) => x.id === regionEl.dataset.id);
    if (state.selected !== r.id) {
      state.selected = r.id;
      render();
    }
    const o = { ...r };
    const dir = e.target.classList.contains("handle") ? e.target.dataset.dir : null;

    onMove = (ev) => {
      const dx = ev.clientX - startX, dy = ev.clientY - startY;
      if (!dir) {
        r.x = clamp(o.x + dx, 0, W - o.w);
        r.y = clamp(o.y + dy, 0, H - o.h);
      } else {
        let { x, y, w, h } = o;
        if (dir.includes("e")) w = clamp(o.w + dx, MIN_SIZE, W - o.x);
        if (dir.includes("s")) h = clamp(o.h + dy, MIN_SIZE, H - o.y);
        if (dir.includes("w")) { x = clamp(o.x + dx, 0, o.x + o.w - MIN_SIZE); w = o.x + o.w - x; }
        if (dir.includes("n")) { y = clamp(o.y + dy, 0, o.y + o.h - MIN_SIZE); h = o.y + o.h - y; }
        Object.assign(r, { x, y, w, h });
      }
      applyGeom(r); // 只更新這一個區域的位置大小，不重畫全部（20 個區域拖曳時也順）
    };
    onUp = () => { persist(); reportHit(); };
  } else {
    state.selected = null;
    render();
    if (state.regions.length >= MAX) {
      toast(`最多只能有 ${MAX} 個工作區域`);
      return;
    }
    const draft = document.createElement("div");
    draft.className = "draft";
    stage.appendChild(draft);
    let rect = null;

    onMove = (ev) => {
      const x2 = clamp(ev.clientX, 0, W), y2 = clamp(ev.clientY, 0, H);
      rect = {
        x: Math.min(startX, x2), y: Math.min(startY, y2),
        w: Math.abs(x2 - startX), h: Math.abs(y2 - startY),
      };
      Object.assign(draft.style, {
        left: rect.x + "px", top: rect.y + "px", width: rect.w + "px", height: rect.h + "px",
      });
    };
    onUp = () => {
      draft.remove();
      if (!rect || rect.w < MIN_SIZE || rect.h < MIN_SIZE) return;
      const r = { ...state.defaults, id: crypto.randomUUID(), name: `區域 ${state.nextName++}`, ...rect };
      state.regions.push(r);
      state.selected = r.id;
      render();
      persist();
    };
  }

  const up = () => {
    removeEventListener("pointermove", onMove);
    removeEventListener("pointerup", up);
    onUp();
  };
  addEventListener("pointermove", onMove);
  addEventListener("pointerup", up);
});

stage.addEventListener("dblclick", (e) => {
  if (mode !== "edit") return;
  const label = document.elementFromPoint(e.clientX, e.clientY)?.closest(".label");
  const r = label && state.regions.find((x) => x.id === label.dataset.id);
  if (!r) return;
  e.stopPropagation();
  rename(r, label);
});

// ---------- 工具列：顏色、透明度 ----------
// 有選取：改那個區域；同時成為新區域的預設值
function setOnSelected(patch, rerender = true) {
  const r = selected();
  if (r) Object.assign(r, patch);
  Object.assign(state.defaults, patch);
  if (rerender) render();
  persist();
}

function applyStyle() {
  $("opacityText").textContent = opacityInp.value + "%";
  $("radiusText").textContent = radiusInp.value;
  $("glassText").textContent = +glassInp.value ? glassInp.value : "關";
  setOnSelected({ color: colorInp.value, opacity: opacityInp.value / 100, radius: +radiusInp.value, glass: +glassInp.value });
  glassTick(); // 剛開毛玻璃時馬上抓一次背後畫面
}
colorInp.addEventListener("input", applyStyle);
opacityInp.addEventListener("input", applyStyle);
radiusInp.addEventListener("input", applyStyle);
glassInp.addEventListener("input", applyStyle);

$("applyAll").addEventListener("click", () => {
  const style = { color: colorInp.value, opacity: opacityInp.value / 100, radius: +radiusInp.value, glass: +glassInp.value };
  state.regions.forEach((r) => Object.assign(r, style));
  Object.assign(state.defaults, style);
  render();
  persist();
});

$("frame").addEventListener("change", (e) => {
  state.frame = e.target.checked;
  render();
  persist();
});

$("labels").addEventListener("change", (e) => {
  state.pinLabels = e.target.checked;
  render();
  persist();
});

// 清除全部：按兩次確認（不用 confirm() 對話框）
let clearArmed = null;
$("clear").addEventListener("click", (e) => {
  const btn = e.currentTarget;
  const reset = () => {
    btn.textContent = "清除全部";
    btn.classList.remove("danger");
    clearArmed = null;
  };
  if (!clearArmed) {
    btn.textContent = "再按一次確認";
    btn.classList.add("danger");
    clearArmed = setTimeout(reset, 3000);
    return;
  }
  clearTimeout(clearArmed);
  reset();
  state.regions = [];
  runtime.clear();
  state.selected = null;
  state.nextName = 1;
  render();
  persist();
});

// ---------- 區域設定列：自動翻譯頻率、辨識語言、字級、原文 ----------
$("rbRefresh").addEventListener("change", (e) => {
  const refresh = Number(e.target.value);
  setOnSelected({ refresh }); // render() 會依新設定更新底色
  const r = selected();
  if (r && refresh !== 0) enqueue(r); // 開啟後立刻跑一次
  if (r && refresh === 0) { runtime.delete(r.id); render(); }
});
$("rbLang").addEventListener("change", (e) => {
  setOnSelected({ ocrLang: e.target.value });
  const r = selected();
  if (r) { rt(r.id).key = ""; if (r.refresh !== 0) enqueue(r); }
});
$("rbNameInput").addEventListener("input", (e) => {
  const r = selected();
  const v = e.target.value.trim();
  if (!r || !v) return;
  r.name = v;
  const nm = stage.querySelector(`.region[data-id="${r.id}"] .nm`);
  if (nm) nm.textContent = v; // 標籤即時更新
  persist();
});
$("rbNameInput").addEventListener("change", (e) => {
  const r = selected();
  if (r && !e.target.value.trim()) e.target.value = r.name; // 清空就恢復原名
});
$("rbNameInput").addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === "Escape") e.target.blur(); });
$("rbDisplay").addEventListener("change", (e) => {
  const r = selected();
  const wasFurigana = r?.display === "furigana";
  setOnSelected({ display: e.target.value });
  // 換到／換出「原文注音」：舊的結果不能用，立刻重新辨識
  if (r && (wasFurigana || r.display === "furigana")) {
    Object.assign(rt(r.id), { lineTrans: null, lineRuby: null, translated: "", key: "" });
    if (r.refresh !== 0 || rt(r.id).lastRun) enqueue(r);
    else updateRegionView(r);
  }
});
$("rbFont").addEventListener("change", (e) => {
  const v = Number(e.target.value);
  const r = state.regions.find((x) => x.id === state.selected);
  if (!r || perLine(r)) setOnSelected({ tlSize: v });
  else setOnSelected({ fontSize: v || 16 }); // 區塊模式沒有「自動」，當作 16
});
$("rbOriginal").addEventListener("change", (e) => setOnSelected({ showOriginal: e.target.checked }));
$("rbSpeak").addEventListener("change", (e) => setOnSelected({ autoSpeak: e.target.checked }, false));
$("rbSay").addEventListener("click", () => {
  const r = selected();
  if (!r) return;
  if (sayingId === r.id) return stopSaying();
  const t = rt(r.id).translated;
  if (!t) return toast("這個區域還沒有譯文");
  say(r, t);
});
$("rbRun").addEventListener("click", () => {
  const r = selected();
  if (!r) return;
  rt(r.id).key = ""; // 強制重新翻譯
  enqueue(r);
});
$("regionbar").addEventListener("pointerdown", (e) => e.stopPropagation());

// ---------- 朗讀（TTS）----------
let sayingId = null; // 正在朗讀的區域
let lastSaid = null; // 最新的譯文 { id, text }：快捷鍵「朗讀／停止」用
function stopSaying() {
  window.TTS.stop();
  sayingId = null;
  syncControls();
}
async function say(r, text) {
  sayingId = r.id;
  syncControls();
  try {
    await window.TTS.speak(text, mainSettings().target);
  } catch (err) {
    toast(String(err));
    window.ErrLog?.error(`朗讀：${err}`);
  } finally {
    if (sayingId === r.id) {
      sayingId = null;
      syncControls();
    }
  }
}

// ---------- 辨識 + 翻譯 ----------
let excludesOverlay = true; // 擷取螢幕時是否會自動略過遮罩（Windows = true）
let ocrEngines = [];

/** 主視窗的翻譯設定（兩個視窗同源，共用 localStorage） */
function mainSettings() {
  const s = JSON.parse(localStorage.getItem("settings") || "{}");
  const engine = s.engine || "google_free";
  return {
    engine,
    config: s.configs?.[engine] ?? {},
    source: s.source || "auto",
    target: s.target || "zh-TW",
    ocrEngine: s.ocrEngine || ocrEngines[0]?.id || "tesseract",
  };
}

const nextFrame = () => new Promise((res) => requestAnimationFrame(() => res()));
const sleep = (ms) => new Promise((res) => setTimeout(res, ms));

// 插件設定的翻譯風格（俚語模式、詞庫）；只有 AI 引擎會用到，其他引擎會忽略
function activeStyle() {
  try {
    const s = JSON.parse(localStorage.getItem("translateStyle") || "null");
    return s && (s.prompt || s.glossary?.length) ? { prompt: s.prompt || "", glossary: s.glossary || [] } : null;
  } catch (e) {
    return null;
  }
}

// ---------- 擷取時不要拍到自己的遮罩和譯文 ----------
let restoreCapture = null;
function hideForCapture(req) {
  const R = { l: req.x, t: req.y, r: req.x + req.w, b: req.y + req.h };
  const hits = (el) => {
    if (!el || el.hidden) return false;
    const b = el.getBoundingClientRect();
    return b.width > 0 && b.left < R.r && b.right > R.l && b.top < R.b && b.bottom > R.t;
  };
  const els = [...stage.querySelectorAll(".region"), $("toolbar"), $("regionbar"), $("workTag")].filter(hits);
  // 「工作中」邊框貼著螢幕邊緣：區域碰到邊緣時也要藏
  const nearEdge = R.l < 4 || R.t < 4 || R.r > innerWidth - 4 || R.b > innerHeight - 4;
  if (nearEdge && document.body.classList.contains("at-edge")) els.push($("workFrame"));
  for (const el of els) el.classList.add("cap-hide");
  document.body.classList.add("cap-bg");
  restoreCapture = () => {
    for (const el of els) el.classList.remove("cap-hide");
    document.body.classList.remove("cap-bg");
    restoreCapture = null;
  };
}

// 自我檢查：Windows 的「擷取時略過遮罩」在某些情況（例如滑鼠穿透改變了視窗樣式）可能沒作用。
// 在角落畫一個洋紅色小方塊，擷取看看：拍得到洋紅色 = 沒作用，之後改用「擷取前暫時隱藏」。
const exclusionOk = {}; // 模式 → true / false

function setThumb(r, thumb) {
  rt(r.id).thumb = thumb;
  const el = stage.querySelector(`.region[data-id="${r.id}"]`);
  if (el) glassView(el, r);
}

// 擷取會略過遮罩時（Windows 一般情況），每 350ms 更新一次毛玻璃背後的畫面，跟得上畫面變化；
// 否則（會拍到自己）只在辨識時順便更新（擷取當下區域是隱藏的）
let glassBusy = false;
async function glassTick() {
  if (!TAURI || glassBusy || mode === "hidden" || !excludesOverlay || exclusionOk[mode] === false) return;
  const list = state.regions.filter((r) => r.glass > 0);
  if (!list.length) return;
  glassBusy = true;
  try {
    const thumbs = await invoke("glass_capture", {
      req: { rects: list.map((r) => [r.x, r.y, r.w, r.h]), viewW: innerWidth, viewH: innerHeight },
    });
    list.forEach((r, i) => { if (thumbs[i]) setThumb(r, thumbs[i]); });
  } catch (e) { /* 這次沒抓到，下次再試 */ } finally {
    glassBusy = false;
  }
}
setInterval(glassTick, 350);
async function verifyExclusion(m) {
  if (!TAURI || !excludesOverlay || m === "hidden") return;
  const probe = document.createElement("div");
  probe.id = "probe";
  document.body.appendChild(probe);
  await nextFrame(); await nextFrame(); await sleep(80);
  try {
    const [r, g, b] = await invoke("capture_probe", {
      req: { x: 3, y: 3, w: 10, h: 10, viewW: innerWidth, viewH: innerHeight },
    });
    exclusionOk[m] = !(r > 170 && g < 100 && b > 170);
  } catch (e) {
    exclusionOk[m] = false; // 檢查失敗就保守一點，改用隱藏
  } finally {
    probe.remove();
  }
}

async function recognize(r) {
  const s = mainSettings();
  const lang = r.ocrLang === "follow" ? s.source : r.ocrLang;
  const req = {
    x: r.x, y: r.y, w: r.w, h: r.h,
    viewW: innerWidth, viewH: innerHeight,
    lang, engine: s.ocrEngine,
    glass: r.glass > 0,
  };

  // 擷取時沒辦法自動略過遮罩（Linux / macOS，或自我檢查發現 Windows 上沒作用）：
  // 擷取瞬間只把「這個區域範圍內」的遮罩內容藏起來，擷取完（ocr-captured）馬上恢復
  const needHide = !excludesOverlay || exclusionOk[mode] === false;
  if (needHide) {
    hideForCapture(req);
    await nextFrame(); await nextFrame();
    await sleep(excludesOverlay ? 70 : 120);
  }
  let out;
  try {
    out = await invoke("ocr_region", { req }); // { text, lines: [{ text, x, y, w, h, bg, fg }] }
  } finally {
    restoreCapture?.();
  }
  if (out.thumb) setThumb(r, out.thumb);
  return { text: out.text.trim(), lines: out.lines || [], lang, s };
}

async function runRegion(r) {
  const x = rt(r.id);
  try {
    const { text, lines, lang, s } = await recognize(r);
    x.error = "";
    if (!text) {
      // 偶爾一次辨識不到（例如畫面正在動畫）不要馬上清掉譯文，連續 2 次才清
      x.emptyCount = (x.emptyCount || 0) + 1;
      if ((x.lineTrans || x.translated) && x.emptyCount < 2) return;
      Object.assign(x, { text: "", lines: [], lineTrans: null, lineRuby: null, translated: "", key: "", emptyCount: 0 });
      return;
    }
    x.emptyCount = 0;
    // 原文注音：不翻譯，每一行原文標上假名（Windows 內建的日文分析器，不用網路）
    if (r.display === "furigana") {
      const fkey = ["furigana", text].join("|");
      x.text = text;
      if (fkey === x.key) {
        if (x.lineRuby && lines.length === x.lineRuby.length) x.lines = lines;
        return;
      }
      const texts = lines.length ? lines.map((l) => l.text) : [text];
      x.lineRuby = await window.JP.lineRuby(texts);
      x.lines = lines;
      x.lineTrans = lines.length ? texts : null;
      x.translated = text;
      x.key = fkey;
      return;
    }
    x.lineRuby = null;
    // 文字和翻譯設定都沒變 → 不重複翻譯（省 API 額度），但位置可能變了，要更新。
    // 比對時忽略空白差異，OCR 偶爾多一個少一個空白不會造成重新翻譯
    const style = ["openai", "gemini", "claude"].includes(s.engine) ? activeStyle() : null; // AI 引擎才套用翻譯風格
    const key = [text.replace(/\s+/g, ""), lang, s.target, s.engine, style ? JSON.stringify(style) : ""].join("|");
    x.text = text;
    if (key === x.key) {
      if (x.lineTrans && lines.length === x.lineTrans.length) x.lines = lines;
      return;
    }
    // 所有行一起翻（保留上下文），再依換行拆回每一行
    const res = await invoke("translate", {
      req: { text, source: lang, target: s.target, engine: s.engine, config: s.config, style },
    });
    const parts = res.text.split(/\r?\n/);
    x.translated = res.text;
    x.lines = lines;
    // 翻譯服務偶爾會合併或拆開行數；對不上時退回整塊顯示
    x.lineTrans = parts.length === lines.length ? parts : null;
    x.key = key;
    if (res.text.trim()) {
      lastSaid = { id: r.id, text: res.text };
      if (r.autoSpeak && mode !== "hidden") say(r, res.text); // 不等念完，繼續辨識其他區域
    }
  } catch (err) {
    x.error = String(err);
    window.ErrLog?.error(`區域 ${r.name || r.id}：${x.error}`);
    x.translated = "";
    x.lineTrans = null;
    x.lineRuby = null;
    x.key = "";
  } finally {
    x.busy = false;
    x.lastRun = Date.now();
    if (state.regions.includes(r)) updateRegionView(r);
  }
}

// 一次只跑一個區域，避免 20 個區域同時擷取造成卡頓
let queue = Promise.resolve();
function enqueue(r) {
  const x = rt(r.id);
  if (x.busy) return;
  x.busy = true;
  updateRegionView(r);
  queue = queue.then(() => (state.regions.includes(r) ? runRegion(r) : (x.busy = false)));
}

// 排程：每 200ms 檢查哪些區域到了刷新時間
setInterval(() => {
  if (mode === "hidden") return;
  const now = Date.now();
  for (const r of state.regions) {
    if (r.refresh > 0) {
      const x = rt(r.id);
      if (!x.busy && now - x.lastRun >= r.refresh) enqueue(r);
    }
  }
}, 200);

// ---------- 完成 / 隱藏 / 鍵盤 ----------
function finish() {
  state.selected = null;
  render();
  invoke("overlay_show", { edit: false }).catch(() => setMode("locked"));
}
$("done").addEventListener("click", finish);
$("hide").addEventListener("click", () => invoke("overlay_hide").catch(() => {}));
$("toolbar").addEventListener("pointerdown", (e) => e.stopPropagation());

// ---------- 工具列可以拖曳（避免擋住要框選的東西）----------
// 擺放工具列；選取區域的設定列跟在它下面（放不下就放上面）
function placeBars() {
  const tb = $("toolbar"), rb = $("regionbar");
  if (state.toolbarPos) {
    tb.style.transform = "none";
    const x = clamp(state.toolbarPos.x, 4, innerWidth - tb.offsetWidth - 4);
    const y = clamp(state.toolbarPos.y, 4, innerHeight - tb.offsetHeight - 4);
    tb.style.left = x + "px";
    tb.style.top = y + "px";
  } else {
    tb.style.left = "50%";
    tb.style.top = "14px";
    tb.style.transform = "translateX(-50%)";
  }
  if (!rb.hidden) {
    const t = tb.getBoundingClientRect();
    const rw = rb.offsetWidth, rh = rb.offsetHeight;
    let top = t.bottom + 8;
    if (top + rh > innerHeight - 4) top = t.top - 8 - rh;
    rb.style.transform = "none";
    rb.style.left = clamp(t.left + t.width / 2 - rw / 2, 4, innerWidth - rw - 4) + "px";
    rb.style.top = top + "px";
  }
}

// 按住「⠿」或工具列上沒有按鈕的地方就能拖
$("toolbar").addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || e.target.closest("button, input, select, label")) return;
  e.preventDefault();
  const tb = $("toolbar");
  const r = tb.getBoundingClientRect();
  const dx = e.clientX - r.left, dy = e.clientY - r.top;
  document.body.classList.add("tb-dragging");
  const move = (ev) => {
    state.toolbarPos = { x: ev.clientX - dx, y: ev.clientY - dy };
    placeBars();
  };
  const up = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
    document.body.classList.remove("tb-dragging");
    persist();
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", up);
});
$("tbGrip").addEventListener("dblclick", () => {
  state.toolbarPos = null;
  placeBars();
  persist();
});
addEventListener("resize", placeBars);

addEventListener("keydown", (e) => {
  if (mode !== "edit") return;
  if (e.target.tagName === "SELECT" || e.target.tagName === "INPUT") return;
  if (e.key === "Escape") return finish();

  const r = selected();
  if (!r) return;
  if (e.key === "Delete" || e.key === "Backspace") return removeRegion(r.id);

  const step = e.shiftKey ? 10 : 1;
  const moves = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] };
  if (moves[e.key]) {
    e.preventDefault();
    const [dx, dy] = moves[e.key];
    r.x = clamp(r.x + dx, 0, innerWidth - r.w);
    r.y = clamp(r.y + dy, 0, innerHeight - r.h);
    applyGeom(r);
    persist();
    reportHit();
  }
});

// ---------- 模式切換（由 Rust 的 overlay_show / overlay_hide 通知）----------
// ---------- 「工作中」邊框：Rust 偵測到滑鼠碰到螢幕邊緣時通知 ----------
let edgeTimer = null;
function edgeSettings() {
  let d = {};
  try { d = JSON.parse(localStorage.getItem("dock") || "{}"); } catch (e) { /* 設定損毀就用預設值 */ }
  return { on: d.edgeHint ?? true, color: d.edgeColor || "#facc15" };
}
function setEdge(atEdge) {
  const { on, color } = edgeSettings();
  clearTimeout(edgeTimer);
  if (atEdge && on && mode !== "hidden") {
    document.documentElement.style.setProperty("--work", color);
    const n = state.regions.length;
    const auto = state.regions.filter((r) => r.refresh !== 0).length;
    const m = mode === "edit" ? "編輯中" : "已鎖定";
    $("workTag").textContent = `Mask Translator 工作中 · ${n} 個區域（${auto} 個自動翻譯）· ${m}`;
    document.body.classList.add("at-edge");
  } else {
    // 離開邊緣後再停留一下才淡出
    edgeTimer = setTimeout(() => document.body.classList.remove("at-edge"), atEdge ? 0 : 1000);
  }
}

// 「辨識語言」選單：Windows 內建 OCR 沒安裝的語言標上（未安裝）
async function refreshLangMarks() {
  if (!TAURI) return;
  let status = [];
  try {
    if (mainSettings().ocrEngine === "windows") status = await invoke("ocr_language_status");
  } catch (e) { /* 取不到就不標示 */ }
  for (const opt of $("rbLang").options) {
    if (!opt.dataset.label) opt.dataset.label = opt.textContent;
    const st = status.find((l) => l.code === opt.value);
    // 內建 Tesseract 有的語言不用安裝
    opt.textContent = opt.dataset.label + (st && !st.installed && !st.bundled ? "（未安裝）" : "");
  }
}

function setMode(m) {
  mode = m;
  document.body.classList.toggle("edit", m === "edit");
  if (m !== "edit") state.selected = null;
  if (m === "edit") refreshLangMarks();
  // 模式改變時視窗樣式也會變（滑鼠穿透），重新檢查一次擷取是否會略過遮罩；排進佇列，不和辨識同時進行
  if (m !== "hidden") queue = queue.then(() => verifyExclusion(m));
  hoverId = null;
  render();
}

(async function init() {
  invoke("app_build").then((v) => { $("tbBuild").textContent = v; $("tbBuild").title = "目前執行的版本"; }).catch(() => {});
  $("max").textContent = MAX;
  if (TAURI) {
    TAURI.event.listen("overlay-mode", (e) => setMode(e.payload));
    TAURI.event.listen("profile-changed", () => location.reload()); // 切換設定檔
    TAURI.event.listen("overlay-hover", (e) => setHover(e.payload));
    TAURI.event.listen("overlay-edge", (e) => setEdge(e.payload));
    TAURI.event.listen("ocr-langs-changed", refreshLangMarks);
    TAURI.event.listen("tts-toggle", () => {
      if (window.TTS.speaking() || sayingId) return stopSaying();
      const r = lastSaid && state.regions.find((x) => x.id === lastSaid.id);
      if (!r) return toast("還沒有可以朗讀的譯文");
      say(r, rt(r.id).translated || lastSaid.text);
    });
    TAURI.event.listen("ocr-captured", () => restoreCapture?.());
    // 主視窗的「全部刷新」
    TAURI.event.listen("ocr-refresh-all", () => {
      for (const r of state.regions) {
        if (r.refresh !== 0) { rt(r.id).key = ""; enqueue(r); }
      }
    });
    excludesOverlay = await invoke("capture_excludes_overlay");
    ocrEngines = await invoke("list_ocr_engines");
  }
  render();
})();
