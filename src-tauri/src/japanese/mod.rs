//! 日文學習工具：假名注音（Windows 內建 JapanesePhoneticAnalyzer）和查詞（JMdict 辭典）。

pub mod deinflect;
pub mod dict;

use dict::{Dict, Hit};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

// ---------- 假名注音 ----------

/// 一段文字和它的注音；r 空字串 = 不用注音（假名、標點、英數）
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Part {
    pub t: String,
    pub r: String,
}

/// 一個詞：原文和拆好的注音（送假名不會重複注音）
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub parts: Vec<Part>,
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{f900}'..='\u{faff}' | '々' | '〆' | 'ヶ')
}

/// 片假名 → 平假名（比對送假名用）
fn hira(c: char) -> char {
    match c {
        'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

/// 把「食べる／たべる」拆成 [食(た)][べる]：頭尾相同的假名不注音
pub fn split_ruby(text: &str, yomi: &str) -> Vec<Part> {
    let plain = |t: &str| {
        vec![Part {
            t: t.into(),
            r: String::new(),
        }]
    };
    if !text.chars().any(is_kanji) || yomi.is_empty() {
        return plain(text);
    }
    let t: Vec<char> = text.chars().collect();
    let y: Vec<char> = yomi.chars().collect();
    let mut head = 0;
    while head < t.len() && head < y.len() && !is_kanji(t[head]) && hira(t[head]) == hira(y[head]) {
        head += 1;
    }
    let mut tail = 0;
    while tail < t.len() - head
        && tail < y.len() - head
        && !is_kanji(t[t.len() - 1 - tail])
        && hira(t[t.len() - 1 - tail]) == hira(y[y.len() - 1 - tail])
    {
        tail += 1;
    }
    let s = |v: &[char]| v.iter().collect::<String>();
    let mid_t = s(&t[head..t.len() - tail]);
    let mid_y = s(&y[head..y.len() - tail]);
    let mut out = Vec::new();
    if head > 0 {
        out.push(Part {
            t: s(&t[..head]),
            r: String::new(),
        });
    }
    if mid_y.is_empty() || mid_t == mid_y {
        out.push(Part {
            t: mid_t,
            r: String::new(),
        });
    } else {
        out.push(Part { t: mid_t, r: mid_y });
    }
    if tail > 0 {
        out.push(Part {
            t: s(&t[t.len() - tail..]),
            r: String::new(),
        });
    }
    out
}

/// Windows 的分析器一次最多處理 100 個字；在換行、標點附近切開
fn chunks(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut n = 0;
    for c in text.chars() {
        cur.push(c);
        n += 1;
        let soft = matches!(
            c,
            '\n' | '。' | '、' | '！' | '？' | '!' | '?' | '」' | '』' | ' ' | '　'
        );
        if n >= max || (soft && n >= max * 3 / 4) || c == '\n' {
            out.push(std::mem::take(&mut cur));
            n = 0;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[tauri::command]
pub async fn jp_furigana(text: String) -> Result<Vec<Word>, String> {
    let text: String = text.chars().take(5000).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        for chunk in chunks(&text, 90) {
            for (display, yomi) in platform::analyze(&chunk)? {
                let parts = split_ruby(&display, &yomi);
                out.push(Word {
                    text: display,
                    parts,
                });
            }
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
mod platform {
    use windows::{core::HSTRING, Globalization::JapanesePhoneticAnalyzer};

    /// [(原文, 讀音)]：Windows 已經把句子切成一個個詞
    pub fn analyze(text: &str) -> Result<Vec<(String, String)>, String> {
        let werr = |e: windows::core::Error| format!("假名注音失敗：{}", e.message());
        let words = JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(text)).map_err(werr)?;
        let mut out = Vec::new();
        for w in &words {
            out.push((
                w.DisplayText().map_err(werr)?.to_string(),
                w.YomiText().map_err(werr)?.to_string(),
            ));
        }
        Ok(out)
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn analyze(_: &str) -> Result<Vec<(String, String)>, String> {
        Err("假名注音需要 Windows".into())
    }
}

// ---------- 辭典 ----------

/// 官方下載點（EDRDG，只用加密連線）；第一個失敗就試第二個
const SOURCES: &[&str] = &[
    "https://www.edrdg.org/pub/Nihongo/JMdict_e.gz",
    "https://ftp.edrdg.org/pub/Nihongo/JMdict_e.gz",
];
const FILE: &str = "jmdict.tsv";

#[derive(Default)]
pub struct DictState {
    dict: Mutex<Option<Arc<Dict>>>,
    installing: Mutex<bool>,
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    let d = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("dict");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

#[derive(Serialize)]
pub struct DictStatus {
    installed: bool,
    bytes: u64,
}

#[tauri::command]
pub fn dict_status(app: AppHandle) -> Result<DictStatus, String> {
    let p = dir(&app)?.join(FILE);
    let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    Ok(DictStatus {
        installed: bytes > 0,
        bytes,
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    done: u64,
    total: u64,
    /// download / build / done / error
    phase: &'static str,
    message: String,
}

fn progress(app: &AppHandle, done: u64, total: u64, phase: &'static str, message: &str) {
    let _ = app.emit(
        "dict-progress",
        Progress {
            done,
            total,
            phase,
            message: message.into(),
        },
    );
}

async fn download(app: &AppHandle) -> Result<Vec<u8>, String> {
    let mut last_err = String::new();
    for url in SOURCES {
        let res = crate::translator::http()
            .get(*url)
            .timeout(Duration::from_secs(900))
            .send()
            .await;
        let mut res = match res {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = format!("下載失敗（{}）", r.status());
                continue;
            }
            Err(e) => {
                last_err = format!("下載失敗：{e}");
                continue;
            }
        };
        let total = res.content_length().unwrap_or(0);
        let mut buf = Vec::with_capacity(total as usize);
        let mut last = 0u64;
        while let Some(chunk) = res.chunk().await.map_err(|e| format!("下載中斷：{e}"))? {
            buf.extend_from_slice(&chunk);
            let now = buf.len() as u64;
            if now - last > 256 * 1024 {
                last = now;
                progress(app, now, total, "download", "");
            }
        }
        return Ok(buf);
    }
    Err(last_err)
}

async fn install(app: &AppHandle) -> Result<usize, String> {
    let gz = download(app).await?;
    progress(app, 0, 0, "build", "");
    let target = dir(app)?.join(FILE);
    let (dict, tsv) =
        tauri::async_runtime::spawn_blocking(move || -> Result<(Dict, String), String> {
            let xml = crate::offline::decompress(gz)?;
            let xml = String::from_utf8(xml).map_err(|_| "辭典檔案格式不對".to_string())?;
            let entries = dict::parse_jmdict(&xml);
            if entries.len() < 10_000 {
                return Err("辭典檔案不完整，請稍後再試".into());
            }
            let tsv = dict::to_tsv(&entries);
            Ok((Dict::new(entries), tsv))
        })
        .await
        .map_err(|e| e.to_string())??;
    // 先寫暫存檔再改名，避免寫到一半當掉留下壞檔
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, tsv).map_err(|e| format!("儲存辭典失敗：{e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("儲存辭典失敗：{e}"))?;
    let n = dict.len();
    *app.state::<DictState>().dict.lock().unwrap() = Some(Arc::new(dict));
    Ok(n)
}

/// 下載並建立辭典（約 10 MB 下載），完成後回傳條目數
#[tauri::command]
pub async fn dict_install(app: AppHandle, state: State<'_, DictState>) -> Result<usize, String> {
    {
        let mut busy = state.installing.lock().unwrap();
        if *busy {
            return Err("辭典正在下載中".into());
        }
        *busy = true;
    }
    let result = install(&app).await;
    *state.installing.lock().unwrap() = false;
    match &result {
        Ok(n) => progress(&app, 0, 0, "done", &format!("{n}")),
        Err(e) => progress(&app, 0, 0, "error", e),
    }
    result
}

#[tauri::command]
pub fn dict_delete(app: AppHandle, state: State<'_, DictState>) -> Result<(), String> {
    *state.dict.lock().unwrap() = None;
    let p = dir(&app)?.join(FILE);
    if p.exists() {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 取得已載入的辭典；第一次查詢時才從檔案載入
async fn loaded(app: &AppHandle) -> Result<Arc<Dict>, String> {
    let state = app.state::<DictState>();
    if let Some(d) = state.dict.lock().unwrap().clone() {
        return Ok(d);
    }
    let p = dir(app)?.join(FILE);
    if !p.exists() {
        return Err("NO_DICT".into());
    }
    let d = tauri::async_runtime::spawn_blocking(move || -> Result<Dict, String> {
        let tsv = std::fs::read_to_string(p).map_err(|e| format!("讀取辭典失敗：{e}"))?;
        Ok(Dict::new(dict::from_tsv(&tsv)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let d = Arc::new(d);
    *state.dict.lock().unwrap() = Some(d.clone());
    Ok(d)
}

/// 查 text 開頭的詞。沒裝辭典時回傳錯誤 "NO_DICT"（前端會顯示下載按鈕）
#[tauri::command]
pub async fn dict_lookup(app: AppHandle, text: String) -> Result<Vec<Hit>, String> {
    let d = loaded(&app).await?;
    Ok(d.lookup(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: &str, r: &str) -> Part {
        Part {
            t: t.into(),
            r: r.into(),
        }
    }

    #[test]
    fn ruby_skips_okurigana() {
        assert_eq!(
            split_ruby("食べる", "たべる"),
            vec![p("食", "た"), p("べる", "")]
        );
        assert_eq!(
            split_ruby("お茶", "おちゃ"),
            vec![p("お", ""), p("茶", "ちゃ")]
        );
        assert_eq!(
            split_ruby("日本語", "にほんご"),
            vec![p("日本語", "にほんご")]
        );
        assert_eq!(split_ruby("です", "です"), vec![p("です", "")]);
        assert_eq!(split_ruby("テレビ", "てれび"), vec![p("テレビ", "")]);
        assert_eq!(split_ruby("、", ""), vec![p("、", "")]);
    }

    #[test]
    fn chunks_are_short() {
        let text = "あ".repeat(250);
        let c = chunks(&text, 90);
        assert!(c.iter().all(|s| s.chars().count() <= 90));
        assert_eq!(c.concat(), text);
        assert_eq!(chunks("一行目\n二行目", 90), vec!["一行目\n", "二行目"]);
    }
}
