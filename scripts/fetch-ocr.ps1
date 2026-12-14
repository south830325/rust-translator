# 下載內建 OCR：Tesseract 執行檔 + 7 種語言資料，放到 src-tauri/ocr/（打包時會一起放進安裝檔）
# GitHub Actions 編譯時會自動執行；自己在 Windows 上編譯時，用 PowerShell 執行一次：
#   ./scripts/fetch-ocr.ps1
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # 不顯示進度條，下載快很多

$root = Split-Path -Parent $PSScriptRoot
$ocr = Join-Path $root "src-tauri/ocr"
$binDir = Join-Path $ocr "tesseract"
$dataDir = Join-Path $ocr "tessdata"
New-Item -ItemType Directory -Force $binDir, $dataDir | Out-Null

# ---------- 1. Tesseract 執行檔（UB Mannheim 的 Windows 版）----------
$installed = "C:\Program Files\Tesseract-OCR"
if (-not (Test-Path "$installed\tesseract.exe")) {
    if (Get-Command choco -ErrorAction SilentlyContinue) {
        Write-Host "用 Chocolatey 安裝 Tesseract…"
        choco install tesseract -y --no-progress | Out-Host
    } elseif (Get-Command winget -ErrorAction SilentlyContinue) {
        Write-Host "用 winget 安裝 Tesseract…"
        winget install --id UB-Mannheim.TesseractOCR -e --silent --accept-package-agreements --accept-source-agreements | Out-Host
    }
}
if (-not (Test-Path "$installed\tesseract.exe")) {
    throw "找不到 Tesseract：請先安裝 https://github.com/UB-Mannheim/tesseract/wiki 再執行這個腳本"
}
# 只需要 tesseract.exe 和它的 DLL（不要訓練工具、說明文件、內附的語言資料）
Copy-Item "$installed\tesseract.exe" $binDir -Force
Copy-Item "$installed\*.dll" $binDir -Force

# ---------- 2. 語言資料 ----------
# 中文、日文用高準確度版（tessdata_best）；英、德、法、西用快速版（tessdata_fast），拉丁字母已經很準
$langs = @(
    @{ name = "chi_tra"; repo = "tessdata_best" },
    @{ name = "chi_sim"; repo = "tessdata_best" },
    @{ name = "jpn";     repo = "tessdata_best" },
    @{ name = "eng";     repo = "tessdata_fast" },
    @{ name = "deu";     repo = "tessdata_fast" },
    @{ name = "fra";     repo = "tessdata_fast" },
    @{ name = "spa";     repo = "tessdata_fast" }
)
foreach ($l in $langs) {
    $file = Join-Path $dataDir "$($l.name).traineddata"
    if (Test-Path $file) { continue }
    $url = "https://github.com/tesseract-ocr/$($l.repo)/raw/main/$($l.name).traineddata"
    Write-Host "下載 $($l.name)（$($l.repo)）…"
    for ($i = 1; $i -le 3; $i++) {
        try { Invoke-WebRequest $url -OutFile $file; break }
        catch { if ($i -eq 3) { throw }; Start-Sleep -Seconds 5 }
    }
}

# ---------- 3. 檢查：用內建的執行檔列出語言 ----------
$list = & (Join-Path $binDir "tesseract.exe") --tessdata-dir $dataDir --list-langs 2>&1
Write-Host ($list -join "`n")
foreach ($l in $langs) {
    if (-not ($list -match "^$($l.name)$")) { throw "內建 Tesseract 讀不到語言 $($l.name)" }
}
$size = (Get-ChildItem $ocr -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ("內建 OCR 準備好了：{0:N0} MB" -f $size)
