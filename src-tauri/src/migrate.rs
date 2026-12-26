//! 舊版的程式識別碼是範本的 com.example.rust-translator；識別碼決定設定存在哪個資料夾，
//! 換成正式的之後，第一次啟動時把舊資料夾（設定、離線模型、辭典、記錄）改名搬過來。

use std::path::Path;

const OLD: &str = "com.example.rust-translator";

/// 把 base/OLD 改名成 base/new；沒有舊的、或新的已經存在就不動
fn move_dir(base: &Path, new: &str) -> std::io::Result<()> {
    let (from, to) = (base.join(OLD), base.join(new));
    if !from.is_dir() || to.exists() {
        return Ok(());
    }
    std::fs::rename(from, to)
}

/// 要在建立任何視窗之前呼叫（視窗一開，WebView 就會在新位置建立空的設定）
#[cfg(windows)]
pub fn run(new: &str) {
    use windows::{
        core::{w, HSTRING},
        Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK},
    };
    for var in ["LOCALAPPDATA", "APPDATA"] {
        let Some(base) = std::env::var_os(var) else {
            continue;
        };
        // 舊版剛關閉時檔案可能還被占用，等一下再試
        let mut result = Ok(());
        for _ in 0..20 {
            result = move_dir(Path::new(&base), new);
            if result.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if let Err(e) = result {
            // 不能繼續：繼續會用空白設定啟動，之後就不會再搬了
            let text = format!(
                "新版要把你原本的設定搬到新位置，但檔案正被使用。\n\n請先結束舊版 Mask Translator（Dock 最下面的電源圖示），再重新開啟。\n\n（{e}）"
            );
            unsafe {
                MessageBoxW(
                    None,
                    &HSTRING::from(text),
                    w!("Mask Translator"),
                    MB_OK | MB_ICONWARNING,
                );
            }
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
pub fn run(new: &str) {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    for dir in [".local/share", ".config", ".cache"] {
        let _ = move_dir(&Path::new(&home).join(dir), new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_old_data_once_and_never_overwrites() {
        let base = std::env::temp_dir().join(format!("mt-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let old = base.join(OLD);
        std::fs::create_dir_all(old.join("EBWebView")).unwrap();
        std::fs::write(old.join("EBWebView/a"), "設定").unwrap();
        move_dir(&base, "new.id").unwrap();
        assert!(!old.exists());
        let moved = base.join("new.id/EBWebView/a");
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "設定");
        // 新的已經有資料：舊的留著，不覆蓋
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("b"), "舊").unwrap();
        move_dir(&base, "new.id").unwrap();
        assert!(old.join("b").exists() && moved.exists());
        // 全新安裝：什麼都不做
        move_dir(&base.join("none"), "new.id").unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }
}
