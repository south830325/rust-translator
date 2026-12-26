// ---------- 回報問題（Dock 設定卡片 →「回報問題…」，或主視窗頁尾）----------
// 報告 = 使用者的描述 + 版本／系統 + 目前的設定摘要（不含金鑰）+ 最近的錯誤記錄。
// Rust 端（report.rs）在送出／存檔前會再把金鑰、token、email、使用者名稱遮掉一次。
(() => {
  const { invoke } = window.Dock;
  const $ = (id) => document.getElementById(id);
  const TAURI = window.__TAURI__;

  const read = (k) => {
    try { return JSON.parse(localStorage.getItem(k) || "null"); } catch (e) { return null; }
  };

  // 設定摘要：只放「用了什麼」，不放金鑰、帳號、譯文內容
  function summary() {
    const s = read("settings") || {};
    const areas = read("workAreas") || {};
    const plugins = (read("plugins") || []).map((p) => `${p.name} ${p.version || ""}${p.enabled === false ? "（停用）" : ""}`.trim());
    const profiles = read("profiles");
    const filled = Object.entries(s.configs || {})
      .filter(([, c]) => c && Object.values(c).some(Boolean))
      .map(([id]) => id);
    const displays = [...new Set((areas.regions || []).map((r) => r.display || "inplace"))];
    return [
      `翻譯引擎：${s.engine || "預設"}（已填設定的引擎：${filled.join("、") || "無"}）`,
      `語言：${s.source || "auto"} → ${s.target || "zh-TW"}`,
      `文字辨識：${s.ocrEngine || "預設"}`,
      `工作區域：${(areas.regions || []).length} 個；顯示方式 ${displays.join("、") || "-"}；自動翻譯 ${(areas.regions || []).filter((r) => r.refresh > 0).length} 個`,
      `插件：${plugins.join("、") || "無"}`,
      `皮膚：${read("skin")?.name || "預設"}；翻譯風格：${read("translateStyle") ? "開啟" : "關閉"}`,
      `設定檔：${profiles?.list?.length || 1} 組`,
    ];
  }

  let info = null;
  async function build() {
    const what = $("rpWhat").value.trim();
    const steps = $("rpSteps").value.trim();
    let text = `## 問題描述\n${what || "（未填寫）"}\n`;
    if (steps) text += `\n## 重現步驟\n${steps}\n`;
    if ($("rpAttach").checked) {
      if (!info) info = await invoke("report_info").catch(() => null);
      text += `\n## 環境\n- 版本：${info?.version || "?"}\n- 系統：${info?.os || navigator.userAgent}\n`;
      text += summary().map((l) => `- ${l}`).join("\n") + "\n";
      const log = info?.log || [];
      text += `\n## 最近的錯誤記錄（${log.length} 筆）\n\`\`\`\n${log.join("\n") || "（沒有記錄）"}\n\`\`\`\n`;
    }
    return text;
  }
  const title = () => "[回報] " + ($("rpWhat").value.trim().split("\n")[0].slice(0, 60) || "問題回報");

  function msg(t, kind = "") {
    $("rpMsg").textContent = t;
    $("rpMsg").className = "ac-note " + kind;
  }
  function needText() {
    if ($("rpWhat").value.trim()) return false;
    msg("請先寫一下發生了什麼事", "error");
    $("rpWhat").focus();
    return true;
  }
  // 預覽顯示「實際會送出」的內容：機密已移除
  async function preview() {
    const text = await build();
    $("rpPreview").textContent = await invoke("report_redact", { text }).catch(() => text);
  }

  $("rpGithub").onclick = async () => {
    if (needText()) return;
    try {
      await invoke("report_open_github", { title: title(), body: await build() });
      msg("已在瀏覽器開啟 GitHub：確認內容後按「Submit new issue」才會送出", "ok");
    } catch (e) { msg(String(e), "error"); }
  };
  $("rpCopy").onclick = async () => {
    if (needText()) return;
    try {
      await invoke("plugin:clipboard-manager|write_text", { text: `# ${title()}\n\n${await build()}` });
      msg("已複製，可以貼到 Discord、Email 或任何地方", "ok");
    } catch (e) { msg("複製失敗：" + e, "error"); }
  };
  $("rpSave").onclick = async () => {
    if (needText()) return;
    try {
      const path = await invoke("report_save", { text: `# ${title()}\n\n${await build()}` });
      msg(`已存到：${path}`, "ok");
    } catch (e) { msg(String(e), "error"); }
  };
  for (const id of ["rpWhat", "rpSteps"]) $(id).addEventListener("input", () => { if (!$("rpPreview").closest("details").open) return; preview(); });
  $("rpAttach").onchange = preview;
  $("rpPreview").closest("details").addEventListener("toggle", preview);

  function open() {
    info = null; // 每次打開都重新抓最新的記錄
    msg("「送到 GitHub」需要 GitHub 帳號；開啟後檢查內容，按 Submit 才會送出。");
    window.Dock.openPopover($("reportPanel"), "settings");
    setTimeout(() => $("rpWhat").focus(), 50);
  }
  $("openReport").onclick = open;
  // 主視窗頁尾的「回報問題」
  TAURI?.event.listen("open-report", () => open());

  window.Report = { open };
})();
