fn main() {
    // 版本編號由 GitHub Actions 設定；改變時要重新編譯
    println!("cargo:rerun-if-env-changed=BUILD_ID");
    // 登入用的用戶端 ID（GitHub Actions 的 Secrets 帶入，見 README「帳戶與雲端同步」）
    for k in [
        "MT_GOOGLE_CLIENT_ID",
        "MT_GOOGLE_CLIENT_SECRET",
        "MT_MICROSOFT_CLIENT_ID",
    ] {
        println!("cargo:rerun-if-env-changed={k}");
    }
    tauri_build::build()
}
