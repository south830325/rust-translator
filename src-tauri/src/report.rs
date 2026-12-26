//! 錯誤回報：自動記錄錯誤、整理成報告（移除金鑰等機密）、開 GitHub Issue 或存成檔案。
//!
//! - 各視窗的錯誤（辨識失敗、翻譯失敗、程式例外）用 `report_log` 送進來；Rust 的 panic 也會記錄
//! - 記錄存在記憶體（最近 300 筆）和日誌檔（應用程式日誌資料夾的 mask-translator.log，超過 1 MB 就輪替）
//! - 報告裡的文字一律經過 `redact`：API 金鑰、Bearer token、email、使用者資料夾名稱都會被遮掉

use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

/// 回報問題的 GitHub 專案
const REPO: &str = "south830325/rust-translator";
const MAX_LINES: usize = 300;
const MAX_FILE: u64 = 1_000_000;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static LOG_FILE: OnceLock<PathBuf> = OnceLock::new();

/// 台北時間的時間戳（不用額外套件；只要能看出先後順序和大概時間）
fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + 8 * 3600;
    let (days, rem) = (secs / 86400, secs % 86400);
    // 1970-01-01 起算的天數 → 年月日（Howard Hinnant 的演算法）
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// 記一筆（記憶體 + 日誌檔）
pub fn log(level: &str, source: &str, message: &str) {
    let msg: String = message.chars().take(2000).collect();
    let line = format!(
        "{} [{}] {}: {}",
        now(),
        level,
        source,
        msg.replace('\n', " ⏎ ")
    );
    {
        let mut l = LOG.lock().unwrap_or_else(|e| e.into_inner());
        if l.len() >= MAX_LINES {
            l.pop_front();
        }
        l.push_back(line.clone());
    }
    if let Some(path) = LOG_FILE.get() {
        if std::fs::metadata(path)
            .map(|m| m.len() > MAX_FILE)
            .unwrap_or(false)
        {
            let _ = std::fs::rename(path, path.with_extension("old.log"));
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// 啟動時呼叫：決定日誌檔位置、攔截 panic
pub fn init(app: &AppHandle) {
    if let Ok(dir) = app.path().app_log_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = LOG_FILE.set(dir.join("mask-translator.log"));
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log("PANIC", "rust", &info.to_string());
        default(info);
    }));
    log("INFO", "app", &format!("啟動 {}", crate::build_id()));
}

// ---------- 移除機密 ----------

/// 把文字裡可能是機密的部分換成 [已移除]
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(|c: char| c.is_whitespace() || "\"'=:,;()[]{}<>".contains(c)) {
        let (core, tail) = split_tail(word);
        out.push_str(&redact_word(core));
        out.push_str(tail);
    }
    redact_user_dir(&out)
}

fn split_tail(word: &str) -> (&str, &str) {
    match word.char_indices().last() {
        Some((i, c)) if c.is_whitespace() || "\"'=:,;()[]{}<>".contains(c) => {
            (&word[..i], &word[i..])
        }
        _ => (word, ""),
    }
}

fn redact_word(w: &str) -> String {
    // email
    if let Some(at) = w.find('@') {
        if at > 0 && w[at + 1..].contains('.') && !w.contains('/') {
            return "[email 已移除]".into();
        }
    }
    let long_token = w.len() >= 24
        && w.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.~+/".contains(c))
        && w.chars().any(|c| c.is_ascii_digit())
        && w.chars().any(|c| c.is_ascii_alphabetic())
        && !w.starts_with("http");
    let known_prefix = [
        "sk-", "sk_", "AIza", "ghp_", "gho_", "xoxb-", "ya29.", "1//", "eyJ",
    ]
    .iter()
    .any(|p| w.starts_with(p) && w.len() > 12);
    if long_token || known_prefix {
        "[金鑰已移除]".into()
    } else {
        w.to_string()
    }
}

/// C:\Users\王小明\... → C:\Users\[使用者]\...（路徑裡的使用者名稱，名稱可以有空格）
fn redact_user_dir(s: &str) -> String {
    const NAME: &str = "[使用者]";
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let next = ["\\Users\\", "/Users/", "/home/"]
            .iter()
            .filter_map(|m| rest.find(m).map(|p| p + m.len()))
            .min();
        let Some(start) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        // 名稱到下一個路徑分隔符號為止；後面沒有路徑時到空白或引號為止
        let line = rest.find(['\n', '"', '⏎']).unwrap_or(rest.len());
        let end = rest[..line]
            .find(['\\', '/'])
            .filter(|&e| rest[..e].chars().count() <= 64)
            .or_else(|| rest[..line].find([' ', '\'']))
            .unwrap_or(line);
        if end > 0 {
            out.push_str(NAME);
        }
        rest = &rest[end..];
    }
}

// ---------- 指令 ----------

/// 前端送來的錯誤記錄
#[tauri::command]
pub fn report_log(level: String, source: String, message: String) {
    let level = match level.as_str() {
        "error" => "ERROR",
        "warn" => "WARN",
        _ => "INFO",
    };
    let source: String = source
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(24)
        .collect();
    log(level, &source, &message);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportInfo {
    version: String,
    os: String,
    log: Vec<String>,
    log_file: Option<String>,
}

fn os_version() -> String {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(out) = std::process::Command::new("cmd")
            .args(["/c", "ver"])
            .creation_flags(0x0800_0000)
            .output()
        {
            let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !v.is_empty() {
                return v;
            }
        }
    }
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// 報告需要的系統資訊和最近的記錄（已移除機密）
#[tauri::command]
pub fn report_info() -> ReportInfo {
    let log = LOG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .rev()
        .take(60)
        .rev()
        .map(|l| redact(l))
        .collect();
    ReportInfo {
        version: crate::build_id(),
        os: format!("{} ({})", os_version(), std::env::consts::ARCH),
        log,
        log_file: LOG_FILE.get().map(|p| redact(&p.display().to_string())),
    }
}

/// 預覽用：顯示「實際會送出」的內容（已移除機密）
#[tauri::command]
pub fn report_redact(text: String) -> String {
    redact(&text)
}

/// GitHub 新 Issue 的網址（標題、內文預先填好）；太長會截斷，避免網址超過瀏覽器上限
fn issue_url(title: &str, body: &str) -> String {
    const MAX_BODY: usize = 6000;
    let body = redact(body);
    let body: String = if body.chars().count() > MAX_BODY {
        let cut: String = body.chars().take(MAX_BODY).collect();
        format!("{cut}\n\n…（太長已截斷，完整報告請用「存成檔案」再附上）")
    } else {
        body
    };
    let title: String = redact(title).chars().take(120).collect();
    reqwest::Url::parse_with_params(
        &format!("https://github.com/{REPO}/issues/new"),
        &[
            ("title", title.as_str()),
            ("body", body.as_str()),
            ("labels", "bug"),
        ],
    )
    .expect("固定的網址")
    .to_string()
}

/// 開瀏覽器到 GitHub，Issue 已經填好；使用者確認後自己按送出
#[tauri::command]
pub fn report_open_github(title: String, body: String) -> Result<(), String> {
    open::that_detached(issue_url(&title, &body)).map_err(|e| format!("無法開啟瀏覽器：{e}"))
}

/// 存到「下載」資料夾，回傳檔案路徑
#[tauri::command]
pub fn report_save(app: AppHandle, text: String) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().desktop_dir())
        .map_err(|e| e.to_string())?;
    let stamp: String = now()
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(12)
        .collect();
    let path = dir.join(format!("Mask Translator 錯誤報告 {stamp}.txt"));
    std::fs::write(&path, redact(&text)).map_err(|e| format!("無法存檔：{e}"))?;
    let _ = open::that_detached(&dir);
    Ok(path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        let s = redact(
            "key=sk-abc123DEF456ghi789JKL012mno Authorization: Bearer ya29.a0AfH6SMBx-yz \
             mail me@example.com token \"AIzaSyA1b2C3d4E5f6G7h8I9j0K\" path C:\\Users\\王小明\\AppData x",
        );
        assert!(!s.contains("sk-abc123"), "{s}");
        assert!(!s.contains("ya29."), "{s}");
        assert!(!s.contains("me@example.com"), "{s}");
        assert!(!s.contains("AIzaSy"), "{s}");
        assert!(!s.contains("王小明"), "{s}");
        assert!(s.contains("C:\\Users\\[使用者]\\AppData"), "{s}");
        assert!(s.contains("Authorization: Bearer"), "{s}");
    }

    #[test]
    fn keeps_normal_text() {
        let s = "OCR 失敗：Tesseract 錯誤（可能缺少「jpn」語言資料） https://github.com/x/y v0.1.0 a1594ee";
        assert_eq!(redact(s), s);
    }

    #[test]
    fn issue_url_is_encoded_and_truncated() {
        let u = issue_url("翻譯失敗 sk-abc123DEF456ghi789JKL012mno", &"a".repeat(9000));
        assert!(u.starts_with("https://github.com/south830325/rust-translator/issues/new?title="));
        assert!(!u.contains("sk-abc123"));
        assert!(u.contains("labels=bug"));
        assert!(u.len() < 7000 * 3);
    }

    #[test]
    fn timestamp_looks_right() {
        let t = now();
        assert_eq!(t.len(), 19);
        assert!(t.starts_with("20"));
    }

    #[test]
    fn redacts_names_with_spaces_and_survives_any_text() {
        assert_eq!(
            redact("C:\\Users\\John Smith\\AppData\\x"),
            "C:\\Users\\[使用者]\\AppData\\x"
        );
        assert_eq!(redact("/home/ann"), "/home/[使用者]");
        // 以前這種文字會讓程式當掉
        redact("/home/ 中文字中文字中文字");
        redact("/Users/");
        redact("/home//Users/中/home/文");
    }
}
