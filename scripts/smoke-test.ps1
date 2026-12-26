# 真的把編譯好的程式打開，檢查：舊版設定有搬到新位置、程式沒有當掉、重複開啟只會有一份
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path "src-tauri/target/release/mask-translator.exe").Path
$old = "com.example.rust-translator"
$new = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).identifier
foreach ($base in $env:LOCALAPPDATA, $env:APPDATA) {
    Remove-Item "$base\$new" -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force "$base\$old\keep" | Out-Null
    Set-Content "$base\$old\keep\marker.txt" "舊設定"
}
$first = Start-Process $exe -PassThru
Start-Sleep 15
if ($first.HasExited) { throw "程式啟動後就結束了（代碼 $($first.ExitCode)）" }
foreach ($base in $env:LOCALAPPDATA, $env:APPDATA) {
    if (-not (Test-Path "$base\$new\keep\marker.txt")) { throw "設定沒有搬到 $base\$new" }
    if (Test-Path "$base\$old") { throw "舊資料夾還在：$base\$old" }
}
if (-not (Test-Path "$env:LOCALAPPDATA\$new\EBWebView")) { throw "WebView 沒有使用新位置" }
Write-Host "✓ 舊設定已搬到 $new，程式正常執行"

Start-Process $exe
Start-Sleep 6
$count = @(Get-Process mask-translator).Count
if ($count -ne 1) { throw "重複開啟後有 $count 份在執行" }
Write-Host "✓ 重複開啟只有一份"

$log = "$env:LOCALAPPDATA\$new\logs\mask-translator.log"
if (Test-Path $log) { Get-Content $log -Encoding utf8 | Write-Host; if (Select-String -Path $log -Pattern "ERROR|PANIC" -Quiet) { throw "啟動時有錯誤記錄" } }
Stop-Process -Name mask-translator -Force
