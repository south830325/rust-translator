fn main() {
    // 版本編號由 GitHub Actions 設定；改變時要重新編譯
    println!("cargo:rerun-if-env-changed=BUILD_ID");
    tauri_build::build()
}
