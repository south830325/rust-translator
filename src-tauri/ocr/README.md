# 內建 OCR（Tesseract）

這個資料夾會被打包進安裝檔（tauri.conf.json 的 `bundle.resources`）。
GitHub Actions 編譯時會放進：

- `tesseract/`：tesseract.exe 和它**真的會載入**的 DLL（UB Mannheim 的 Windows 版；腳本會讀 exe 的匯入表找出需要的 DLL，訓練工具才用得到的不放）
- `tessdata/`：語言資料
  - 高準確度（tessdata_best）：`chi_tra`（繁中）、`chi_sim`（簡中）、`jpn`（日文）
  - 快速版（tessdata_fast）：`eng`（英文）、`deu`（德文）、`fra`（法文）、`spa`（西班牙文）

這兩個資料夾很大，不放進 git（見 .gitignore）。自己在電腦上編譯時，執行
`scripts/fetch-ocr.ps1`（Windows）就會下載好。
