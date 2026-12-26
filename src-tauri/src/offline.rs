//! 離線翻譯（本機）：Mozilla 的 Bergamot 引擎 + Firefox 翻譯用的模型，在自己的電腦上翻譯。
//!
//! - 模型清單、引擎（WASM）都從 Mozilla 的 Remote Settings 下載（Firefox 也是從這裡下載）
//! - **第一次翻譯某個語言組合時才下載**（每組約 17–44 MB，引擎約 5 MB），存在 App 資料夾的 offline-mt/
//! - 每個檔案下載後都比對 Mozilla 公布的 SHA-256，再解壓（新版是 zstd、舊版是 gzip）
//! - 模型都是「某語言 ↔ 英文」；其他組合經由英文中轉（例如 日→英→繁中）
//! - 翻譯本身在隱藏的 engine 視窗的 Worker 裡跑（WASM），這裡負責下載、找路線、傳話

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Read,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

use crate::translator::{http, TranslateResult};

const RS: &str = "https://firefox.settings.services.mozilla.com/v1";
const CDN: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";
/// 支援的版本範圍（和 Firefox 相同的規則）：引擎 3.x、4.x；模型 1.x～3.x
const WASM_MAJOR: (u32, u32) = (3, 4);
const MODEL_MAJOR: (u32, u32) = (1, 3);

// ---------- Remote Settings 的紀錄 ----------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub hash: String,
    pub size: u64,
    pub location: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(default)]
    pub name: String,
    #[serde(default, alias = "fromLang")]
    pub source_language: String,
    #[serde(default, alias = "toLang")]
    pub target_language: String,
    #[serde(default)]
    pub file_type: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub filter_expression: Option<String>,
    #[serde(default)]
    pub decompressed_hash: Option<String>,
    pub attachment: Option<Attachment>,
}

#[derive(Deserialize)]
struct Records {
    data: Vec<Record>,
}

/// "2.0" → (2, 0, 0)；預覽版（含字母，例如 3.0a1）不要
fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    if v.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut it = v.split('.').map(|p| p.parse::<u32>().ok());
    Some((
        it.next()??,
        it.next().flatten().unwrap_or(0),
        it.next().flatten().unwrap_or(0),
    ))
}

/// 正式發佈給所有人的紀錄（沒有篩選條件、不是開發者用的變體）
fn released(r: &Record) -> bool {
    r.attachment.is_some()
        && r.filter_expression
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        && r.variant.as_deref().unwrap_or("").is_empty()
}

fn in_range(v: &str, (min, max): (u32, u32)) -> Option<(u32, u32, u32)> {
    parse_version(v).filter(|(major, _, _)| (min..=max).contains(major))
}

/// 一個語言組合要下載的檔案
#[derive(Debug, Clone)]
pub struct PairFiles {
    pub key: String,
    pub version: String,
    pub files: Vec<Record>, // model、lex、vocab（或 srcvocab + trgvocab）
}

impl PairFiles {
    pub fn bytes(&self) -> u64 {
        self.files
            .iter()
            .filter_map(|r| r.attachment.as_ref())
            .map(|a| a.size)
            .sum()
    }
}

/// 挑出某個語言方向最新、支援範圍內的模型檔
pub fn select_pair(records: &[Record], src: &str, tgt: &str) -> Option<PairFiles> {
    let cand: Vec<&Record> = records
        .iter()
        .filter(|r| r.source_language == src && r.target_language == tgt && released(r))
        .collect();
    let best = cand
        .iter()
        .filter(|r| r.file_type == "model")
        .filter_map(|r| in_range(&r.version, MODEL_MAJOR).map(|v| (v, *r)))
        .max_by_key(|(v, _)| *v)?
        .1;
    let mut files: Vec<Record> = Vec::new();
    for t in ["model", "lex", "vocab", "srcvocab", "trgvocab"] {
        if let Some(r) = cand
            .iter()
            .find(|r| r.file_type == t && r.version == best.version)
        {
            files.push((*r).clone());
        }
    }
    let has = |t: &str| files.iter().any(|r| r.file_type == t);
    if !(has("vocab") || (has("srcvocab") && has("trgvocab"))) {
        return None;
    }
    Some(PairFiles {
        key: format!("{src}-{tgt}"),
        version: best.version.clone(),
        files,
    })
}

/// 引擎（WASM）：名稱 bergamot-translator、支援範圍內最新的
pub fn select_wasm(records: &[Record]) -> Option<Record> {
    records
        .iter()
        .filter(|r| r.name == "bergamot-translator" && released(r))
        .filter_map(|r| in_range(&r.version, WASM_MAJOR).map(|v| (v, r)))
        .max_by_key(|(v, _)| *v)
        .map(|(_, r)| r.clone())
}

// ---------- 語言代碼、路線 ----------

/// 介面上的代碼 → Mozilla 的候選代碼（中文分繁簡）
fn tag_candidates(code: &str) -> Vec<&'static str> {
    match code {
        "zh-TW" => vec!["zh-Hant", "zh-TW"],
        "zh-CN" => vec!["zh-Hans", "zh", "zh-CN"],
        "en" => vec!["en"],
        "ja" => vec!["ja"],
        "ko" => vec!["ko"],
        "fr" => vec!["fr"],
        "de" => vec!["de"],
        "es" => vec!["es"],
        _ => vec![],
    }
}

pub fn lang_label(tag: &str) -> &str {
    match tag {
        "en" => "英文",
        "zh-Hant" | "zh-TW" => "繁中",
        "zh-Hans" | "zh" | "zh-CN" => "簡中",
        "ja" => "日文",
        "ko" => "韓文",
        "fr" => "法文",
        "de" => "德文",
        "es" => "西班牙文",
        other => other,
    }
}

/// 找翻譯路線：直接有模型就直接翻，否則經由英文
pub fn plan_route(records: &[Record], src: &str, tgt: &str) -> Result<Vec<PairFiles>, String> {
    let pick = |a: &str, b: &str| -> Option<PairFiles> {
        for s in tag_candidates(a) {
            for t in tag_candidates(b) {
                if let Some(p) = select_pair(records, s, t) {
                    return Some(p);
                }
            }
        }
        None
    };
    let unsupported = |c: &str| format!("離線翻譯還不支援「{}」", lang_label(c));
    if tag_candidates(src).is_empty() {
        return Err(unsupported(src));
    }
    if tag_candidates(tgt).is_empty() {
        return Err(unsupported(tgt));
    }
    if let Some(p) = pick(src, tgt) {
        return Ok(vec![p]);
    }
    if src == "en" || tgt == "en" {
        return Err(format!(
            "Mozilla 目前沒有「{}→{}」的離線模型",
            lang_label(src),
            lang_label(tgt)
        ));
    }
    let a = pick(src, "en")
        .ok_or_else(|| format!("Mozilla 目前沒有「{}→英文」的離線模型", lang_label(src)))?;
    let b = pick("en", tgt)
        .ok_or_else(|| format!("Mozilla 目前沒有「英文→{}」的離線模型", lang_label(tgt)))?;
    Ok(vec![a, b])
}

/// 來源選「自動偵測」時判斷語言（離線模型需要知道來源語言）
pub fn detect(text: &str) -> Option<&'static str> {
    let kana = text.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c));
    let hangul = text.chars().any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c));
    let han = text
        .chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count();
    if kana {
        return Some("ja");
    }
    if hangul {
        return Some("ko");
    }
    if han > 0 {
        // 常見的繁體專用字 / 簡體專用字，數一數哪邊多
        const TRAD: &str = "們這個時來說會為國過還對後學問開關與實點裡麼樣當發經頭從東見現話動長應機區電讓網認議聽";
        const SIMP: &str = "们这个时来说会为国过还对后学问开关与实点里么样当发经头从东见现话动长应机区电让网认议听";
        let t = text.chars().filter(|c| TRAD.contains(*c)).count();
        let s = text.chars().filter(|c| SIMP.contains(*c)).count();
        return Some(if s > t { "zh-CN" } else { "zh-TW" });
    }
    use whatlang::{Detector, Lang};
    let d = Detector::with_allowlist(vec![Lang::Eng, Lang::Deu, Lang::Fra, Lang::Spa]);
    Some(match d.detect_lang(text)? {
        Lang::Deu => "de",
        Lang::Fra => "fr",
        Lang::Spa => "es",
        _ => "en",
    })
}

// ---------- 下載與解壓 ----------

fn root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("offline-mt");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 只允許「字母、數字、-」的資料夾名稱（擋掉 ../ 之類）
fn safe_key(key: &str) -> Result<&str, String> {
    if !key.is_empty()
        && key.len() < 40
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        Ok(key)
    } else {
        Err("無效的模型名稱".into())
    }
}

/// 依檔頭判斷壓縮格式並解壓：zstd、gzip，或沒有壓縮
pub fn decompress(data: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    if data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        ruzstd::decoding::StreamingDecoder::new(&data[..])
            .map_err(|e| format!("解壓失敗（zstd）：{e}"))?
            .read_to_end(&mut out)
            .map_err(|e| format!("解壓失敗（zstd）：{e}"))?;
        Ok(out)
    } else if data.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(&data[..])
            .read_to_end(&mut out)
            .map_err(|e| format!("解壓失敗（gzip）：{e}"))?;
        Ok(out)
    } else {
        Ok(data)
    }
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    label: String,
    done: u64,
    total: u64,
    /// download / done / error
    phase: &'static str,
}

/// 下載一個檔案：顯示進度、比對 SHA-256、解壓
async fn fetch(
    app: &AppHandle,
    base: &str,
    r: &Record,
    label: &str,
    done_before: u64,
    total: u64,
) -> Result<Vec<u8>, String> {
    let a = r.attachment.as_ref().ok_or("紀錄沒有檔案")?;
    let mut res = http()
        .get(format!("{base}{}", a.location))
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| format!("下載失敗：{e}"))?;
    if !res.status().is_success() {
        return Err(format!("下載失敗（{}）", res.status()));
    }
    let mut buf = Vec::with_capacity(a.size as usize);
    let mut last = 0u64;
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("下載中斷：{e}"))? {
        buf.extend_from_slice(&chunk);
        let now = done_before + buf.len() as u64;
        if now - last > 512 * 1024 {
            last = now;
            let _ = app.emit(
                "offline-progress",
                Progress {
                    label: label.into(),
                    done: now,
                    total,
                    phase: "download",
                },
            );
        }
    }
    if !a.hash.is_empty() && sha256_hex(&buf) != a.hash.to_lowercase() {
        return Err(format!("檔案 {} 驗證失敗（SHA-256 不符），已丟棄", r.name));
    }
    let data = tauri::async_runtime::spawn_blocking(move || decompress(buf))
        .await
        .map_err(|e| e.to_string())??;
    if let Some(h) = r.decompressed_hash.as_deref().filter(|h| !h.is_empty()) {
        if sha256_hex(&data) != h.to_lowercase() {
            return Err(format!("檔案 {} 解壓後驗證失敗，已丟棄", r.name));
        }
    }
    Ok(data)
}

#[derive(Serialize, Deserialize)]
struct Meta {
    version: String,
    /// fileType → 原始檔名（模型檔名決定量化方式）
    files: HashMap<String, String>,
    bytes: u64,
}

// ---------- 狀態 ----------

/// 等待 engine 視窗回覆的翻譯
type Reply = oneshot::Sender<Result<Vec<String>, String>>;
/// 模型紀錄、引擎紀錄、附件網址
type Catalog = (Vec<Record>, Vec<Record>, String);

#[derive(Default)]
pub struct OfflineState {
    next: AtomicU64,
    pending: Mutex<HashMap<u64, Reply>>,
    catalog: tokio::sync::Mutex<Option<Catalog>>,
    download: tokio::sync::Mutex<()>,
}

/// 模型與引擎清單（每次啟動抓一次）
async fn catalog(state: &OfflineState) -> Result<Catalog, String> {
    let mut c = state.catalog.lock().await;
    if let Some(c) = c.as_ref() {
        return Ok(c.clone());
    }
    let get = |coll: &'static str| async move {
        let res = http()
            .get(format!("{RS}/buckets/main/collections/{coll}/records"))
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| format!("無法連到 Mozilla 下載清單（第一次使用需要網路）：{e}"))?;
        if !res.status().is_success() {
            return Err(format!("Mozilla 下載清單回應錯誤（{}）", res.status()));
        }
        res.json::<Records>()
            .await
            .map(|r| r.data)
            .map_err(|e| e.to_string())
    };
    let models = get("translations-models").await?;
    let wasm = get("translations-wasm").await?;
    // 附件網址由伺服器提供，拿不到就用預設的 CDN
    let base = async {
        let v: serde_json::Value = http()
            .get(format!("{RS}/"))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        v["capabilities"]["attachments"]["base_url"]
            .as_str()
            .map(String::from)
    }
    .await
    .unwrap_or_else(|| CDN.to_string());
    *c = Some((models, wasm, base));
    Ok(c.clone().unwrap())
}

/// 已經下載好的路線（不用連網）：直接有模型就用，否則經由英文；缺任何一段就回傳 None
pub fn local_route(root: &std::path::Path, src: &str, tgt: &str) -> Option<Vec<String>> {
    if !root.join("engine").join("meta.json").is_file() {
        return None;
    }
    let have = |a: &str, b: &str| -> Option<String> {
        for s in tag_candidates(a) {
            for t in tag_candidates(b) {
                let key = format!("{s}-{t}");
                if root.join(&key).join("meta.json").is_file() {
                    return Some(key);
                }
            }
        }
        None
    };
    if let Some(k) = have(src, tgt) {
        return Some(vec![k]);
    }
    if src == "en" || tgt == "en" {
        return None;
    }
    Some(vec![have(src, "en")?, have("en", tgt)?])
}

fn installed(dir: &std::path::Path, version: &str) -> bool {
    std::fs::read_to_string(dir.join("meta.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Meta>(&s).ok())
        .is_some_and(|m| m.version == version)
}

/// 確保引擎和路線上的模型都下載好了（只下載缺的）
async fn ensure(
    app: &AppHandle,
    state: &OfflineState,
    route: &[PairFiles],
    wasm: &Record,
    base: &str,
) -> Result<(), String> {
    let _guard = state.download.lock().await; // 同一時間只下載一份
    let root = root(app)?;
    let wasm_dir = root.join("engine");
    let mut todo: Vec<(PathBuf, String, Vec<Record>, String)> = Vec::new();
    if !installed(&wasm_dir, &wasm.version) {
        todo.push((
            wasm_dir,
            wasm.version.clone(),
            vec![wasm.clone()],
            "翻譯引擎".into(),
        ));
    }
    for p in route {
        let dir = root.join(safe_key(&p.key)?);
        if !installed(&dir, &p.version) {
            let (s, t) = p.key.split_once('-').unwrap_or((&p.key, ""));
            todo.push((
                dir,
                p.version.clone(),
                p.files.clone(),
                format!("{}→{}", lang_label(s), lang_label(t)),
            ));
        }
    }
    if todo.is_empty() {
        return Ok(());
    }
    let total: u64 = todo
        .iter()
        .flat_map(|t| &t.2)
        .filter_map(|r| r.attachment.as_ref())
        .map(|a| a.size)
        .sum();
    let label = todo
        .iter()
        .map(|t| t.3.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let mut done = 0u64;
    let result: Result<(), String> = async {
        for (dir, version, files, _) in &todo {
            let tmp = dir.with_extension("part");
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
            let mut meta = Meta {
                version: version.clone(),
                files: HashMap::new(),
                bytes: 0,
            };
            for r in files {
                let data = fetch(app, base, r, &label, done, total).await?;
                done += r.attachment.as_ref().map(|a| a.size).unwrap_or(0);
                let kind = if r.name == "bergamot-translator" {
                    "wasm"
                } else {
                    r.file_type.as_str()
                };
                std::fs::write(tmp.join(format!("{kind}.bin")), &data)
                    .map_err(|e| e.to_string())?;
                meta.bytes += data.len() as u64;
                meta.files.insert(kind.to_string(), r.name.clone());
            }
            std::fs::write(tmp.join("meta.json"), serde_json::to_vec(&meta).unwrap())
                .map_err(|e| e.to_string())?;
            // 全部成功才換上（下載到一半中斷不會留下壞掉的模型）
            let _ = std::fs::remove_dir_all(dir);
            std::fs::rename(&tmp, dir).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    .await;
    let _ = app.emit(
        "offline-progress",
        Progress {
            label,
            done,
            total,
            phase: if result.is_ok() { "done" } else { "error" },
        },
    );
    result
}

// ---------- 翻譯 ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct EngineRequest {
    id: u64,
    route: Vec<String>,
    lines: Vec<String>,
}

/// 主程式的 translate 指令遇到 engine = "offline" 時呼叫
pub async fn translate(
    app: &AppHandle,
    text: &str,
    source: &str,
    target: &str,
) -> Result<TranslateResult, String> {
    let state = app.state::<OfflineState>();
    let src = if source == "auto" {
        detect(text).ok_or("無法判斷來源語言，請在翻譯視窗選擇來源語言")?
    } else {
        source
    };
    if src == target {
        return Ok(TranslateResult {
            text: text.to_string(),
            engine: "離線翻譯".into(),
            detected_source: Some(src.into()),
        });
    }
    // 已經下載好就直接翻（離線也能用）；缺模型才連到 Mozilla 下載
    let keys = match local_route(&root(app)?, src, target) {
        Some(keys) => keys,
        None => {
            let (models, wasms, base) = catalog(&state).await?;
            let route = plan_route(&models, src, target)?;
            let wasm = select_wasm(&wasms).ok_or("找不到可用的離線翻譯引擎版本")?;
            ensure(app, &state, &route, &wasm, &base).await?;
            route.iter().map(|p| p.key.clone()).collect()
        }
    };

    let id = state.next.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    state.pending.lock().unwrap().insert(id, tx);
    let req = EngineRequest {
        id,
        route: keys.clone(),
        lines: text.lines().map(String::from).collect(),
    };
    app.emit_to("engine", "offline-translate", req)
        .map_err(|e| e.to_string())?;
    let lines = match tokio::time::timeout(Duration::from_secs(120), rx).await {
        Ok(Ok(r)) => r?,
        Ok(Err(_)) => return Err("離線翻譯引擎沒有回應".into()),
        Err(_) => {
            state.pending.lock().unwrap().remove(&id);
            return Err("離線翻譯逾時".into());
        }
    };
    Ok(TranslateResult {
        text: lines.join("\n").trim().to_string(),
        engine: format!(
            "離線翻譯（{}）",
            if keys.len() == 2 {
                "經由英文"
            } else {
                "直接"
            }
        ),
        detected_source: (source == "auto").then(|| src.to_string()),
    })
}

/// engine 視窗翻完回報
#[tauri::command]
pub fn offline_done(
    state: State<'_, OfflineState>,
    id: u64,
    lines: Option<Vec<String>>,
    error: Option<String>,
) {
    if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
        let _ = tx.send(match (lines, error) {
            (Some(l), None) => Ok(l),
            (_, e) => Err(e.unwrap_or_else(|| "離線翻譯失敗".into())),
        });
    }
}

/// engine 視窗讀模型檔（二進位，直接傳 ArrayBuffer）；key = "engine" 時讀 WASM
#[tauri::command]
pub fn offline_file(
    app: AppHandle,
    key: String,
    kind: String,
) -> Result<tauri::ipc::Response, String> {
    let kind = match kind.as_str() {
        "wasm" | "model" | "lex" | "vocab" | "srcvocab" | "trgvocab" => kind,
        _ => return Err("無效的檔案類型".into()),
    };
    let dir = root(&app)?.join(safe_key(&key)?);
    let data = std::fs::read(dir.join(format!("{kind}.bin")))
        .map_err(|_| format!("模型 {key} 的 {kind} 不存在"))?;
    Ok(tauri::ipc::Response::new(data))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    key: String,
    label: String,
    bytes: u64,
    files: HashMap<String, String>,
}

/// 已下載的語言（含引擎）
#[tauri::command]
pub fn offline_list(app: AppHandle) -> Result<Vec<Installed>, String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(root(&app)?)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let key = e.file_name().to_string_lossy().to_string();
        if key.ends_with(".part") {
            continue;
        }
        let Some(meta) = std::fs::read_to_string(e.path().join("meta.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Meta>(&s).ok())
        else {
            continue;
        };
        let label = if key == "engine" {
            "翻譯引擎".to_string()
        } else {
            let (s, t) = key.split_once('-').unwrap_or((&key, ""));
            format!("{}→{}", lang_label(s), lang_label(t))
        };
        out.push(Installed {
            key,
            label,
            bytes: meta.bytes,
            files: meta.files,
        });
    }
    out.sort_by(|a, b| (a.key != "engine", &a.label).cmp(&(b.key != "engine", &b.label)));
    Ok(out)
}

#[tauri::command]
pub fn offline_delete(app: AppHandle, key: String) -> Result<(), String> {
    let dir = root(&app)?.join(safe_key(&key)?);
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    let _ = app.emit_to("engine", "offline-unload", key);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    route: Vec<String>,
    /// 還要下載多少（位元組，壓縮後）
    download_bytes: u64,
}

/// 翻譯這個組合需要哪些模型、還要下載多少（主視窗顯示用）
#[tauri::command]
pub async fn offline_plan(
    app: AppHandle,
    state: State<'_, OfflineState>,
    source: String,
    target: String,
) -> Result<Plan, String> {
    if source == "auto" {
        return Ok(Plan {
            route: vec![],
            download_bytes: 0,
        });
    }
    let root = root(&app)?;
    let label = |k: &str| {
        let (s, t) = k.split_once('-').unwrap_or((k, ""));
        format!("{}→{}", lang_label(s), lang_label(t))
    };
    // 已經下載好就不用連網
    if let Some(keys) = local_route(&root, &source, &target) {
        return Ok(Plan {
            route: keys.iter().map(|k| label(k)).collect(),
            download_bytes: 0,
        });
    }
    let (models, wasms, _) = catalog(&state).await?;
    let route = plan_route(&models, &source, &target)?;
    let mut bytes: u64 = route
        .iter()
        .filter(|p| !installed(&root.join(&p.key), &p.version))
        .map(|p| p.bytes())
        .sum();
    if let Some(w) = select_wasm(&wasms) {
        if !installed(&root.join("engine"), &w.version) {
            bytes += w.attachment.as_ref().map(|a| a.size).unwrap_or(0);
        }
    }
    Ok(Plan {
        route: route.iter().map(|p| label(&p.key)).collect(),
        download_bytes: bytes,
    })
}

/// 已下載的模型裡有新版的：(路線檔案, 引擎紀錄, 附件網址)。沒有新版時路線是空的
async fn outdated(
    app: &AppHandle,
    state: &OfflineState,
) -> Result<(Vec<PairFiles>, Record, String), String> {
    let (models, wasms, base) = catalog(state).await?;
    let wasm = select_wasm(&wasms).ok_or("找不到可用的離線翻譯引擎版本")?;
    let root = root(app)?;
    let route = offline_list(app.clone())?
        .iter()
        .filter_map(|m| {
            // 「zh-Hans-en」也要拆對：英文一定在其中一邊
            let (s, t) = m
                .key
                .strip_suffix("-en")
                .map(|s| (s, "en"))
                .or_else(|| m.key.strip_prefix("en-").map(|t| ("en", t)))?;
            select_pair(&models, s, t)
        })
        .filter(|p| !installed(&root.join(&p.key), &p.version))
        .collect();
    Ok((route, wasm, base))
}

/// 已下載的模型和引擎有沒有新版；回傳要下載的位元組（0 = 都是最新）
#[tauri::command]
pub async fn offline_updates(
    app: AppHandle,
    state: State<'_, OfflineState>,
) -> Result<u64, String> {
    let engine = root(&app)?.join("engine");
    if !engine.join("meta.json").is_file() {
        return Ok(0);
    }
    let (route, wasm, _) = outdated(&app, &state).await?;
    let mut bytes: u64 = route.iter().map(PairFiles::bytes).sum();
    if !installed(&engine, &wasm.version) {
        bytes += wasm.attachment.as_ref().map_or(0, |a| a.size);
    }
    Ok(bytes)
}

/// 下載新版模型和引擎（使用者按「更新」才會執行）
#[tauri::command]
pub async fn offline_update(app: AppHandle, state: State<'_, OfflineState>) -> Result<(), String> {
    let (route, wasm, base) = outdated(&app, &state).await?;
    ensure(&app, &state, &route, &wasm, &base).await?;
    // 記憶體裡的舊模型丟掉，下次翻譯載入新的；引擎本身重開程式後換成新版
    for p in &route {
        let _ = app.emit_to("engine", "offline-unload", p.key.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(src: &str, tgt: &str, ft: &str, ver: &str) -> Record {
        Record {
            name: format!("{ft}.{src}{tgt}.bin"),
            source_language: src.into(),
            target_language: tgt.into(),
            file_type: ft.into(),
            version: ver.into(),
            variant: None,
            filter_expression: Some(String::new()),
            decompressed_hash: None,
            attachment: Some(Attachment {
                hash: String::new(),
                size: 10,
                location: format!("x/{src}{tgt}{ft}{ver}"),
            }),
        }
    }

    fn catalog() -> Vec<Record> {
        let mut v = Vec::new();
        for (s, t) in [
            ("ja", "en"),
            ("en", "zh-Hant"),
            ("zh-Hans", "en"),
            ("de", "en"),
            ("en", "de"),
        ] {
            for ft in ["model", "lex", "vocab"] {
                v.push(rec(s, t, ft, "2.0"));
            }
        }
        // 新版 3.x（較新）、超出範圍的 4.x、預覽版、開發者變體、只給 Nightly 的
        for ft in ["model", "lex", "srcvocab", "trgvocab"] {
            v.push(rec("ja", "en", ft, "3.1"));
            v.push(rec("ja", "en", ft, "4.0"));
        }
        v.push(rec("ja", "en", "model", "3.5a1"));
        let mut var = rec("de", "en", "model", "3.9");
        var.variant = Some("test".into());
        v.push(var);
        let mut nightly = rec("en", "de", "model", "3.9");
        nightly.filter_expression = Some("env.channel == 'nightly'".into());
        v.push(nightly);
        v
    }

    #[test]
    fn picks_newest_supported_release() {
        let c = catalog();
        let ja = select_pair(&c, "ja", "en").unwrap();
        assert_eq!(ja.version, "3.1");
        let kinds: Vec<_> = ja.files.iter().map(|r| r.file_type.as_str()).collect();
        assert_eq!(kinds, ["model", "lex", "srcvocab", "trgvocab"]);
        assert_eq!(select_pair(&c, "de", "en").unwrap().version, "2.0"); // 變體不算
        assert_eq!(select_pair(&c, "en", "de").unwrap().version, "2.0"); // Nightly 不算
    }

    #[test]
    fn routes_via_english_and_maps_chinese() {
        let c = catalog();
        let r = plan_route(&c, "ja", "zh-TW").unwrap();
        assert_eq!(
            r.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
            ["ja-en", "en-zh-Hant"]
        );
        let r = plan_route(&c, "zh-CN", "de").unwrap();
        assert_eq!(
            r.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
            ["zh-Hans-en", "en-de"]
        );
        assert_eq!(plan_route(&c, "en", "de").unwrap().len(), 1);
        assert!(plan_route(&c, "en", "ko").unwrap_err().contains("韓文"));
    }

    #[test]
    fn picks_wasm_in_range() {
        let mut w = rec("", "", "", "3.0");
        w.name = "bergamot-translator".into();
        let mut w4 = w.clone();
        w4.version = "4.2".into();
        let mut w5 = w.clone();
        w5.version = "5.0".into();
        assert_eq!(select_wasm(&[w, w4, w5]).unwrap().version, "4.2");
    }

    #[test]
    fn decompresses_gzip_zstd_and_plain() {
        use std::io::Write;
        let text = b"hello bergamot".repeat(50);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&text).unwrap();
        assert_eq!(decompress(gz.finish().unwrap()).unwrap(), text);
        // zstd：用 ruzstd 自己的編碼器壓一份
        let z = ruzstd::encoding::compress_to_vec(
            &text[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        assert!(z.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]));
        assert_eq!(decompress(z).unwrap(), text);
        assert_eq!(decompress(text.clone()).unwrap(), text);
    }

    #[test]
    fn detects_languages() {
        assert_eq!(detect("古いカギは橋の下に隠されている"), Some("ja"));
        assert_eq!(detect("열쇠는 다리 밑에 있다"), Some("ko"));
        assert_eq!(detect("這個時候我們還沒到"), Some("zh-TW"));
        assert_eq!(detect("这个时候我们还没到"), Some("zh-CN"));
        assert_eq!(
            detect("The ancient key is hidden beneath the old bridge."),
            Some("en")
        );
        assert_eq!(
            detect("Der alte Schlüssel ist unter der alten Brücke versteckt."),
            Some("de")
        );
        assert_eq!(
            detect("La vieille clé est cachée sous le vieux pont."),
            Some("fr")
        );
    }

    #[test]
    fn rejects_bad_keys() {
        assert!(safe_key("ja-en").is_ok());
        assert!(safe_key("en-zh-Hant").is_ok());
        assert!(safe_key("../etc").is_err());
        assert!(safe_key("a/b").is_err());
    }

    #[test]
    fn parses_records_json() {
        let j = r#"{"data":[{"name":"model.jaen.intgemm.alphas.bin","sourceLanguage":"ja","targetLanguage":"en",
          "fileType":"model","version":"2.0","filter_expression":"","decompressedHash":"ab",
          "attachment":{"hash":"cd","size":123,"location":"main-workspace/translations-models/x.bin","filename":"x","mimetype":"application/octet-stream"}},
          {"name":"old","fromLang":"de","toLang":"en","fileType":"vocab","version":"1.0","attachment":{"hash":"","size":1,"location":"y"}}]}"#;
        let r: Records = serde_json::from_str(j).unwrap();
        assert_eq!(r.data[0].source_language, "ja");
        assert_eq!(r.data[1].source_language, "de"); // 舊欄位名稱 fromLang
        assert_eq!(r.data[0].attachment.as_ref().unwrap().size, 123);
    }

    #[test]
    fn local_route_works_without_network() {
        let dir = std::env::temp_dir().join(format!("mt-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mk = |k: &str| {
            std::fs::create_dir_all(dir.join(k)).unwrap();
            std::fs::write(dir.join(k).join("meta.json"), "{}").unwrap();
        };
        mk("ja-en");
        mk("en-zh-Hant");
        assert_eq!(local_route(&dir, "ja", "zh-TW"), None); // 引擎還沒下載
        mk("engine");
        assert_eq!(
            local_route(&dir, "ja", "zh-TW").unwrap(),
            ["ja-en", "en-zh-Hant"]
        );
        assert_eq!(local_route(&dir, "ja", "en").unwrap(), ["ja-en"]);
        assert_eq!(local_route(&dir, "ja", "de"), None); // 缺 en-de
        assert_eq!(local_route(&dir, "en", "ja"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
