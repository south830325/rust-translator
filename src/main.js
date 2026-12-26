// withGlobalTauri: true 讓我們不用打包工具就能用 window.__TAURI__
const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);
const input = $("input");
const output = $("output");
const source = $("source");
const target = $("target");
const engineSel = $("engine");
const settings = $("settings");
const settingsBtn = $("settingsBtn");
const fieldsBox = $("fields");
const statusEl = $("status"); // 不叫 status：避免和瀏覽器內建的 window.status 同名
const btn = $("translate");

let engines = []; // 由 Rust 的 list_engines 提供

// ---------- 設定存取（每個引擎各自一份設定，只存在本機）----------
const store = JSON.parse(localStorage.getItem("settings") || "{}");
store.configs ??= {};

function save() {
  store.engine = engineSel.value;
  store.source = source.value;
  store.target = target.value;
  store.ocrEngine = $("ocrEngine").value || store.ocrEngine;
  localStorage.setItem("settings", JSON.stringify(store));
}

function currentEngine() {
  return engines.find((e) => e.id === engineSel.value);
}

function configOf(id) {
  return (store.configs[id] ??= {});
}

// ---------- 依引擎產生設定欄位 ----------
function renderSettings() {
  const eng = currentEngine();
  if (!eng) return;
  $("engineNote").textContent = eng.note;
  fieldsBox.innerHTML = "";

  if (eng.id === "offline") return renderOffline();
  if (eng.fields.length === 0) {
    fieldsBox.innerHTML = `<div class="no-fields">這個引擎不需要任何設定，可以直接使用。</div>`;
    return;
  }

  const cfg = configOf(eng.id);
  for (const f of eng.fields) {
    const label = document.createElement("label");
    label.innerHTML = `<span>${f.label}${f.required ? ' <span class="req">*</span>' : ""}</span>`;
    if (f.secret) {
      label.appendChild(secretField(eng.id, f, cfg));
      fieldsBox.appendChild(label);
      continue;
    }
    const inp = document.createElement("input");
    inp.type = "text";
    inp.placeholder = f.placeholder;
    inp.value = cfg[f.key] ?? "";
    inp.autocomplete = "off";
    inp.spellcheck = false;
    inp.addEventListener("input", () => {
      cfg[f.key] = inp.value;
      save();
    });
    label.appendChild(inp);
    fieldsBox.appendChild(label);
  }
}

// ---------- 金鑰：存在 Windows 認證管理員（Rust：secrets.rs），localStorage 只記「有存」----------
// cfg.saved = ["apiKey", …]；認證管理員不能用時才退回存在 cfg[key]
const hasValue = (cfg, key) => !!(cfg[key] ?? "").trim() || !!cfg.saved?.includes(key);
let secretQueue = Promise.resolve(); // 依序寫入；翻譯前會等它寫完
function putSecret(engine, key, value) {
  secretQueue = secretQueue.then(async () => {
    const cfg = configOf(engine);
    const rest = (cfg.saved ?? []).filter((k) => k !== key);
    try {
      await invoke("secret_set", { engine, field: key, value });
      delete cfg[key];
      cfg.saved = value.trim() ? [...rest, key] : rest;
    } catch (err) {
      cfg[key] = value;
      cfg.saved = rest;
      window.ErrLog?.warn(`金鑰改存在本機設定：${err}`);
    }
    if (!cfg.saved.length) delete cfg.saved;
    save();
  });
  return secretQueue;
}
function secretField(engine, f, cfg) {
  const row = document.createElement("div");
  row.className = "key-row";
  const inp = document.createElement("input");
  inp.type = "password";
  inp.autocomplete = "off";
  inp.spellcheck = false;
  const clear = document.createElement("button");
  clear.type = "button";
  clear.textContent = "清除";
  const show = () => {
    const kept = !!cfg.saved?.includes(f.key);
    inp.placeholder = kept ? "已安全儲存，輸入新的會取代" : f.placeholder;
    clear.hidden = !kept;
  };
  inp.value = cfg[f.key] ?? "";
  inp.addEventListener("change", async () => {
    if (!inp.value.trim() && cfg.saved?.includes(f.key)) return; // 沒輸入新的：保留原本的
    await putSecret(engine, f.key, inp.value);
    if (cfg.saved?.includes(f.key)) inp.value = "";
    show();
  });
  clear.addEventListener("click", async () => {
    await putSecret(engine, f.key, "");
    inp.value = "";
    show();
  });
  show();
  row.append(inp, clear);
  return row;
}
// 舊版存在 localStorage 的金鑰（或從雲端下載回來的）搬到認證管理員
async function migrateSecrets() {
  for (const e of engines) {
    for (const f of e.fields.filter((x) => x.secret)) {
      const v = store.configs[e.id]?.[f.key];
      if (v?.trim()) await putSecret(e.id, f.key, v);
    }
  }
}

// ---------- 離線翻譯：需要的模型、已下載的語言、下載進度 ----------
const mb = (b) => (b / 1048576).toFixed(b < 10485760 ? 1 : 0) + " MB";
async function renderOffline() {
  fieldsBox.innerHTML = `<div class="offline">
      <div id="offPlan" class="off-plan">讀取中…</div>
      <div id="offUpdate"></div>
      <div class="off-title">已下載</div>
      <div id="offList" class="off-list"></div>
    </div>`;
  refreshOfflinePlan();
  const list = await invoke("offline_list").catch(() => []);
  const box = $("offList");
  if (!box) return;
  if (!list.length) {
    box.innerHTML = `<div class="muted">還沒有下載任何語言</div>`;
    return;
  }
  checkOfflineUpdate();
  const total = list.reduce((s, m) => s + m.bytes, 0);
  box.innerHTML = list.map((m) => `<div class="off-row"><span>${m.label}</span><span class="muted">${mb(m.bytes)}</span>
      <button class="off-del" data-key="${m.key}" title="刪除（之後用到會再下載）">刪除</button></div>`).join("")
    + `<div class="off-row total"><span>合計</span><span>${mb(total)}</span><span></span></div>`;
  for (const b of box.querySelectorAll(".off-del")) {
    b.onclick = async () => {
      if (b.dataset.armed !== "1") { b.dataset.armed = "1"; b.textContent = "確定？"; return; }
      await invoke("offline_delete", { key: b.dataset.key }).catch((e) => setStatus(String(e), true));
      renderOffline();
    };
  }
}
// 已下載的模型有新版時，顯示「更新」（不會自動下載）
async function checkOfflineUpdate() {
  const bytes = await invoke("offline_updates").catch(() => 0); // 沒有網路就不顯示
  const box = $("offUpdate");
  if (!box || !bytes) return;
  box.innerHTML = `<div class="off-update"><span>離線語言有新版（${mb(bytes)}）</span><button>更新</button></div>`;
  box.querySelector("button").onclick = async (e) => {
    e.target.disabled = true;
    try {
      await invoke("offline_update");
      renderOffline();
      setStatus("離線語言已更新");
    } catch (err) {
      e.target.disabled = false;
      setStatus(String(err), true);
    }
  };
}
async function refreshOfflinePlan() {
  const el = $("offPlan");
  if (!el) return;
  if (source.value === "auto") {
    el.textContent = "來源是「自動偵測」：翻譯時判斷語言，第一次遇到的語言組合會自動下載。";
    return;
  }
  try {
    const plan = await invoke("offline_plan", { source: source.value, target: target.value });
    const via = plan.route.length > 1 ? `（經由英文：${plan.route.join(" + ")}）` : `（${plan.route.join("")}）`;
    el.textContent = plan.downloadBytes
      ? `第一次翻譯會下載約 ${mb(plan.downloadBytes)}${via}，之後就能離線使用。`
      : `已經可以離線翻譯${via}。`;
  } catch (e) {
    el.textContent = String(e);
  }
}
source.addEventListener("change", () => { if (engineSel.value === "offline") refreshOfflinePlan(); });
target.addEventListener("change", () => { if (engineSel.value === "offline") refreshOfflinePlan(); });

// 下載進度（主視窗翻譯、工作區域翻譯都會觸發）
window.__TAURI__.event.listen("offline-progress", ({ payload: p }) => {
  if (p.phase === "download") {
    const pct = p.total ? Math.floor((p.done / p.total) * 100) : 0;
    setStatus(`下載離線語言（${p.label}）${pct}% · ${mb(p.done)} / ${mb(p.total)}`);
  } else if (p.phase === "done") {
    setStatus(`已下載：${p.label}，之後可以離線翻譯`);
    if (engineSel.value === "offline") renderOffline();
  } else {
    setStatus(`下載離線語言失敗（${p.label}）`, true);
  }
});

function missingRequired() {
  const eng = currentEngine();
  const cfg = configOf(eng.id);
  return eng.fields.filter((f) => f.required && !hasValue(cfg, f.key));
}

function toggleSettings(show = settings.hidden) {
  settings.hidden = !show;
  settingsBtn.classList.toggle("active", show);
}

// ---------- 翻譯 ----------
function setStatus(msg, isError = false) {
  statusEl.textContent = msg;
  statusEl.classList.toggle("error", isError);
  if (isError) window.ErrLog?.error(msg); // 記到錯誤記錄，回報問題時會附上
}

let translating = ""; // 進行中的內容；同樣的內容不重複送
let translateSeq = 0; // 只採用最後一次的結果
async function doTranslate() {
  if (!input.value.trim()) return;
  if (fieldsBox.contains(document.activeElement)) document.activeElement.blur(); // 正在輸入的金鑰先存起來
  await secretQueue;

  const missing = missingRequired();
  if (missing.length) {
    toggleSettings(true);
    setStatus(`請先填寫：${missing.map((f) => f.label).join("、")}`, true);
    return;
  }

  const job = JSON.stringify([input.value, source.value, target.value, engineSel.value]);
  if (job === translating) return;
  translating = job;
  const seq = ++translateSeq;
  btn.disabled = true;
  setStatus("翻譯中…");
  try {
    // 呼叫 Rust 端的 #[tauri::command] fn translate
    const res = await invoke("translate", {
      req: {
        text: input.value,
        source: source.value,
        target: target.value,
        engine: engineSel.value,
        config: configOf(engineSel.value),
        style: activeStyle(),
      },
    });
    if (seq !== translateSeq) return;
    output.value = res.text;
    scheduleJp();
    const detected = res.detectedSource ? `（偵測：${res.detectedSource}）` : "";
    setStatus(`完成 · ${res.engine}${detected}`);
  } catch (err) {
    if (seq === translateSeq) setStatus(String(err), true);
  } finally {
    if (seq === translateSeq) {
      translating = "";
      btn.disabled = false;
    }
  }
}

// ---------- 事件 ----------
engineSel.addEventListener("change", () => {
  save();
  renderSettings();
  // 切到需要金鑰但還沒填的引擎時，自動打開設定
  toggleSettings(missingRequired().length > 0 || !settings.hidden);
  setStatus("就緒");
});
settingsBtn.addEventListener("click", () => toggleSettings());
source.addEventListener("change", save);
target.addEventListener("change", save);
btn.addEventListener("click", doTranslate);
input.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) doTranslate();
});

$("swap").addEventListener("click", () => {
  if (source.value === "auto") return;
  [source.value, target.value] = [target.value, source.value];
  [input.value, output.value] = [output.value, input.value];
  save();
});

$("copy").addEventListener("click", async () => {
  await navigator.clipboard.writeText(output.value);
  setStatus("已複製到剪貼簿");
});

// ---------- 朗讀（TTS）----------
// 朗讀按鈕：按一次念、再按一次停；念完自動恢復
let speakingBtn = null;
async function sayFrom(btn, text, lang) {
  const wasMe = speakingBtn === btn;
  window.TTS.stop();
  if (speakingBtn) speakingBtn.classList.remove("on");
  speakingBtn = null;
  if (wasMe) return;
  if (!text.trim()) return setStatus("沒有可以朗讀的文字", true);
  speakingBtn = btn;
  btn.classList.add("on");
  try {
    await window.TTS.speak(text, lang);
  } catch (err) {
    setStatus(String(err), true);
  } finally {
    if (speakingBtn === btn) {
      btn.classList.remove("on");
      speakingBtn = null;
    }
  }
}
$("speakOut").addEventListener("click", (e) => sayFrom(e.currentTarget, output.value, target.value));
$("speakIn").addEventListener("click", (e) => sayFrom(e.currentTarget, input.value, source.value));

const ttsRate = $("ttsRate"), ttsVolume = $("ttsVolume"), ttsVoice = $("ttsVoice");
function showTtsValues() {
  $("ttsRateText").textContent = "×" + Number(ttsRate.value).toFixed(1);
  $("ttsVolumeText").textContent = Math.round(ttsVolume.value * 100) + "%";
}
async function loadVoices() {
  const s = window.TTS.settings();
  ttsRate.value = s.rate;
  ttsVolume.value = s.volume;
  showTtsValues();
  const list = await window.TTS.voices();
  ttsVoice.length = 1; // 保留「自動」
  for (const v of list.sort((a, b) => a.lang.localeCompare(b.lang) || a.name.localeCompare(b.name))) {
    ttsVoice.add(new Option(`${v.name}（${v.lang}）`, v.id));
  }
  ttsVoice.value = list.some((v) => v.id === s.voice) ? s.voice : "";
  const src = list[0]?.source;
  $("ttsNote").textContent = !list.length
    ? "找不到任何語音。請到 Windows 設定 → 時間與語言 → 語音 → 新增語音。"
    : (src === "windows" ? "使用 Windows 內建語音（本機合成，不用網路、不用金鑰）。" : "使用瀏覽器內建語音。") +
      " 想要更多語言或更自然的聲音：Windows 設定 → 時間與語言 → 語音 → 新增語音。";
}
$("ttsBtn").addEventListener("click", () => {
  const p = $("ttsPanel");
  p.hidden = !p.hidden;
  $("ttsBtn").classList.toggle("active", !p.hidden);
  if (!p.hidden) loadVoices().catch((e) => setStatus(String(e), true));
});
ttsVoice.addEventListener("change", () => window.TTS.saveSettings({ voice: ttsVoice.value }));
ttsRate.addEventListener("input", () => { showTtsValues(); window.TTS.saveSettings({ rate: +ttsRate.value }); });
ttsVolume.addEventListener("input", () => { showTtsValues(); window.TTS.saveSettings({ volume: +ttsVolume.value }); });
const TTS_SAMPLE = {
  "zh-TW": "你好，這是朗讀測試。", "zh-CN": "你好，这是朗读测试。", en: "Hello, this is a speech test.",
  ja: "こんにちは、これは読み上げのテストです。", ko: "안녕하세요, 음성 테스트입니다.",
  de: "Hallo, das ist ein Sprachtest.", fr: "Bonjour, ceci est un test de lecture.", es: "Hola, esta es una prueba de voz.",
};
$("ttsTest").addEventListener("click", (e) => {
  // 選了特定語音就用它的語言念範例，否則用目標語言
  const opt = ttsVoice.selectedOptions[0];
  const m = ttsVoice.value && opt.textContent.match(/（([^）]+)）$/);
  const tag = m ? m[1] : target.value;
  const key = Object.keys(TTS_SAMPLE).find((k) => tag.toLowerCase().startsWith(k.toLowerCase())) ||
    Object.keys(TTS_SAMPLE).find((k) => tag.split("-")[0] === k.split("-")[0]);
  const zhKey = tag.startsWith("zh") ? (/tw|hk|hant/i.test(tag) ? "zh-TW" : "zh-CN") : null;
  sayFrom(e.currentTarget, TTS_SAMPLE[zhKey || key] || TTS_SAMPLE.en, tag);
});

// ---------- 日文查詞＋假名注音 ----------
const jpPanel = $("jpPanel");
$("jpAttr").textContent = window.JP.ATTRIBUTION;
let jpWords = []; // 目前顯示的句子：[{ text, parts }]
let jpTimer = 0;

// 哪一邊是日文：原文優先，其次是譯文
function jpSourceText() {
  if (source.value === "ja" || (source.value === "auto" && window.JP.hasKana(input.value))) return ["原文", input.value];
  if (target.value === "ja" || window.JP.hasKana(output.value)) return ["譯文", output.value];
  return ["", ""];
}

async function refreshJpText() {
  if (jpPanel.hidden) return;
  const [label, text] = jpSourceText();
  $("jpSrc").textContent = label ? `注音：${label}` : "";
  const box = $("jpText");
  if (!text.trim()) {
    jpWords = [];
    box.innerHTML = "";
    return;
  }
  try {
    jpWords = await window.JP.furigana(text.slice(0, 2000));
    box.innerHTML = jpWords
      .map((w, i) => (w.text.trim() ? `<span class="w" data-i="${i}">${window.JP.rubyHtml(w.parts)}</span>` : window.JP.esc(w.text)))
      .join("")
      .replace(/\n/g, "<br>");
  } catch (err) {
    jpWords = [];
    box.innerHTML = `<span class="muted">${window.JP.esc(String(err))}</span>`;
  }
}
const scheduleJp = () => { clearTimeout(jpTimer); jpTimer = setTimeout(refreshJpText, 600); };
input.addEventListener("input", scheduleJp);
source.addEventListener("change", scheduleJp);
target.addEventListener("change", scheduleJp);

// 點句子裡的詞：從這個詞開始往後查（辭典會找最長的詞，並還原活用）
$("jpText").addEventListener("click", (e) => {
  const w = e.target.closest(".w");
  if (!w) return;
  const i = +w.dataset.i;
  const rest = jpWords.slice(i).map((x) => x.text).join("");
  jpLookup(rest, i);
});
$("jpSearch").addEventListener("click", () => jpLookup($("jpQuery").value));
$("jpQuery").addEventListener("keydown", (e) => { if (e.key === "Enter") jpLookup($("jpQuery").value); });

function showDownload(msg = "") {
  $("jpResult").innerHTML =
    `<div class="jp-dl"><div>查詞要先下載 JMdict 日英辭典（約 10 MB，只要下載一次，之後離線查詢）。</div>` +
    `<button id="jpInstall">下載辭典</button><progress id="jpProg" hidden></progress>` +
    `<div id="jpDlMsg" class="muted">${window.JP.esc(msg)}</div></div>`;
  $("jpInstall").addEventListener("click", async (e) => {
    e.target.disabled = true;
    $("jpProg").hidden = false;
    $("jpDlMsg").textContent = "下載中…";
    try {
      const n = await window.JP.install();
      $("jpResult").innerHTML = `<div class="muted">辭典已安裝（${n.toLocaleString()} 個詞）。點上面句子裡的詞，或輸入單字查詢。</div>`;
      $("jpDictDel").hidden = false;
      if (pendingLookup) jpLookup(...pendingLookup);
    } catch (err) {
      e.target.disabled = false;
      $("jpProg").hidden = true;
      $("jpDlMsg").textContent = String(err);
    }
  });
}
if (window.__TAURI__) {
  window.__TAURI__.event.listen("dict-progress", (e) => {
    const p = e.payload, bar = $("jpProg"), msg = $("jpDlMsg");
    if (!bar || !msg) return;
    if (p.phase === "download") {
      if (p.total) { bar.max = p.total; bar.value = p.done; } else bar.removeAttribute("value");
      msg.textContent = `下載中… ${(p.done / 1048576).toFixed(1)} MB` + (p.total ? ` / ${(p.total / 1048576).toFixed(1)} MB` : "");
    } else if (p.phase === "build") {
      bar.removeAttribute("value");
      msg.textContent = "建立索引中…（約十幾秒）";
    }
  });
}

let pendingLookup = null;
async function jpLookup(text, wordIndex = -1) {
  text = (text || "").trim();
  if (!text) return;
  pendingLookup = [text, wordIndex];
  const box = $("jpResult");
  box.innerHTML = `<div class="muted">查詢中…</div>`;
  let hits;
  try {
    hits = await window.JP.lookup(text);
  } catch (err) {
    if (String(err) === "NO_DICT") return showDownload();
    box.innerHTML = `<div class="muted">${window.JP.esc(String(err))}</div>`;
    return;
  }
  pendingLookup = null;
  $("jpDictDel").hidden = false;
  // 標出句子裡對到的詞
  for (const el of $("jpText").querySelectorAll(".w.hit")) el.classList.remove("hit");
  if (wordIndex >= 0 && hits[0]) {
    let len = 0;
    for (let i = wordIndex; i < jpWords.length && len < hits[0].matched.length; i++) {
      len += jpWords[i].text.length;
      $("jpText").querySelector(`.w[data-i="${i}"]`)?.classList.add("hit");
    }
  }
  if (!hits.length) {
    box.innerHTML = `<div class="muted">辭典裡找不到「${window.JP.esc(text.slice(0, 12))}」</div>`;
    return;
  }
  const E = window.JP.esc;
  box.innerHTML = hits.map((h, i) =>
    `<div class="jp-hit"><span class="jp-word">${E(h.word)}</span>` +
    (h.reading ? `<span class="jp-read">【${E(h.reading)}】</span>` : "") +
    (h.common ? `<span class="jp-badge">常用</span>` : "") +
    (h.inflection ? `<span class="jp-infl">${E(h.matched)}：${E(h.inflection)}</span>` : "") +
    `<button class="jp-say ghost" data-i="${i}" title="朗讀" aria-label="朗讀">${window.Icons.svg("volume-2")}</button>` +
    (h.forms.length ? `<div class="muted">其他寫法：${h.forms.map(E).join("、")}</div>` : "") +
    `<ol>${h.senses.map((s) => `<li>${s.pos ? `<span class="jp-pos">${E(s.pos)}</span>` : ""}${E(s.gloss)}</li>`).join("")}</ol></div>`,
  ).join("");
  for (const b of box.querySelectorAll(".jp-say")) {
    const h = hits[+b.dataset.i];
    b.addEventListener("click", () => sayFrom(b, h.reading || h.word, "ja"));
  }
}

// 刪除辭典：按兩次確認（不用 confirm() 對話框）
let jpDelArmed = 0;
$("jpDictDel").addEventListener("click", async () => {
  const b = $("jpDictDel");
  if (!jpDelArmed) {
    b.textContent = "再按一次確認刪除";
    jpDelArmed = setTimeout(() => { jpDelArmed = 0; b.textContent = "刪除辭典"; }, 3000);
    return;
  }
  clearTimeout(jpDelArmed);
  jpDelArmed = 0;
  b.textContent = "刪除辭典";
  try {
    await window.JP.remove();
    b.hidden = true;
    $("jpResult").innerHTML = `<div class="muted">辭典已刪除</div>`;
  } catch (err) {
    setStatus(String(err), true);
  }
});

$("jpBtn").addEventListener("click", async () => {
  jpPanel.hidden = !jpPanel.hidden;
  $("jpBtn").classList.toggle("active", !jpPanel.hidden);
  if (jpPanel.hidden) return;
  refreshJpText();
  try { $("jpDictDel").hidden = !(await window.JP.status()).installed; } catch (e) { /* 預覽模式 */ }
});

// ---------- 工作區域遮罩 ----------
const MODE_TEXT = { edit: "編輯中", locked: "已鎖定（滑鼠可穿透）", hidden: "隱藏" };

function showCount(n) {
  $("wbCount").textContent = `${n} / 20`;
}
function showMode(mode) {
  const pill = $("wbMode");
  pill.textContent = MODE_TEXT[mode] ?? mode;
  pill.className = "pill " + mode;
  overlayMode = mode;
  $("wbLock").textContent = mode === "locked" ? "解除鎖定" : "鎖定顯示";
}
let overlayMode = "hidden";

// 兩個視窗同源，可直接讀遮罩存的資料
showCount((JSON.parse(localStorage.getItem("workAreas") || "{}").regions ?? []).length);

const { listen } = window.__TAURI__.event;
listen("regions-changed", (e) => showCount(e.payload.count));
listen("overlay-mode", (e) => showMode(e.payload));

const overlayCall = (cmd, args) =>
  invoke(cmd, args).catch((err) => setStatus(String(err), true));
$("wbEdit").addEventListener("click", () => overlayCall("overlay_show", { edit: true }));
// 鎖定是開關：已鎖定時再按一次 = 解除鎖定（回到編輯模式）
$("wbLock").addEventListener("click", () => overlayCall("overlay_show", { edit: overlayMode === "locked" }));
$("wbHide").addEventListener("click", () => overlayCall("overlay_hide"));
$("wbRefresh").addEventListener("click", () => window.__TAURI__.event.emit("ocr-refresh-all"));
$("ocrEngine").addEventListener("change", () => { save(); loadLangStatus(); });

// ---------- 辨識語言（預設：繁中、簡中、英、日、德、法、西）----------
// 這 7 種都內建在程式裡（Tesseract），不用安裝；Windows 沒裝語言套件時會自動改用內建的。
// 另外安裝 Windows 語言套件是選用的（辨識比較快），不會自動跳出。
let langStatus = [];
async function loadLangStatus() {
  const bar = $("langbar");
  if ($("ocrEngine").value !== "windows") { bar.hidden = true; return; }
  try {
    langStatus = await invoke("ocr_language_status");
  } catch (err) {
    langStatus = [];
    $("langMsg").textContent = String(err);
  }
  renderLangBar();
}
function renderLangBar(message = "", isError = false) {
  const bar = $("langbar");
  const essentials = langStatus.filter((l) => l.essential);
  bar.hidden = essentials.length === 0;
  if (bar.hidden) return;
  $("langChips").innerHTML = essentials
    .map((l) => {
      const [cls, mark, tip] = l.installed ? ["ok", "check", "Windows 語言套件"]
        : l.bundled ? ["ok bundled", "check", "內建（Tesseract），不用安裝"] : ["no", "x", "無法辨識：請安裝 Windows 語言套件"];
      return `<span class="lchip ${cls}" title="${tip}">${window.Icons.svg(mark)}${l.name}</span>`;
    })
    .join("");
  const missing = essentials.filter((l) => !l.installed && !l.bundled); // 真的不能用的
  const optional = essentials.filter((l) => !l.installed && l.bundled); // 能用，裝了會更快
  const btn = $("langInstall");
  btn.hidden = missing.length === 0 && optional.length === 0;
  btn.disabled = false;
  btn.classList.toggle("subtle", missing.length === 0);
  btn.textContent = missing.length
    ? `安裝缺少的語言（${missing.map((l) => l.name).join("、")}）`
    : "安裝 Windows 語言套件（選用，辨識較快）";
  $("langMsg").textContent = message || (missing.length ? ""
    : optional.length ? `都可以用（${optional.length} 種使用內建辨識）` : "都已安裝");
  $("langMsg").classList.toggle("error", isError);
}
$("langInstall").addEventListener("click", () => installMissing());
async function installMissing() {
  const missing = langStatus.filter((l) => l.essential && !l.installed);
  if (!missing.length) return;
  const btn = $("langInstall");
  btn.disabled = true;
  btn.textContent = "安裝中…";
  $("langMsg").classList.remove("error");
  $("langMsg").textContent = `正在安裝：${missing.map((l) => l.name).join("、")}。Windows 會詢問是否允許變更，請按「是」；下載可能要幾分鐘`;
  try {
    langStatus = await invoke("ocr_install_languages", { codes: missing.map((l) => l.code) });
    const still = langStatus.filter((l) => l.essential && !l.installed);
    renderLangBar(still.length ? "安裝完成，請重新啟動翻譯器後再試" : "安裝完成");
  } catch (err) {
    renderLangBar(String(err), true);
  }
}
window.__TAURI__.event.listen("ocr-langs-changed", loadLangStatus);

// 插件設定的翻譯風格（俚語模式、詞庫）；只有 AI 引擎會用到，其他引擎會忽略
function activeStyle() {
  try {
    const s = JSON.parse(localStorage.getItem("translateStyle") || "null");
    return s && (s.prompt || s.glossary?.length) ? { prompt: s.prompt || "", glossary: s.glossary || [] } : null;
  } catch (e) {
    return null;
  }
}

// 頁尾顯示目前的翻譯風格（由哪個插件開啟），非 AI 引擎時提示不會生效
function renderStyleBadge() {
  let st = null;
  try { st = JSON.parse(localStorage.getItem("translateStyle") || "null"); } catch (e) { /* 無效就當作沒有 */ }
  const el = $("styleBadge");
  el.hidden = !st;
  if (!st) return;
  const ai = ["openai", "gemini", "claude"].includes(engineSel.value); // AI 引擎才會套用翻譯風格
  const icon = window.Icons.has(st.icon) ? st.icon : "message-square-quote";
  el.textContent = `${st.label || "翻譯風格"}${ai ? "" : "（AI 引擎才會生效）"}`;
  el.insertAdjacentHTML("afterbegin", window.Icons.svg(icon));
  el.classList.toggle("off", !ai);
  el.title = `由插件「${st.ownerName || st.owner}」開啟。${ai ? "AI 翻譯時會自動附加指示和詞庫。" : "目前的翻譯引擎不是 AI，所以不會套用。"}`;
}
addEventListener("storage", (e) => { if (e.key === "translateStyle") renderStyleBadge(); });
engineSel.addEventListener("change", renderStyleBadge);
renderStyleBadge();

// 頁尾「回報問題」：打開 Dock 的回報卡片
$("reportBtn").addEventListener("click", () => window.__TAURI__.event.emit("open-report"));

// ---------- 全域快捷鍵「翻譯剪貼簿」：Rust 讀好剪貼簿、打開這個視窗後送過來 ----------
// 切換設定檔（Dock 的帳戶卡片）後重新載入，讀新的設定
window.__TAURI__.event.listen("profile-changed", () => location.reload());

window.__TAURI__.event.listen("translate-text", (e) => {
  const text = String(e.payload || "").trim();
  if (!text) return setStatus("剪貼簿裡沒有文字", true);
  input.value = text.slice(0, 5000);
  input.dispatchEvent(new Event("input"));
  doTranslate();
});

// ---------- 視窗置頂（預設開啟）----------
function applyPin() {
  const on = store.pinMain ?? true;
  $("pinBtn").classList.toggle("active", on);
  $("pinBtn").title = on ? "已置頂：不會被其他程式蓋住（按一下取消）" : "未置頂（按一下讓視窗永遠在最上層）";
  invoke("main_set_on_top", { on }).catch((err) => setStatus(String(err), true));
}
$("pinBtn").addEventListener("click", () => {
  store.pinMain = !(store.pinMain ?? true);
  save();
  applyPin();
});
applyPin();

// ---------- 啟動 ----------
(async function init() {
  invoke("app_build").then((v) => { $("build").textContent = v; $("build").title = "目前執行的版本"; }).catch(() => {});
  engines = await invoke("list_engines");
  engineSel.innerHTML = engines
    .map((e) => `<option value="${e.id}">${e.name}</option>`)
    .join("");
  engineSel.value = engines.some((e) => e.id === store.engine) ? store.engine : engines[0].id;
  if (store.source) source.value = store.source;
  if (store.target) target.value = store.target;
  await migrateSecrets();
  renderSettings();

  const ocrEngines = await invoke("list_ocr_engines");
  $("ocrEngine").innerHTML = ocrEngines.map((e) => `<option value="${e.id}">${e.name}</option>`).join("");
  $("ocrEngine").value = ocrEngines.some((e) => e.id === store.ocrEngine) ? store.ocrEngine : ocrEngines[0].id;
  loadLangStatus();
  save();
})();
