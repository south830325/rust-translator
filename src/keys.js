// ---------- 全域快捷鍵（Dock 的「全域快捷鍵」卡片）----------
// 按鍵設定存在 localStorage("shortcuts")，啟動和每次修改時交給 Rust 註冊（shortcuts.rs）。
// 按下時 Rust 會直接處理「翻譯視窗」「翻譯剪貼簿」，其他動作送 shortcut 事件回來這裡。
(() => {
  const { invoke } = window.Dock;
  const $ = (id) => document.getElementById(id);

  // 預設避開 Ctrl+Alt+E/Q/M 和數字：德文、法文、西班牙文鍵盤的 AltGr（= Ctrl+Alt）會用到
  const ACTIONS = [
    { id: "main", name: "顯示／隱藏翻譯視窗", def: "Ctrl+Alt+KeyT" },
    { id: "clip", name: "翻譯剪貼簿", sub: "複製文字後按，結果顯示在翻譯視窗", def: "Ctrl+Alt+KeyC" },
    { id: "edit", name: "編輯工作區域", sub: "再按一次就鎖定", def: "Ctrl+Alt+KeyW" },
    { id: "lock", name: "鎖定／解除鎖定", def: "Ctrl+Alt+KeyL" },
    { id: "toggle", name: "顯示／隱藏遮罩", def: "Ctrl+Alt+KeyH" },
    { id: "refresh", name: "全部刷新", sub: "立刻重新辨識翻譯", def: "Ctrl+Alt+KeyR" },
    { id: "speak", name: "朗讀／停止", sub: "念出最新的區域譯文", def: "Ctrl+Alt+KeyS" },
  ];
  const defaults = () => Object.fromEntries(ACTIONS.map((a) => [a.id, a.def]));

  let keys = defaults();
  for (const [id, k] of Object.entries(window.Shared.read("shortcuts", {}))) if (id in keys && typeof k === "string") keys[id] = k;
  const save = () => localStorage.setItem("shortcuts", JSON.stringify(keys));

  let errors = {}; // 動作 → 錯誤訊息（例如被其他程式佔用）
  let recording = null; // 正在錄製的動作 id

  // "Ctrl+Alt+KeyT" → "Ctrl + Alt + T"
  function pretty(k) {
    return k.split("+").map((p) => p
      .replace(/^Key([A-Z])$/, "$1").replace(/^Digit(\d)$/, "$1").replace(/^Numpad(.+)$/, "Num $1")
      .replace(/^Arrow(.+)$/, (_, d) => ({ Up: "↑", Down: "↓", Left: "←", Right: "→" })[d])
      .replace("Super", "Win").replace("Backquote", "`").replace("Minus", "-").replace("Equal", "=")
      .replace("BracketLeft", "[").replace("BracketRight", "]").replace("Semicolon", ";").replace("Quote", "'")
      .replace("Comma", ",").replace("Period", ".").replace("Slash", "/").replace("Backslash", "\\"),
    ).join(" + ");
  }

  async function apply() {
    const bindings = ACTIONS.map((a) => ({ action: a.id, keys: keys[a.id] || "" }));
    errors = {};
    try {
      for (const r of await invoke("shortcuts_apply", { bindings })) if (!r.ok) errors[r.action] = r.error;
    } catch (e) {
      errors._ = String(e);
    }
    render();
  }

  function render() {
    $("keyList").innerHTML = ACTIONS.map((a) => {
      const k = keys[a.id];
      const rec = recording === a.id;
      const cls = rec ? "rec" : !k ? "empty" : errors[a.id] ? "bad" : "";
      return `<div class="krow">
          <div class="k-name">${a.name}${a.sub ? `<small>${a.sub}</small>` : ""}</div>
          <button class="kbtn ${cls}" data-id="${a.id}">${rec ? "請按下按鍵…" : k ? pretty(k) : "未設定"}</button>
          <button class="kclear" data-clear="${a.id}" title="清除" aria-label="清除" ${k ? "" : "hidden"}>${window.Icons.svg("x")}</button>
        </div>${errors[a.id] ? `<div class="kerr">${window.Icons.svg("triangle-alert")}${errors[a.id]}</div>` : ""}`;
    }).join("");
    const hint = $("keyHint");
    hint.classList.toggle("error", !!errors._);
    if (errors._) hint.textContent = errors._;
  }

  function setHint(msg, isError = false) {
    $("keyHint").textContent = msg || "Backspace 清除．Esc 取消．至少要含 Ctrl、Alt、Shift 或 Win（F1~F12 可單獨使用）";
    $("keyHint").classList.toggle("error", isError);
  }

  async function startRecording(id) {
    recording = id;
    setHint();
    render();
    // 錄製時先暫停所有快捷鍵，不然按下去會直接觸發
    await invoke("shortcuts_suspend").catch(() => {});
  }
  function stopRecording() {
    recording = null;
    apply();
  }

  // 用 KeyboardEvent.code（實體按鍵位置），不受輸入法和鍵盤配置影響
  function comboOf(e) {
    const code = e.code;
    if (!code || /^(Control|Alt|Shift|Meta|OS)(Left|Right)?$/.test(code)) return null; // 只按了修飾鍵
    const mods = [];
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Super");
    const fkey = /^F([1-9]|1[0-2])$/.test(code);
    if (!mods.length && !fkey) return { error: "要搭配 Ctrl、Alt、Shift 或 Win（F1~F12 可以單獨使用）" };
    if (mods.length === 1 && mods[0] === "Shift" && !fkey) return { error: "只有 Shift 會影響打字，請再加上 Ctrl 或 Alt" };
    return { combo: [...mods, code].join("+") };
  }

  addEventListener("keydown", (e) => {
    if (!recording) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const id = recording;
    if (e.code === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) return stopRecording();
    if ((e.code === "Backspace" || e.code === "Delete") && !e.ctrlKey && !e.altKey && !e.metaKey) {
      keys[id] = "";
      save();
      return stopRecording();
    }
    const r = comboOf(e);
    if (!r) return; // 繼續等主要按鍵
    if (r.error) return setHint(r.error, true);
    const dup = ACTIONS.find((a) => a.id !== id && keys[a.id] === r.combo);
    if (dup) return setHint(`${pretty(r.combo)} 已經用在「${dup.name}」，請換一組`, true);
    keys[id] = r.combo;
    save();
    setHint();
    stopRecording();
  }, true);

  $("keyList").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    if (b.dataset.clear) {
      keys[b.dataset.clear] = "";
      save();
      return apply();
    }
    if (recording === b.dataset.id) return stopRecording();
    startRecording(b.dataset.id);
  });
  $("keyReset").onclick = () => {
    keys = defaults();
    save();
    recording = null;
    setHint();
    apply();
  };

  // ---------- 快捷鍵按下時（遮罩相關的動作）----------
  window.__TAURI__.event.listen("shortcut", (e) => {
    const mode = window.Dock.getOverlayMode();
    switch (e.payload) {
      case "edit": invoke("overlay_show", { edit: mode !== "edit" }); break;
      case "lock": invoke("overlay_show", { edit: mode === "locked" }); break;
      case "toggle":
        if (mode === "hidden") invoke("overlay_show", { edit: false });
        else invoke("overlay_hide");
        break;
      case "refresh":
        window.Dock.emit("ocr-refresh-all");
        window.Dock.toast("全部刷新");
        break;
      case "speak":
        window.Dock.emit("tts-toggle");
        break;
    }
  });

  function toggle() {
    const pop = $("keysPanel");
    if (!pop.hidden) {
      if (recording) stopRecording();
      return window.Dock.closePopovers();
    }
    render();
    window.Dock.openPopover(pop, "keys");
  }

  // 卡片被關掉（點別處、Esc）時結束錄製
  new MutationObserver(() => { if ($("keysPanel").hidden && recording) stopRecording(); })
    .observe($("keysPanel"), { attributes: true, attributeFilter: ["hidden"] });

  window.Keys = { toggle, pretty, current: () => ({ ...keys }) };
  apply();
})();
