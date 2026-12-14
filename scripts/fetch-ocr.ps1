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
# 只複製 tesseract.exe「真的會載入」的 DLL：讀 exe 的匯入表，一層一層找下去。
# 安裝資料夾裡很多 DLL 只有訓練工具（字型繪製、圖形庫…）才用得到，辨識用不到，不放進安裝檔。

# 讀 PE 檔的匯入表（一般匯入 + 延遲載入），回傳 DLL 名稱
function Get-PeImports([string]$path) {
    $b = [IO.File]::ReadAllBytes($path)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    $nSec = [BitConverter]::ToUInt16($b, $pe + 6)
    $optSize = [BitConverter]::ToUInt16($b, $pe + 20)
    $opt = $pe + 24
    $dd = if ([BitConverter]::ToUInt16($b, $opt) -eq 0x20b) { $opt + 112 } else { $opt + 96 }
    $secs = $opt + $optSize
    function Off([uint32]$rva) {
        for ($i = 0; $i -lt $nSec; $i++) {
            $sh = $secs + 40 * $i
            $va = [BitConverter]::ToUInt32($b, $sh + 12)
            $vs = [Math]::Max([BitConverter]::ToUInt32($b, $sh + 8), [BitConverter]::ToUInt32($b, $sh + 16))
            if ($rva -ge $va -and $rva -lt $va + $vs) { return $rva - $va + [BitConverter]::ToUInt32($b, $sh + 20) }
        }
        return -1
    }
    function Str([uint32]$rva) {
        $o = Off $rva; if ($o -lt 0) { return $null }
        $e = $o; while ($b[$e] -ne 0) { $e++ }
        return [Text.Encoding]::ASCII.GetString($b, $o, $e - $o)
    }
    $names = @()
    $imp = [BitConverter]::ToUInt32($b, $dd + 8)          # 資料目錄 1：匯入表
    if ($imp) {
        $o = Off $imp
        while ($o -ge 0) {
            $nameRva = [BitConverter]::ToUInt32($b, $o + 12)
            if ($nameRva -eq 0) { break }
            $names += Str $nameRva; $o += 20
        }
    }
    $dly = [BitConverter]::ToUInt32($b, $dd + 13 * 8)     # 資料目錄 13：延遲載入
    if ($dly) {
        $o = Off $dly
        while ($o -ge 0) {
            $nameRva = [BitConverter]::ToUInt32($b, $o + 4)
            if ($nameRva -eq 0) { break }
            $names += Str $nameRva; $o += 32
        }
    }
    return $names | Where-Object { $_ }
}

$needed = @{}
$queue = [Collections.Generic.Queue[string]]::new()
$queue.Enqueue("$installed\tesseract.exe")
while ($queue.Count) {
    foreach ($dll in Get-PeImports $queue.Dequeue()) {
        $file = Join-Path $installed $dll                 # 只管 Tesseract 自己帶的 DLL；Windows 系統 DLL 不用帶
        $key = $dll.ToLower()
        if ((Test-Path $file) -and -not $needed.ContainsKey($key)) {
            $needed[$key] = $file
            $queue.Enqueue($file)
        }
    }
}
Copy-Item "$installed\tesseract.exe" $binDir -Force
foreach ($f in $needed.Values) { Copy-Item $f $binDir -Force }
$all = (Get-ChildItem "$installed\*.dll" | Measure-Object Length -Sum)
$kept = (Get-ChildItem "$binDir\*.dll" | Measure-Object Length -Sum)
Write-Host ("DLL：安裝資料夾 {0} 個 {1:N0} MB → 實際需要 {2} 個 {3:N0} MB" -f $all.Count, ($all.Sum / 1MB), $kept.Count, ($kept.Sum / 1MB))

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

# ---------- 3. 檢查 ----------
# 3a. 列出語言
$list = & (Join-Path $binDir "tesseract.exe") --tessdata-dir $dataDir --list-langs 2>&1
Write-Host ($list -join "`n")
foreach ($l in $langs) {
    if (-not ($list -match "^$($l.name)$")) { throw "內建 Tesseract 讀不到語言 $($l.name)" }
}
# 3b. 真的辨識一張圖：用精簡後的 DLL 跑英文、繁中、日文，少了任何 DLL 都會在這裡失敗
Add-Type -AssemblyName System.Drawing
$img = Join-Path ([IO.Path]::GetTempPath()) "mt-ocr-check.png"
$bmp = New-Object Drawing.Bitmap 900, 260
$g = [Drawing.Graphics]::FromImage($bmp)
$g.Clear([Drawing.Color]::White)
$g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$font = New-Object Drawing.Font("Microsoft JhengHei", 40)
$g.DrawString("Hello World", $font, [Drawing.Brushes]::Black, 20, 10)
$g.DrawString("繁體中文測試", $font, [Drawing.Brushes]::Black, 20, 90)
$g.DrawString("日本語テスト", (New-Object Drawing.Font("Yu Gothic", 40)), [Drawing.Brushes]::Black, 20, 170)
$bmp.Save($img, [Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()
$out = & (Join-Path $binDir "tesseract.exe") $img stdout --tessdata-dir $dataDir -l "eng+chi_tra+jpn" --psm 6 -c tessedit_create_tsv=1 -c tessedit_create_txt=0 2>&1
if ($LASTEXITCODE -ne 0) { throw "精簡後的 Tesseract 執行失敗：$out" }
$text = (($out | ForEach-Object { ($_ -split "`t")[-1] }) -join "")
Write-Host "辨識測試：$text"
# 少了 DLL 的話整個 tesseract 都跑不起來，所以英文辨識得出來就代表 DLL 完整；
# 中日文只提醒（編譯伺服器不一定有中日文字型可以畫測試圖）。三個語言模型都要能載入（上面的結束碼）
if ($text -notmatch "Hello") { throw "辨識測試失敗：英文辨識不到（DLL 可能不完整）" }
foreach ($want in @("繁體", "日本")) {
    if ($text -notmatch [regex]::Escape($want)) { Write-Host "提醒：測試圖裡的「$want」沒辨識到（可能是伺服器缺字型）" }
}

# 3c. 大小清單
Get-ChildItem $ocr -Recurse -File | Sort-Object Length -Descending |
    ForEach-Object { "{0,8:N1} MB  {1}" -f ($_.Length / 1MB), $_.FullName.Substring($ocr.Length + 1) } | Write-Host
$size = (Get-ChildItem $ocr -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
Write-Host ("內建 OCR 準備好了：{0:N0} MB" -f $size)
