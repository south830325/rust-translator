// 外觀皮膚：一鍵換皮膚、自訂顏色與字型、匯入／匯出（分享給朋友）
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

    document.body.innerHTML = `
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
    `;
    const $ = (id) => document.getElementById(id);
    const msg = (t, kind = "") => { $("msg").textContent = t; $("msg").className = kind; };

    function renderGrid() {
      const list = [...PRESETS, ...(cfg.custom ? [{ id: "custom", name: cfg.custom.name || "自訂", desc: "你自己調的", skin: cfg.custom }] : [])];
      $("grid").innerHTML = list.map((p) => `
        <div class="sk ${cfg.active === p.id ? "on" : ""}" data-id="${p.id}">
          <b>${esc(p.name)}</b><small>${esc(p.desc)}</small>
          <div class="dots">${swatch(p).map((c) => `<i style="background:${c}"></i>`).join("")}</div>
        </div>`).join("");
    }

    // 自訂區塊顯示目前皮膚的值（從預設皮膚開始調也可以）
    function fillCustom(skin) {
      const colors = { ...DEFAULT_COLORS, ...(skin?.colors || {}) };
      $("colors").innerHTML = Object.entries(LABELS).map(([k, label]) =>
        `<label>${label}<input type="color" data-k="${k}" value="${colors[k]}"></label>`).join("");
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
        msg(id === "default" ? "已恢復預設外觀" : `已套用「${skin.name || PRESETS.find((p) => p.id === id).name}」`, "ok");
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
      if (st.active && !st.mine && cfg.active !== "default") msg(`目前用的是「${st.by}」插件的皮膚`);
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
});
