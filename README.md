# 🦀 Mask Translator

用 **Rust + Tauri 2** 寫的桌面翻譯軟件模板。介面用原生 HTML/CSS/JS（不需要 Node.js），翻譯邏輯全部在 Rust 端。

## 下載（Windows）

到 GitHub 專案的 **Actions** → 最新一次綠色 ✓ 的「編譯 Windows 版」→ 頁面最下面 **Artifacts**：

| 下載 | 內容 | 誰需要 |
|---|---|---|
| **1-安裝檔-setup** | `Mask Translator_x.x.x_x64-setup.exe` | 一般使用者（建議） |
| 2-免安裝版-portable | `mask-translator.exe` + `ocr` 資料夾（兩個要放在一起） | 不想安裝、放隨身碟 |
| 3-msi | `.msi` 安裝檔 | 公司用群組原則大量部署 |

三個功能完全一樣，只要下載其中一個。

## 專案結構

```
rust-translator/
├── src/                      # 前端介面
│   ├── index.html / styles.css / main.js        # 主視窗（翻譯）
│   ├── overlay.html / overlay.css / overlay.js  # 工作區域遮罩視窗
│   ├── dock.html / dock.css / dock.js           # 右側懸浮 Dock 控制台
│   └── plugins.js                               # Dock 插件系統（隔離執行、權限檢查）
├── plugins/                  # 插件開發說明與範例插件
└── src-tauri/                # Rust 後端
    ├── Cargo.toml
    ├── tauri.conf.json       # 視窗大小、App 名稱、打包設定
    ├── capabilities/         # 權限設定
    └── src/
        ├── main.rs
        ├── lib.rs            # #[tauri::command] translate / list_engines
        ├── overlay.rs        # 遮罩視窗：顯示、隱藏、點擊穿透
        ├── dock.rs           # 右側 Dock：擺放位置、滑鼠偵測（透明區域點擊穿透）
        ├── ocr.rs            # 區域擷取 + 文字辨識（Windows 內建 OCR / Tesseract）
        └── translator/
            ├── mod.rs           # Translator trait、引擎清單 registry()
            ├── google_free.rs   # Google 翻譯（免費、非官方介面）
            ├── google_cloud.rs  # Google Cloud Translation（官方，需金鑰）
            ├── deepl.rs         # DeepL（需金鑰）
            ├── microsoft.rs     # Microsoft / Azure Translator（需金鑰）
            ├── openai.rs        # AI 翻譯：OpenAI / DeepSeek / Ollama 等相容 API
            ├── libre.rs         # LibreTranslate（開源、可自架）
            └── mymemory.rs      # MyMemory（免費）
```

## 開始使用

1. 安裝 Rust：https://rustup.rs
2. 安裝系統依賴（只有 Linux 需要；Windows/macOS 通常已內建）：
   ```bash
   # Ubuntu / Debian
   sudo apt install libwebkit2gtk-4.1-dev build-essential libssl-dev \
     libayatana-appindicator3-dev librsvg2-dev libxdo-dev
   ```
   Windows 需要 WebView2（Windows 10/11 已內建）及 Visual Studio C++ Build Tools。
3. 安裝 Tauri CLI：
   ```bash
   cargo install tauri-cli --version "^2" --locked
   ```
4. 開發模式執行：
   ```bash
   cd src-tauri
   cargo tauri dev
   ```
5. 打包成安裝檔（.msi / .dmg / .deb / .AppImage）：
   ```bash
   cargo tauri build
   ```

## 插件

Dock 的拼圖圖示可以安裝自訂插件（一個 `.js` 檔），擴充 Dock 的功能：從檔案安裝、貼上程式碼，或一鍵安裝範例（翻譯品質核心、剪貼簿翻譯、遮罩快速切換、便利貼）。

### 翻譯品質核心（俚語模式）

傳統翻譯最弱的就是俚語、迷因和遊戲黑話。這個內建範例插件：

- **情境詞庫包**：勾選領域標籤（🎌 二次元/動漫、🎮 歐美遊戲圈、🐸 Reddit/推特迷因、🇯🇵 日文網路流行語），共約 140 個詞，另外可以自訂詞庫（`原文 = 譯法`）。
- **AI 潤飾提示詞**：開啟「俚語模式」後，用 AI 引擎（「AI 翻譯（OpenAI 相容）」或「Google Gemini」）時會在後台自動附加指示（可編輯，預設「請將以下內容翻譯為台灣繁體中文，保留網路迷因、遊戲黑話與口語語氣，不要直譯」），並只附上這段文字裡真的有出現的詞。
- 主視窗頁尾會顯示「💬 俚語模式」；目前引擎不是 AI 時會提示不會生效。工作區域的翻譯也會套用（開關後會重新翻譯）。
常用的插件可以釘到 Dock 上（最多 4 個）。插件在隔離環境中執行，只能使用它宣告、而且你同意的權限。

怎麼寫插件、API 與權限說明見 [plugins/README.md](plugins/README.md)。

## 離線翻譯（本機）

翻譯引擎選「離線翻譯（本機）」：用 Mozilla 的 Bergamot 引擎和 Firefox 翻譯同一套模型，在自己的電腦上翻譯（CPU 就夠，不需要顯示卡）。

- **第一次用到才下載**：第一次翻譯某個語言組合時，自動下載翻譯引擎（約 5 MB，只要一次）和需要的模型（每組約 17–44 MB），主視窗狀態列和 Dock 會顯示下載進度。之後**不用網路**也能翻譯。
- **經由英文中轉**：Mozilla 的模型都是「某語言 ↔ 英文」，所以日文→繁中會下載「日文→英文」和「英文→繁中」兩組，翻譯時自動接起來。
- **管理**：選了離線翻譯後，按 ⚙ 會顯示這個語言組合還要下載多少，以及已下載的語言和大小，可以刪除（之後用到會再下載）。
- **安全**：模型清單和檔案都從 Mozilla 官方（Remote Settings，Firefox 也用這個）下載，每個檔案都比對 Mozilla 公布的 SHA-256，不符就丟棄。
- **限制**：品質大約是一般機器翻譯的程度，俚語模式（翻譯品質核心）不會套用；來源選「自動偵測」時會自己判斷語言（中、日、韓、英、德、法、西）。
- 檔案存在 `%APPDATA%\com.example.rust-translator\offline-mt\`。引擎和模型採用 MPL-2.0 授權（Mozilla）。

## 回報問題

遇到問題時，按主視窗右下角的 **🐞 回報問題**（或 Dock ⚙ 設定卡片最下面的「回報問題…」）：

1. 寫下發生了什麼事、怎麼重現（選填）。
2. 預設會附上**版本、系統、設定摘要（用了哪個引擎、幾個區域、哪些插件）和最近的錯誤記錄**；可以展開「預覽報告內容」看實際會送出什麼。
3. 選一種方式送出：
   - **送到 GitHub**：開瀏覽器到這個專案的 GitHub Issues，內容已填好，確認後按「Submit new issue」才會送出（需要 GitHub 帳號）。
   - **複製報告**：貼到 Discord、Email 等地方。
   - **存成檔案**：存到「下載」資料夾。

**隱私**：報告不含 API 金鑰的內容（只寫「哪些引擎有填設定」）、不含登入憑證、譯文和截圖；送出前還會自動把看起來像金鑰／token 的字串、email、路徑裡的 Windows 使用者名稱換成「已移除」。

**錯誤記錄**：程式會自動記下辨識失敗、翻譯失敗和程式例外（同一個錯誤連續出現只記 3 次），存在 `%LOCALAPPDATA%\com.example.rust-translator\logs\mask-translator.log`（超過 1 MB 會換新檔）。

## 外觀皮膚

皮膚用插件安裝：Dock 的拼圖圖示 →「範例插件」→ **🎨 外觀皮膚** → 安裝 → 開啟。

- **6 款皮膚**一鍵切換：預設、電競霓虹、和風、極簡白、賽博龐克、深夜藍。套用到翻譯視窗、Dock 和卡片、工作區域工具列、蓋在原文上的譯文。
- **自訂**：重點色、視窗背景、卡片、文字、Dock／工具列顏色、譯文效果（陰影／描邊／發光）、粗細、圓角。
- **分享**：「匯出目前皮膚」複製一段文字到剪貼簿；朋友貼到框框按「匯入…」就能用。
- 恢復原樣：點「預設」，或停用這個插件。每組設定檔可以有不同的皮膚。
- 也可以自己寫皮膚插件（`api.theme.set`，見 [plugins/README.md](plugins/README.md)）。

## 帳戶與設定檔

點 Dock 的人像圖示。

### 設定檔（不用登入）

- 每組設定檔各自保存：工作區域、翻譯引擎與語言、快捷鍵、Dock 設定、插件、俚語模式。適合「每個遊戲一組」。
- 「＋ 複製目前的設定」建立新的一組；點一下就切換（所有視窗會重新載入）；✎ 重新命名；✕ 刪除（按兩次確認）。
- 「匯出」存成 `.json` 檔，可以分享給朋友；「匯入…」加進來。匯出的檔案**不含 API 金鑰**。
- **API 金鑰所有設定檔共用**，只要填一次。

### 帳戶與雲端同步（Google / Microsoft 登入）

- 用瀏覽器登入（OAuth 2.0 + PKCE），程式拿不到你的密碼；登入憑證存在 Windows「認證管理員」。
- 同步資料存在**你自己的** Google 雲端硬碟／OneDrive 的「App 專用隱藏資料夾」（只有這個程式讀得到），不需要另外的伺服器。
- 「上傳到雲端」把全部設定檔整份上傳；另一台電腦登入同一個帳戶後按「從雲端下載」（會覆蓋本機，下載前自動備份一份到 `profilesBackup`）。
- 勾選「一起同步 API 金鑰」時，金鑰會先用**同步密碼**加密（PBKDF2-SHA256 21 萬次 + AES-256-GCM）才上傳；每台電腦輸入同一組密碼才解得開。密碼不會被儲存。

#### 申請用戶端 ID（只要做一次，免費）

Google 和 Microsoft 要求每個 App 自己申請。申請好後，有兩種用法：

- **自己用**：填到帳戶卡片的「進階：自訂用戶端 ID」。
- **發佈給別人用**：在 GitHub 專案的 **Settings → Secrets and variables → Actions** 新增 `MT_GOOGLE_CLIENT_ID`、`MT_GOOGLE_CLIENT_SECRET`、`MT_MICROSOFT_CLIENT_ID`，之後自動編譯出來的程式就內建了。

**Google**

1. 到 [Google Cloud Console](https://console.cloud.google.com/) 建立專案。
2. 「API 和服務 → 程式庫」啟用 **Google Drive API**。
3. 「OAuth 同意畫面」：使用者類型選「外部」，加入範圍 `.../auth/drive.appdata`、`openid`、`email`、`profile`。測試階段要把自己的 Gmail 加到「測試使用者」。
4. 「憑證 → 建立憑證 → OAuth 用戶端 ID」，應用程式類型選 **電腦版應用程式（Desktop app）**，取得「用戶端 ID」和「用戶端密碼」（桌面 App 的密碼不算機密，Google 官方允許放在程式裡）。

**Microsoft**

1. 到 [Azure 入口網站 → 應用程式註冊](https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade) →「新增註冊」。
2. 支援的帳戶類型選「**任何組織目錄中的帳戶及個人 Microsoft 帳戶**」。
3. 重新導向 URI 選「**公用用戶端/原生 (行動和桌面)**」，填 `http://localhost`。
4. 「API 權限」加入 Microsoft Graph 的委派權限：`User.Read`、`Files.ReadWrite.AppFolder`、`offline_access`。
5. 複製「應用程式（用戶端）識別碼」。

### 會員／付費方案

需要伺服器（驗證會員身分）和金流，目前還沒有。之後選定伺服器（例如 Supabase）再加上。

## 全域快捷鍵

在任何程式裡按都有效（遊戲、瀏覽器在前景也可以）。點 Dock 的鍵盤圖示可以自訂：點按鍵框，再按下新的組合；Backspace 清除、Esc 取消、「還原預設」回到預設值。

| 動作 | 預設 |
|---|---|
| 顯示／隱藏翻譯視窗 | Ctrl + Alt + T |
| 翻譯剪貼簿（複製文字後按，結果顯示在翻譯視窗） | Ctrl + Alt + C |
| 編輯工作區域（再按一次鎖定） | Ctrl + Alt + W |
| 鎖定／解除鎖定 | Ctrl + Alt + L |
| 顯示／隱藏遮罩 | Ctrl + Alt + H |
| 全部刷新（立刻重新辨識翻譯） | Ctrl + Alt + R |

- 組合至少要有 Ctrl、Alt、Shift 或 Win（F1~F12 可以單獨使用）；同一組不能用在兩個動作。
- 如果某組按鍵已被其他程式佔用，卡片上會標出「已被其他程式使用」，換一組即可。
- 預設避開 Ctrl + Alt + E / Q / M 和數字：德文、法文、西班牙文鍵盤的 AltGr 會用到這些組合。

## 永遠在最上層

- 主視窗、工作區域遮罩、右側 Dock 都會置頂，開其他程式也不會被蓋住
- 主視窗右上角的「📌 置頂」可以切換（預設開啟）；取消後主視窗會像一般視窗一樣被蓋住，遮罩和 Dock 仍然置頂
- 其他也設定成「永遠在最上層」的程式可能蓋過來，所以程式每 2 秒會重新宣告置頂，把自己的視窗拉回最前面；順序是主視窗 → 遮罩 → Dock（Dock 永遠在最上面）
- 限制：「獨佔全螢幕」的遊戲會直接佔用整個顯示輸出，任何置頂視窗都蓋不上去；請把遊戲改成「視窗」或「無邊框視窗」模式

## 工作中邊框提示

遮罩顯示中（編輯或鎖定）時，滑鼠碰到螢幕任一邊緣，整個螢幕外圍會亮起黃色邊框，上方中間顯示「Mask Translator 工作中 · N 個區域 · 已鎖定」；離開邊緣約 1 秒後淡出。邊框不擋滑鼠、也不會被文字辨識擷取到。在 Dock 設定卡片可以關閉或換顏色。

## 右側懸浮 Dock 控制台

程式啟動後，螢幕右側會出現一排懸浮圖示（永遠在最上層）：

| 圖示 | 功能 |
|---|---|
| 文A（藍） | 打開翻譯主視窗 |
| ⊞（橘） | 編輯工作區域；左上角紅色數字＝目前區域數 |
| 🔒（綠） | 鎖定顯示（滑鼠可穿透遮罩） |
| 👁（紫） | 顯示／隱藏遮罩 |
| ↻（粉） | 全部刷新（重新辨識翻譯所有區域） |
| ⚙（灰） | Dock 設定 |
| ⏻（黑） | 結束程式（按兩次確認） |

- 滑鼠移到 Dock 上，圖示會依距離放大（彈簧動畫），左側顯示名稱
- 右側青色指示條＝該功能啟用中
- ⚙ 設定卡片：**毛玻璃透明度**、**懸停放大強度**（1.00x–2.00x）、**自動隱藏**（滑鼠離開後收合，只留右緣一條光條；滑鼠移到螢幕最右側就會展開）
- Dock 視窗透明的部分不會擋住滑鼠：Rust 背景執行緒每 33ms 檢查滑鼠位置，只有在 Dock 上時才接收點擊
- 關閉主視窗只會隱藏它，程式繼續在 Dock 執行；要結束請按 Dock 最下面的 ⏻
- Dock 也開了 content protection，不會被工作區域的文字辨識擷取到

> 「毛玻璃」目前是半透明底色。網頁的 backdrop-filter 只能模糊視窗內的內容，模糊不到後面的桌面；要真正模糊桌面需要用系統的 Acrylic（Windows）／Vibrancy（macOS）效果。

## 工作區域遮罩

主視窗下方的「工作區域」列控制一個全螢幕、透明、永遠在最上層的遮罩視窗：

- **編輯區域**：畫面變暗，用滑鼠拖曳拉出區域，最多 20 個
  - 拖曳區域本體＝移動；拖曳 8 個白色把手＝縮放；點選後按 Delete＝刪除（區域上沒有關閉按鈕）
  - 上方工具列可以拖曳：按住最左邊的「⠿」（或工具列空白處）移到不擋路的地方，位置會記住；雙擊「⠿」回到上方中間
  - 區域名稱可以修改（前面的編號固定不能改）：雙擊標籤上的名稱，或選取區域後在下方設定列的「名稱」欄輸入；選取後按 Delete 刪除，方向鍵微調（Shift 一次 10px）
  - 工具列可設定 **顏色** 和 **透明度**：有選取區域時改那個區域，沒選取時設定新區域的預設值；「套用到全部」一次套用到所有區域
- **完成 / Esc / 鎖定顯示**：遮罩留在畫面上，但滑鼠會「穿透」，可以正常操作底下的程式
  - 鎖定後，滑鼠移進某個區域會顯示它的標籤；**拖曳標籤可以移動區域**，按標籤上的「解鎖」回到編輯模式
  - Dock 的鎖頭和主視窗的「鎖定顯示」都是開關：已鎖定時再按一次就是解除鎖定
- **標籤平時隱藏**：只有滑鼠在區域框內（或選取中）才顯示；工具列勾「常駐標籤」可以一直顯示
- **隱藏**：收起遮罩，區域會保留，下次打開還在

### 自動辨識並翻譯

選取一個區域後，工具列下方會出現該區域的設定：

| 設定 | 說明 |
|---|---|
| 自動翻譯 | 關閉／手動／每 0.5、1、2、3、5、10、30 秒／每 1 分鐘，**每個區域各自設定** |
| 辨識語言 | 預設跟隨主視窗的來源語言；不同區域可以設不同語言（例如一個日文、一個英文） |
| 顯示 | **覆蓋原文**（預設）：每一行譯文蓋在原文那一行的正上方，背景色和文字色取自原文，字體大小配合原文行高；**區塊**：譯文整塊顯示在區域裡 |
| 字級 | 區塊模式的字體大小 |
| 顯示原文 | 譯文上方同時顯示辨識到的原文 |
| 立即刷新 | 馬上重新辨識並翻譯這個區域 |

運作方式：到了刷新時間 → 擷取該區域的螢幕畫面 → OCR 辨識文字和每一行的位置 → 所有行一起翻譯（保留上下文），再依換行拆回每一行 → 每行譯文蓋在原文上。翻譯服務若合併或拆開行數，會自動改用區塊顯示。

區域的半透明遮罩顏色在翻譯時也會保持；每行譯文的底色是「原文背景色疊上遮罩顏色」，和周圍一致。

**譯文字級**：選取區域後，區域設定列的「字級」可以調整譯文大小。「覆蓋原文」模式預設「自動」（跟原文一樣大，太長會自動縮小）；選數字（10～48）就固定那個大小，底色框會跟著字變大。「區塊」模式直接是字體大小。

**遮罩樣式**：工具列可以調整顏色、透明度、**圓角**（0 = 直角，最大 60）、**毛玻璃**（0 = 關閉，最大 20，數字越大越模糊）。有選取區域時只改那一個；沒選取時設定新區域的預設值；「套用到全部」一次套用到所有區域。「底框」（預設關閉）勾選後會用遮罩顏色在四周畫一圈實線，也會跟著圓角。

**毛玻璃怎麼做的**：透明視窗沒辦法即時模糊「別的程式」的畫面，所以程式會擷取區域背後畫面的小縮圖（寬不到 100 像素，反正要模糊），模糊後當區域背景，上面再疊遮罩顏色。Windows 上每 0.35 秒更新一次，跟得上畫面變化；如果擷取時會拍到遮罩自己（見下方說明），就只在辨識時順便更新。透明度調低（20–40%）效果最明顯。

- **文字沒變就不重新翻譯**，避免浪費翻譯 API 額度
- 多個區域會排隊一個一個處理，不會同時搶 CPU
- 遮罩隱藏時暫停刷新
- 標籤上的小圓點：灰＝未啟用、綠＝自動中、黃閃＝辨識中、紅＝錯誤
- 主視窗的「全部刷新」可以在鎖定模式下手動刷新所有區域

**文字辨識引擎**（主視窗「文字辨識」選單）：

- **內建 7 種語言，不用安裝**：繁體中文、簡體中文、英文、日文、德文、法文、西班牙文的辨識資料（開源 Tesseract）直接包在安裝檔裡，裝好就能用、可以離線。
  - 中文、日文用高準確度模型；英、德、法、西用快速模型。
  - **Windows 內建 OCR**（預設引擎）：如果某個語言有裝 Windows 語言套件就用 Windows 的（比較快），沒有裝就自動改用內建的 Tesseract。
  - 主視窗的「辨識語言」列：✓ 實線 = Windows 語言套件，✓ 虛線 = 內建。想要更快，可以按「安裝 Windows 語言套件（選用）」，不裝也完全能用。
  - **免安裝版**（下載「2-免安裝版-portable」）：`mask-translator.exe` 要和旁邊的 `ocr` 資料夾放在一起。
  - 也可以自己用系統管理員 PowerShell 安裝，例如日文：`Add-WindowsCapability -Online -Name "Language.OCR~~~ja-JP~0.0.1.0"`
- **Tesseract**（所有平台）：Windows 版已內建上面 7 種語言；其他語言（例如韓文）可以自行安裝 Tesseract 與語言資料，程式會自動找到 `C:\Program Files\Tesseract-OCR`。

**遮罩不會被擷取到**：遮罩視窗開啟了 content protection，Windows 10 2004 以後擷取螢幕會直接略過遮罩。但視窗樣式改變（例如鎖定後的滑鼠穿透）時這個設定可能失效，所以每次切換模式，程式會在角落畫一個洋紅色小方塊、擷取看看：拍得到就代表沒作用，自動改成「擷取前一瞬間隱藏這個區域的譯文」，避免把自己的譯文當成原文辨識。Linux、macOS 一律用隱藏的方式。一次辨識不到文字不會馬上清掉譯文，連續 2 次才清。

區域資料存在本機（localStorage 的 `workAreas`），座標是相對於遮罩所在螢幕的 CSS 像素。上限 20 個在 `overlay.js` 的 `MAX` 常數修改。

> 平台說明：透明視窗在 Windows 10/11 和 macOS 可用（macOS 已在設定中開啟 `macOSPrivateApi`）；Linux 需要有視窗合成器（一般桌面環境都有）。

## 支援的翻譯引擎

| 引擎 | 需要設定 | 說明 |
|---|---|---|
| Google 翻譯（免費） | 無 | 非官方介面，免金鑰，但沒有服務保證，量大可能被限流 |
| Google Cloud Translation | API Key | Google 官方付費 API，每月有免費額度 |
| DeepL | API Key | 免費版 key 結尾為 `:fx` |
| Microsoft Translator | API Key、區域 | Azure Translator，每月有免費額度 |
| AI 翻譯（OpenAI 相容） | API 網址、Key、模型 | OpenAI、DeepSeek、通義千問、本機 Ollama 等 |
| Claude（Anthropic） | API Key、模型（選填） | 到 console.anthropic.com 建立 Key。模型留空 = `claude-haiku-5-5`。俚語模式也會套用 |
| 百度翻譯 | APP ID、密鑰 | 百度翻譯開放平台（fanyi-api.baidu.com）開通「通用文本翻譯」 |
| 有道翻譯 | 應用 ID、應用密鑰 | 有道智雲（ai.youdao.com）建立應用並綁定「文本翻譯」 |
| Papago | Client ID、Client Secret | NAVER Cloud Platform 開通 Papago Translation（韓文特別好） |
| 彩雲小譯 | Token | 彩雲科技開放平台申請小譯 Token（中日英很順） |
| 騰訊翻譯 | SecretId、SecretKey、地域（選填） | 騰訊雲開通「機器翻譯」；電腦時間要正確 |
| 火山翻譯 | Access Key ID、Secret Access Key | 火山引擎開通「機器翻譯」，每月前 200 萬字免費 |
| 離線翻譯（本機） | 不用 | 在自己的電腦上翻譯，不用網路、不用金鑰、文字不會送出去。見下方「離線翻譯」 |
| Google Gemini | API Key、模型（選填） | 到 [Google AI Studio](https://aistudio.google.com/) 按「Get API key」建立（有免費額度）。模型留空 = `gemini-3.8-flash`，想更快更便宜可填 `gemini-3.5-flash-lite`。俚語模式也會套用 |
| LibreTranslate | 伺服器網址 | 開源，可自架 |
| MyMemory | 無 | 免費，每日有字數上限 |

使用者在右上角下拉選單切換引擎，按 ⚙ 填寫設定。每個引擎的設定分開儲存在本機。

## 新增翻譯引擎

1. 在 `src-tauri/src/translator/` 新增檔案，實作 `Translator` trait（`name()` 和 `translate()`）
2. 在 `translator/mod.rs` 加上 `pub mod xxx;`
3. 在 `registry()` 加一筆 `EngineInfo`（顯示名稱、說明、需要哪些設定欄位）
4. 在 `build()` 的 match 加一個分支

介面上的下拉選單和設定欄位會自動從 Rust 端產生，不需要改 HTML 或 JS。

## 可以繼續做的功能

- 全域快捷鍵：選取文字後按快捷鍵翻譯（`tauri-plugin-global-shortcut`）
- 系統匣常駐、開機自動啟動
- 翻譯歷史紀錄（用 `rusqlite` 存在本機）
- 接 OpenAI / Claude 等 LLM 做更自然的翻譯
- API Key 改存到系統鑰匙圈（`keyring` crate），比 localStorage 安全
