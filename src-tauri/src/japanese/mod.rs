//! 日文學習工具：假名注音（Windows 內建 JapanesePhoneticAnalyzer）和查詞（JMdict 辭典）。

pub mod deinflect;
pub mod dict;

use dict::{Dict, Entry, Hit};
use serde::{Deserialize, Serialize};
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
        for (display, yomi) in platform::analyze(chunks(&text, 90))? {
            let parts = split_ruby(&display, &yomi);
            out.push(Word {
                text: display,
                parts,
            });
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
mod platform {
    use windows::{
        core::HSTRING,
        Globalization::JapanesePhoneticAnalyzer,
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED},
    };

    type Words = Vec<(String, String)>;

    fn words(chunks: &[String]) -> windows::core::Result<Words> {
        let mut out = Vec::new();
        for chunk in chunks {
            for w in &JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(chunk.as_str()))? {
                out.push((w.DisplayText()?.to_string(), w.YomiText()?.to_string()));
            }
        }
        Ok(out)
    }

    /// [(原文, 讀音)]：Windows 已經把句子切成一個個詞。
    /// 這個分析器只能在「單一執行緒單元（STA）」使用，背景執行緒池不是，所以另外開一條
    pub fn analyze(chunks: Vec<String>) -> Result<Words, String> {
        std::thread::spawn(move || {
            unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }?;
            let r = words(&chunks);
            unsafe { RoUninitialize() };
            r
        })
        .join()
        .map_err(|_| "假名注音失敗".to_string())?
        .map_err(|e| format!("假名注音失敗：{}", e.message()))
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn analyze(_: Vec<String>) -> Result<Vec<(String, String)>, String> {
        Err("假名注音需要 Windows".into())
    }
}

// ---------- 辭典 ----------

/// 主要來源：jmdict-simplified 在 GitHub 發佈的 JMdict（每週更新，附 SHA-256）
const RELEASE: &str = "https://api.github.com/repos/scriptin/jmdict-simplified/releases/latest";
/// 備用：EDRDG 官方檔案（只用加密連線；有些網路連不上）
const OFFICIAL: &str = "https://www.edrdg.org/pub/Nihongo/JMdict_e.gz";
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

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// "sha256:…"
    digest: Option<String>,
}

/// 完整英文版：jmdict-eng-<版本>.json.tgz（不是 -common、-examples）
fn pick_asset(assets: Vec<Asset>) -> Option<Asset> {
    assets.into_iter().find(|a| {
        a.name.ends_with(".tgz")
            && a.name
                .strip_prefix("jmdict-eng-")
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    })
}

type OnProgress<'a> = &'a (dyn Fn(u64, u64) + Send + Sync);

async fn fetch(url: &str, on: OnProgress<'_>) -> Result<Vec<u8>, String> {
    let mut res = crate::translator::http()
        .get(url)
        .timeout(Duration::from_secs(900))
        .send()
        .await
        .map_err(|e| format!("下載失敗：{e}"))?;
    if !res.status().is_success() {
        return Err(format!("下載失敗（{}）", res.status()));
    }
    let total = res.content_length().unwrap_or(0);
    let mut buf = Vec::new();
    let mut last = 0u64;
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("下載中斷：{e}"))? {
        buf.extend_from_slice(&chunk);
        let now = buf.len() as u64;
        if now - last > 256 * 1024 {
            last = now;
            on(now, total);
        }
    }
    Ok(buf)
}

async fn from_github(on: OnProgress<'_>) -> Result<Vec<Entry>, String> {
    let release: Release = crate::translator::http()
        .get(RELEASE)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("無法讀取辭典版本：{e}"))?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let asset = pick_asset(release.assets).ok_or("找不到辭典檔案")?;
    let data = fetch(&asset.browser_download_url, on).await?;
    if let Some(want) = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    {
        if crate::translator::sign::sha256_hex(&data) != want.to_lowercase() {
            return Err("辭典檔案驗證失敗（SHA-256 不符），已丟棄".into());
        }
    }
    on(0, 0);
    tauri::async_runtime::spawn_blocking(move || {
        let tar = crate::offline::decompress(data)?;
        dict::parse_json(dict::tar_json(&tar).ok_or("辭典檔案格式不對")?)
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn from_official(on: OnProgress<'_>) -> Result<Vec<Entry>, String> {
    let data = fetch(OFFICIAL, on).await?;
    on(0, 0);
    tauri::async_runtime::spawn_blocking(move || {
        let xml = String::from_utf8(crate::offline::decompress(data)?)
            .map_err(|_| "辭典檔案格式不對".to_string())?;
        Ok(dict::parse_jmdict(&xml))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 下載並解析辭典；on(已下載, 總大小)，(0, 0) = 下載完、正在建立
async fn load_entries(on: OnProgress<'_>) -> Result<Vec<Entry>, String> {
    let entries = match from_github(on).await {
        Ok(e) => e,
        Err(first) => from_official(on).await.map_err(|_| first)?,
    };
    if entries.len() < 10_000 {
        return Err("辭典檔案不完整，請稍後再試".into());
    }
    Ok(entries)
}

async fn install(app: &AppHandle) -> Result<usize, String> {
    let target = dir(app)?.join(FILE);
    let handle = app.clone();
    let entries = load_entries(&move |done, total| {
        let phase = if done == 0 { "build" } else { "download" };
        progress(&handle, done, total, phase, "");
    })
    .await?;
    let dict = tauri::async_runtime::spawn_blocking(move || -> Result<Dict, String> {
        // 先寫暫存檔再改名，避免寫到一半當掉留下壞檔
        let tmp = target.with_extension("tmp");
        std::fs::write(&tmp, dict::to_tsv(&entries))
            .and_then(|_| std::fs::rename(&tmp, &target))
            .map_err(|e| format!("儲存辭典失敗：{e}"))?;
        Ok(Dict::new(entries))
    })
    .await
    .map_err(|e| e.to_string())??;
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

    #[test]
    fn picks_full_english_file() {
        let a = |n: &str| Asset {
            name: n.into(),
            browser_download_url: String::new(),
            digest: None,
        };
        let got = pick_asset(vec![
            a("jmdict-all-3.6.1.json.tgz"),
            a("jmdict-eng-3.6.1.json.zip"),
            a("jmdict-eng-common-3.6.1.json.tgz"),
            a("jmdict-eng-3.6.1.json.tgz"),
        ]);
        assert_eq!(got.unwrap().name, "jmdict-eng-3.6.1.json.tgz");
    }

    // live_*：真的連網路／用 Windows 功能，只在「真機檢查」流程執行
    #[test]
    #[ignore]
    fn live_dictionary_download() {
        let e = tauri::async_runtime::block_on(from_github(&|_, _| {})).unwrap();
        println!("辭典 {} 個詞", e.len());
        assert!(e.len() > 150_000);
        let e = dict::from_tsv(&dict::to_tsv(&e));
        let d = Dict::new(e);
        for (text, word) in [
            ("食べなかった", "食べる"),
            ("勉強しました", "勉強"),
            ("行っています", "行く"),
            ("高くない", "高い"),
        ] {
            let h = d.lookup(text);
            println!(
                "{text} → {:?}",
                h.first().map(|h| (&h.word, &h.reading, &h.inflection))
            );
            assert!(h.iter().any(|h| h.word == word), "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_furigana() {
        let w = tauri::async_runtime::block_on(jp_furigana("今日は日本語を勉強しました。".into()));
        println!("{w:?}");
        let w = w.unwrap();
        let text: String = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(text, "今日は日本語を勉強しました。");
        assert!(w.iter().flat_map(|w| &w.parts).any(|p| p.r == "べんきょう"));
        // 遮罩每一行各呼叫一次：重複、多行都要正常
        for _ in 0..3 {
            let w = tauri::async_runtime::block_on(jp_furigana("灯台まで\n行く".into())).unwrap();
            println!("{w:?}");
            let text: String = w.iter().map(|w| w.text.as_str()).collect();
            assert_eq!(text.replace('\n', ""), "灯台まで行く");
        }
    }
}
