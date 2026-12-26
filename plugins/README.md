# Dock 插件開發說明

插件可以在右側 Dock 加上自己的功能，例如翻譯剪貼簿、快速切換遮罩、記事。
一個插件就是**一個 `.js` 檔**。

## 安裝

點 Dock 的拼圖圖示 →「插件」面板：

- **從檔案安裝…**：選一個 `.js` 檔
- **貼上程式碼**：直接貼上插件程式碼
- **範例插件**：一鍵安裝這個資料夾裡的範例

安裝前會顯示插件要求的權限，按「安裝」才會生效。安裝後可以：開啟、**釘到 Dock**（最多 4 個，會出現在 Dock 上成為獨立圖示）、停用、移除。
安裝相同 `id` 的插件會變成更新。

## 最小範例

```js
plugin({
  id: "hello",                 // 必填：小寫英文、數字、-，2~40 字，不能和別的插件重複
  name: "打招呼",               // 必填：最多 30 字
  version: "1.0.0",
  description: "示範用的插件",
  icon: "puzzle",               // 內建圖示名稱（src/icons.js 裡的 Lucide 圖示），或 emoji、1~2 個字
  color: "#8b5cf6",            // 圖示底色（#RRGGBB）
  permissions: [],             // 需要的權限，見下表

  // 插件載入時執行一次：適合畫出介面
  setup() {
    document.body.innerHTML = `<button id="hi" class="primary">打招呼</button>`;
  },

  // 每次使用者點開插件時執行
  open(api) {
    document.getElementById("hi").onclick = () => api.notify("你好！");
  },
});
```

插件的畫面就是它自己的 `document.body`，大小約 320 × 300（可用 `api.ui.resize()` 調高度）。
已經內建深色樣式：`button`、`button.primary`、`textarea`、`input`、`.muted`、`.row`、`.box`。

不需要畫面的插件（點了直接做事），設定 `panel: false`，只寫 `open()` 即可，例如 [overlay-toggle.js](overlay-toggle.js)。

## 權限

| 權限 | 可以做的事 |
|---|---|
| （不需要權限） | `api.notify`、`api.storage`、`api.settings`、`api.ui` |
| `translate` | `api.translate()`：用主視窗設定的翻譯引擎翻譯 |
| `clipboard` | `api.clipboard.readText()`、`api.clipboard.writeText()` |
| `overlay` | `api.overlay.*`：編輯、鎖定、隱藏工作區域，全部刷新 |
| `network` | 允許 `fetch()` 連到 `https://` 網站（沒有這個權限時，所有網路連線都會被擋） |
| `theme` | `api.theme.*`：設定「外觀皮膚」，改變翻譯視窗、Dock、工作區域工具列和譯文的顏色與字型 |
| `style` | `api.style.*`：設定「翻譯風格」，AI 翻譯時自動附加指示和詞庫（主視窗、工作區域、插件翻譯都會套用） |

沒宣告的權限，呼叫時會丟出錯誤。

## API

所有函式都回傳 Promise。

```js
await api.translate(text, { source: "auto", target: "zh-TW" })  // → { text, engine, detectedSource }
                                                                 //   source / target 省略時用主視窗的設定
await api.notify("訊息")                                          // 在 Dock 旁邊顯示提示
await api.settings()                                             // → { source, target, engine }（不含 API Key）

await api.clipboard.readText()                                   // → 字串
await api.clipboard.writeText("文字")

await api.overlay.mode()                                         // → "edit" | "locked" | "hidden"
await api.overlay.edit()                                         // 進入編輯模式
await api.overlay.lock()                                         // 鎖定顯示
await api.overlay.hide()                                         // 隱藏遮罩
await api.overlay.refreshAll()                                   // 全部區域重新辨識翻譯

await api.storage.get("key")                                     // 插件自己的儲存空間（約 200 KB）
await api.storage.set("key", 任意可 JSON 化的值)                  // 設成 null 代表刪除

await api.style.set({ label, prompt, glossary })                // 開啟翻譯風格（取代之前的設定）
  // label：顯示在主視窗頁尾的名稱；prompt：額外指示（最多 2000 字）
  // glossary：[["原文", "譯法"], ...]，翻譯時只會送出「這段文字裡有出現」的詞（每次最多 60 個）
await api.style.clear()                                          // 取消自己設定的風格
await api.style.get()                                            // → { active, mine, by, aiEngine }

await api.theme.set({                                            // 套用皮膚（取代之前的）
  name: "我的皮膚",
  colors: { accent: "#22ff88", bg: "#0b0f14", card: "#121821", text: "#e6fff2",   // 顏色一律 #rrggbb，可以只給一部分
            muted: "#7fa39a", border: "#1f3b33", panel: "#08120d", panelText: "#d1fae5" },
  font: "Segoe UI, Microsoft JhengHei",   // 介面字型（選填）
  tlFont: "Yu Mincho, serif",             // 譯文字型（選填）
  tlWeight: "700",                        // 譯文粗細 400/500/600/700/800
  tlEffect: "glow",                       // 譯文效果 none/shadow/outline/glow
  corners: "square",                      // 圓角 square/normal/round
  css: "",                                // 進階 CSS（最多 8000 字；不能用 url()、@import）
})
await api.theme.clear()                                          // 恢復預設外觀
await api.theme.get()                                            // → { active, mine, name, by }

await api.ui.resize(400)                                         // 調整插件視窗高度（80~560）
await api.ui.close()                                             // 關閉插件視窗
```

## 安全性

- 每個插件跑在獨立的 `<iframe sandbox="allow-scripts">`：碰不到 Dock 的頁面、Tauri 的 `invoke`，也讀不到其他插件或主程式的資料（例如翻譯 API Key）。
- 插件頁面的 Content-Security-Policy 預設禁止所有網路連線；只有宣告 `network` 的插件可以連 `https://`。
- 插件只能透過上面的 API 做事，Dock 每次都會檢查權限；插件無法冒充其他插件。
- 雖然有隔離，仍建議**只安裝你信任的插件**：例如有 `clipboard` 和 `network` 權限的插件，技術上可以把剪貼簿內容傳到網路上。

### 外觀皮膚的規則

- 同一時間只有一個插件的皮膚生效；插件**停用或移除**時恢復預設外觀。
- 皮膚跟著設定檔走（每組設定檔可以有不同皮膚）。
- 皮膚只能改外觀：顏色要是 `#rrggbb`、字型名稱只能有文字和逗號；進階 CSS 不能載入外部資源。

### 翻譯風格的規則

- 同一時間只有一個插件的風格生效（後設定的取代先設定的）。插件**停用或移除**時，它設定的風格會自動取消。
- 只有 AI 引擎（「AI 翻譯（OpenAI 相容）」、「Google Gemini」、「Claude」）會套用；Google、DeepL 等一般引擎沒辦法接受指示，會照常翻譯。
- 英文詞比對時會對齊單字：2 個字母以下要整個單字（`GG` 不會比對到 `eggs`），3 個字母以上允許字尾（`nerf` 會比對到 `nerfed`）。

## 範例

- [skins.js](skins.js)：**外觀皮膚**：6 款皮膚一鍵切換、自訂顏色、匯入／匯出（theme、clipboard）
- [slang-core.js](slang-core.js)：**翻譯品質核心**（俚語模式）：情境詞庫包（二次元/動漫、歐美遊戲圈、Reddit/推特迷因、日文網路流行語）+ 可編輯的 AI 潤飾提示詞（style）
- [clipboard-translate.js](clipboard-translate.js)：剪貼簿翻譯（translate、clipboard）
- [overlay-toggle.js](overlay-toggle.js)：遮罩快速切換，沒有畫面（overlay）
- [sticky-note.js](sticky-note.js)：便利貼，自動儲存（不需權限）
