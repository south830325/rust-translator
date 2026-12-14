//! 工作區域文字辨識：擷取螢幕上的區域 → OCR → 回傳文字
//!
//! 支援的 OCR 引擎：
//! - `windows`：Windows 10/11 內建的 Windows.Media.Ocr（免費、離線；需安裝對應語言）
//! - `tesseract`：開源 Tesseract（跨平台）。安裝檔裡已內建 tesseract 和 7 種語言資料
//!   （繁中、簡中、英、日、德、法、西，放在資源資料夾 ocr/），不用另外安裝。
//!
//! 選 Windows OCR 時，如果這個語言沒有安裝 Windows 語言套件，會自動改用內建的 Tesseract。

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use xcap::{
    image::{imageops, imageops::FilterType, RgbaImage},
    Monitor,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrRequest {
    /// 區域位置與大小（遮罩頁面裡的 CSS 像素）
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// 遮罩頁面的寬高（CSS 像素），用來換算成螢幕座標
    view_w: f64,
    view_h: f64,
    /// 辨識語言：auto / en / zh-TW / zh-CN / ja / ko / fr / de / es
    lang: String,
    /// OCR 引擎 id
    engine: String,
    /// 這個區域開了毛玻璃：順便回傳背後畫面的縮圖（不能略過遮罩擷取的平台靠這個更新）
    #[serde(default)]
    glass: bool,
}

/// OCR 引擎回傳的一行：文字 + 位置（佔整張圖的比例 0~1）
pub struct RawLine {
    pub text: String,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// 給前端的一行：位置是佔「區域」的比例，另外附上背景色和文字色，
/// 用來把譯文蓋在原文正上方
#[derive(Debug, Serialize)]
pub struct OcrLineOut {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    bg: String,
    fg: String,
}

#[derive(Debug, Serialize)]
pub struct OcrOut {
    /// 全部文字（每行一個換行）
    text: String,
    lines: Vec<OcrLineOut>,
    /// 毛玻璃用的背後畫面縮圖（data URL）
    #[serde(skip_serializing_if = "Option::is_none")]
    thumb: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OcrEngineInfo {
    id: &'static str,
    name: &'static str,
}

/// 這個平台可用的 OCR 引擎（第一個為預設）
#[tauri::command]
pub fn list_ocr_engines() -> Vec<OcrEngineInfo> {
    let mut v = Vec::new();
    if cfg!(windows) {
        v.push(OcrEngineInfo {
            id: "windows",
            name: "Windows 內建 OCR",
        });
    }
    v.push(OcrEngineInfo {
        id: "tesseract",
        name: "Tesseract（內建 7 種語言）",
    });
    v
}

// ---------- 辨識語言（Windows 內建 OCR 需要逐一安裝語言套件）----------

#[cfg_attr(not(windows), allow(dead_code))] // name、prefixes 只有 Windows 的程式會用到
pub struct OcrLang {
    /// 程式內通用的語言代碼
    pub code: &'static str,
    pub name: &'static str,
    /// Windows OCR 語言標籤可能的開頭（不同版本的 Windows 標法不同，例如 zh-Hant-TW 或 zh-TW）
    pub prefixes: &'static [&'static str],
    /// Windows 功能名稱 Language.OCR~~~{這裡}~0.0.1.0
    pub capability: &'static str,
    /// 預設語言（繁中、簡中、英、日、德、法、西）：內建 Tesseract 語言資料，不用安裝 Windows 語言套件
    pub essential: bool,
}

pub const LANGS: &[OcrLang] = &[
    OcrLang {
        code: "zh-TW",
        name: "繁體中文",
        prefixes: &["zh-Hant", "zh-TW", "zh-HK", "zh-MO"],
        capability: "zh-TW",
        essential: true,
    },
    OcrLang {
        code: "zh-CN",
        name: "簡體中文",
        prefixes: &["zh-Hans", "zh-CN", "zh-SG"],
        capability: "zh-CN",
        essential: true,
    },
    OcrLang {
        code: "en",
        name: "英文",
        prefixes: &["en"],
        capability: "en-US",
        essential: true,
    },
    OcrLang {
        code: "ja",
        name: "日文",
        prefixes: &["ja"],
        capability: "ja-JP",
        essential: true,
    },
    OcrLang {
        code: "de",
        name: "德文",
        prefixes: &["de"],
        capability: "de-DE",
        essential: true,
    },
    OcrLang {
        code: "fr",
        name: "法文",
        prefixes: &["fr"],
        capability: "fr-FR",
        essential: true,
    },
    OcrLang {
        code: "es",
        name: "西班牙文",
        prefixes: &["es"],
        capability: "es-ES",
        essential: true,
    },
    OcrLang {
        code: "ko",
        name: "韓文",
        prefixes: &["ko"],
        capability: "ko-KR",
        essential: false,
    },
];

#[cfg_attr(not(windows), allow(dead_code))]
pub fn encode_ps(script: &str) -> String {
    base64(
        &script
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect::<Vec<u8>>(),
    )
}

pub fn lang(code: &str) -> Option<&'static OcrLang> {
    LANGS.iter().find(|l| l.code == code)
}

#[derive(Debug, Serialize)]
pub struct LangStatus {
    code: &'static str,
    name: &'static str,
    /// Windows 語言套件已安裝
    installed: bool,
    essential: bool,
    /// 程式內建的 Tesseract 有這個語言（沒有 Windows 語言套件也能辨識）
    bundled: bool,
}

/// 各語言的 Windows OCR 是否已安裝。不是 Windows 時回傳空清單（前端就不顯示）
#[tauri::command]
pub fn ocr_language_status() -> Result<Vec<LangStatus>, String> {
    #[cfg(windows)]
    {
        let tags = windows_ocr::installed_tags()?;
        Ok(LANGS
            .iter()
            .map(|l| LangStatus {
                code: l.code,
                name: l.name,
                installed: tags
                    .iter()
                    .any(|t| l.prefixes.iter().any(|p| t.starts_with(p))),
                essential: l.essential,
                bundled: tesseract::bundled_has(l.code),
            })
            .collect())
    }
    #[cfg(not(windows))]
    Ok(Vec::new())
}

/// 安裝缺少的 Windows OCR 語言（會跳出系統管理員權限確認）
#[tauri::command]
pub async fn ocr_install_languages(
    app: AppHandle,
    codes: Vec<String>,
) -> Result<Vec<LangStatus>, String> {
    // 只接受語言表裡的代碼，不會把任意文字放進指令
    let caps: Vec<&'static str> = codes
        .iter()
        .filter_map(|c| lang(c))
        .map(|l| l.capability)
        .collect();
    if caps.is_empty() {
        return Err("沒有要安裝的語言".into());
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || windows_ocr::install(&caps))
            .await
            .map_err(|e| e.to_string())??;
        let _ = app.emit("ocr-langs-changed", ());
        ocr_language_status()
    }
    #[cfg(not(windows))]
    {
        let _ = (app, caps);
        Err("只有 Windows 內建 OCR 需要安裝語言".into())
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRequest {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    view_w: f64,
    view_h: f64,
}

/// 擷取一小塊螢幕，回傳平均顏色 [r, g, b]。
/// 前端用來自我檢查：在遮罩上畫一個洋紅色小方塊，如果擷取得到洋紅色，
/// 代表「擷取時略過遮罩」在這台電腦上沒有作用，就改用「擷取前暫時隱藏」。
#[tauri::command]
pub async fn capture_probe(app: AppHandle, req: ProbeRequest) -> Result<[u8; 3], String> {
    let overlay = app.get_webview_window("overlay").ok_or("找不到遮罩視窗")?;
    let pos = overlay.outer_position().map_err(|e| e.to_string())?;
    let scale = overlay.scale_factor().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let img = capture_rect(
            [req.x, req.y, req.w, req.h],
            req.view_w,
            req.view_h,
            pos.x,
            pos.y,
            scale,
        )?;
        let n = (img.width() * img.height()).max(1) as u64;
        let mut sum = [0u64; 3];
        for p in img.pixels() {
            for (i, s) in sum.iter_mut().enumerate() {
                *s += p.0[i] as u64;
            }
        }
        Ok(sum.map(|s| (s / n) as u8))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 擷取螢幕時是否會自動略過遮罩視窗。
/// Windows 10 2004+ 透過 content protection（WDA_EXCLUDEFROMCAPTURE）可以；
/// 其他平台回傳 false，前端會在擷取前短暫隱藏遮罩內容。
#[tauri::command]
pub fn capture_excludes_overlay() -> bool {
    cfg!(windows)
}

/// 辨識一個工作區域裡的文字
#[tauri::command]
pub async fn ocr_region(app: AppHandle, req: OcrRequest) -> Result<OcrOut, String> {
    let overlay = app.get_webview_window("overlay").ok_or("找不到遮罩視窗")?;
    let pos = overlay.outer_position().map_err(|e| e.to_string())?;
    let scale = overlay.scale_factor().map_err(|e| e.to_string())?;

    // 擷取與 OCR 都是耗時的同步工作，放到背景執行緒，避免卡住介面
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let img = capture(&req, pos.x, pos.y, scale);
        // 通知前端擷取完成（不支援排除遮罩的平台，前端會在此時恢復顯示）
        let _ = app2.emit_to("overlay", "ocr-captured", ());
        let img = img?;
        let thumb = if req.glass { glass_thumb(&img) } else { None };
        let img = prepare(img);
        let raw = match req.engine.as_str() {
            // Windows 沒裝這個語言時，改用內建的 Tesseract
            #[cfg(windows)]
            "windows" if !windows_ocr::has_lang(&req.lang) && tesseract::bundled_has(&req.lang) => {
                tesseract::recognize(&img, &req.lang)?
            }
            #[cfg(windows)]
            "windows" => windows_ocr::recognize(&img, &req.lang)?,
            "tesseract" => tesseract::recognize(&img, &req.lang)?,
            other => return Err(format!("這個平台不支援 OCR 引擎：{other}")),
        };
        let mut out = build_output(&img, raw);
        out.thumb = thumb;
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------- 擷取 ----------

/// 找出遮罩所在的螢幕。xcap 的座標在 Windows/Linux 是實體像素、在 macOS 是邏輯點，兩種都比對。
fn find_monitor(px: i32, py: i32, scale: f64) -> Result<Monitor, String> {
    let monitors = Monitor::all().map_err(|e| e.to_string())?;
    let lx = (px as f64 / scale).round() as i32;
    let ly = (py as f64 / scale).round() as i32;
    let hit = monitors.iter().find(|m| {
        let (mx, my) = (m.x().unwrap_or(i32::MIN), m.y().unwrap_or(i32::MIN));
        (mx == px && my == py) || (mx == lx && my == ly)
    });
    hit.or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false)))
        .or(monitors.first())
        .cloned()
        .ok_or_else(|| "找不到螢幕".to_string())
}

fn capture(req: &OcrRequest, px: i32, py: i32, scale: f64) -> Result<RgbaImage, String> {
    capture_rect(
        [req.x, req.y, req.w, req.h],
        req.view_w,
        req.view_h,
        px,
        py,
        scale,
    )
}

/// rect = [x, y, w, h]（遮罩頁面的 CSS 像素）
fn capture_rect(
    rect: [f64; 4],
    view_w: f64,
    view_h: f64,
    px: i32,
    py: i32,
    scale: f64,
) -> Result<RgbaImage, String> {
    let [rx, ry, rw, rh] = rect;
    let m = find_monitor(px, py, scale)?;
    let mw = m.width().map_err(|e| e.to_string())?;
    let mh = m.height().map_err(|e| e.to_string())?;

    // 遮罩蓋滿整個螢幕，所以「螢幕座標 = CSS 座標 × (螢幕寬 / 頁面寬)」，各平台通用
    let kx = mw as f64 / view_w;
    let ky = mh as f64 / view_h;
    let x = ((rx * kx).round().max(0.0) as u32).min(mw.saturating_sub(1));
    let y = ((ry * ky).round().max(0.0) as u32).min(mh.saturating_sub(1));
    let w = ((rw * kx).round() as u32).min(mw - x);
    let h = ((rh * ky).round() as u32).min(mh - y);
    if w < 4 || h < 4 {
        return Err("區域太小".into());
    }
    m.capture_region(x, y, w, h)
        .map_err(|e| format!("螢幕擷取失敗：{e}"))
}

// ---------- 毛玻璃：區域背後的小截圖（前端模糊後當背景）----------

/// 縮成很小的 PNG（反正會被模糊），回傳 data URL
fn glass_thumb(img: &RgbaImage) -> Option<String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let tw = w.min(96);
    let th = ((h as f64 * tw as f64 / w as f64).round() as u32).max(1);
    let small = imageops::resize(img, tw, th, FilterType::Triangle);
    let mut buf = std::io::Cursor::new(Vec::new());
    small
        .write_to(&mut buf, xcap::image::ImageFormat::Png)
        .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64(&buf.into_inner())
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlassRequest {
    /// 每個毛玻璃區域：[x, y, w, h]（遮罩頁面的 CSS 像素）
    rects: Vec<[f64; 4]>,
    view_w: f64,
    view_h: f64,
}

/// 擷取多個區域背後的畫面，回傳縮圖（失敗的區域回傳 null）。
/// 只有「擷取會略過遮罩」時才能用（否則會拍到自己），前端會先確認。
#[tauri::command]
pub async fn glass_capture(
    app: AppHandle,
    req: GlassRequest,
) -> Result<Vec<Option<String>>, String> {
    let overlay = app.get_webview_window("overlay").ok_or("找不到遮罩視窗")?;
    let pos = overlay.outer_position().map_err(|e| e.to_string())?;
    let scale = overlay.scale_factor().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(req
            .rects
            .iter()
            .take(20)
            .map(|r| {
                capture_rect(*r, req.view_w, req.view_h, pos.x, pos.y, scale)
                    .ok()
                    .and_then(|img| glass_thumb(&img))
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// OCR 前處理：小字放大 2 倍，辨識率會明顯提升
fn prepare(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    if h < 300 && w < 2000 {
        imageops::resize(&img, w * 2, h * 2, FilterType::CatmullRom)
    } else {
        img
    }
}

// ---------- 整理辨識結果、取色 ----------

fn build_output(img: &RgbaImage, raw: Vec<RawLine>) -> OcrOut {
    let mut lines = Vec::new();
    for r in raw {
        let text = tidy_line(&r.text);
        if !text.chars().any(|c| c.is_alphanumeric()) {
            continue; // 雜訊行（例如邊框被辨識成「-,」）
        }
        let (x0, y0) = (r.x0.clamp(0.0, 1.0), r.y0.clamp(0.0, 1.0));
        let (x1, y1) = (r.x1.clamp(x0, 1.0), r.y1.clamp(y0, 1.0));
        let (bg, fg) = sample_colors(img, x0, y0, x1, y1);
        lines.push(OcrLineOut {
            text,
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
            bg,
            fg,
        });
    }
    let text = lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    OcrOut {
        text,
        lines,
        thumb: None,
    }
}

fn hex(c: [f32; 3]) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        c[0].round() as u8,
        c[1].round() as u8,
        c[2].round() as u8
    )
}

/// 取一行文字的背景色和文字色：
/// 背景 = 文字框外圍一圈像素的中位數；文字 = 框內和背景差最多的 15% 像素平均
fn sample_colors(img: &RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32) -> (String, String) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return ("#000000".into(), "#ffffff".into());
    }
    let px = |fx: f32, max: u32| ((fx * max as f32).round() as i64).clamp(0, max as i64 - 1) as u32;
    let (ax, ay, bx, by) = (px(x0, w), px(y0, h), px(x1, w), px(y1, h));
    let pad = ((by - ay) / 6).clamp(2, 8);
    let (ox0, oy0) = (ax.saturating_sub(pad), ay.saturating_sub(pad));
    let (ox1, oy1) = ((bx + pad).min(w - 1), (by + pad).min(h - 1));

    let get = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        [p[0] as f32, p[1] as f32, p[2] as f32]
    };
    let mut ring = Vec::new();
    for x in (ox0..=ox1).step_by(2) {
        ring.push(get(x, oy0));
        ring.push(get(x, oy1));
    }
    for y in (oy0..=oy1).step_by(2) {
        ring.push(get(ox0, y));
        ring.push(get(ox1, y));
    }
    let median = |mut v: Vec<f32>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let bg = [0, 1, 2].map(|i| median(ring.iter().map(|c| c[i]).collect()));

    let dist = |c: &[f32; 3]| (0..3).map(|i| (c[i] - bg[i]).powi(2)).sum::<f32>();
    let mut inside: Vec<[f32; 3]> = Vec::new();
    for y in (ay..=by).step_by(2) {
        for x in (ax..=bx).step_by(2) {
            inside.push(get(x, y));
        }
    }
    inside.sort_by(|a, b| dist(b).partial_cmp(&dist(a)).unwrap());
    let top = &inside[..(inside.len() * 15 / 100).max(1)];
    let fg = if dist(&top[0]) < 900.0 {
        // 框內幾乎沒有和背景不同的顏色：依背景亮度選黑或白
        let lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
        if lum > 140.0 {
            [17.0, 17.0, 17.0]
        } else {
            [250.0, 250.0, 250.0]
        }
    } else {
        [0, 1, 2].map(|i| top.iter().map(|c| c[i]).sum::<f32>() / top.len() as f32)
    };
    (hex(bg), hex(fg))
}

// ---------- 文字整理 ----------

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x303F | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF |
        0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

/// OCR 常在中日韓文字之間插入空白，這裡移除；連續空白合併成一個
fn tidy_line(line: &str) -> String {
    let chars: Vec<char> = line.trim().chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let prev = out.chars().last();
            let next = chars.get(i + 1).copied();
            if let (Some(p), Some(n)) = (prev, next) {
                if is_cjk(p) || is_cjk(n) {
                    continue;
                }
            }
            if prev == Some(' ') {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// 多行文字：每行整理，並去掉空行和完全沒有文字的雜訊行
#[cfg(test)]
fn tidy(text: &str) -> String {
    text.lines()
        .map(tidy_line)
        .filter(|l| l.chars().any(|c| c.is_alphanumeric()))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------- Tesseract ----------

pub mod tesseract {
    use super::RgbaImage;
    use std::{path::PathBuf, process::Command, sync::OnceLock};

    /// 內建的 Tesseract：資源資料夾 ocr/tesseract/（執行檔）、ocr/tessdata/（語言資料）
    static BUNDLED: OnceLock<PathBuf> = OnceLock::new();

    /// 啟動時呼叫：記下資源資料夾的 ocr/ 位置
    pub fn init(app: &tauri::AppHandle) {
        use tauri::Manager;
        if let Ok(dir) = app.path().resource_dir() {
            let _ = BUNDLED.set(dir.join("ocr"));
        }
    }

    fn bundled_exe() -> Option<PathBuf> {
        let name = if cfg!(windows) {
            "tesseract.exe"
        } else {
            "tesseract"
        };
        let p = BUNDLED.get()?.join("tesseract").join(name);
        p.is_file().then_some(p)
    }

    fn bundled_tessdata() -> Option<PathBuf> {
        let p = BUNDLED.get()?.join("tessdata");
        p.is_dir().then_some(p)
    }

    /// 內建的 Tesseract 能不能辨識這個語言（執行檔和語言資料都要在）
    pub fn bundled_has(code: &str) -> bool {
        bundled_exe().is_some()
            && bundled_tessdata().is_some_and(|d| {
                lang(code)
                    .split('+')
                    .all(|l| d.join(format!("{l}.traineddata")).is_file())
            })
    }

    fn lang(code: &str) -> &'static str {
        match code {
            "zh-TW" => "chi_tra",
            "zh-CN" => "chi_sim",
            "ja" => "jpn",
            "ko" => "kor",
            "fr" => "fra",
            "de" => "deu",
            "es" => "spa",
            _ => "eng", // en 與 auto
        }
    }

    fn command() -> Command {
        // 先用內建的；再找 PATH；Windows 再試預設安裝位置
        if let Some(exe) = bundled_exe() {
            return Command::new(exe);
        }
        #[cfg(windows)]
        {
            let default = r"C:\Program Files\Tesseract-OCR\tesseract.exe";
            if which_tesseract().is_none() && std::path::Path::new(default).exists() {
                return Command::new(default);
            }
        }
        Command::new("tesseract")
    }

    #[cfg(windows)]
    fn which_tesseract() -> Option<()> {
        Command::new("tesseract")
            .arg("--version")
            .output()
            .ok()
            .map(|_| ())
    }

    pub fn recognize(img: &RgbaImage, code: &str) -> Result<Vec<super::RawLine>, String> {
        let path = std::env::temp_dir().join(format!("rt-ocr-{}.png", std::process::id()));
        img.save(&path).map_err(|e| e.to_string())?;

        let mut cmd = command();
        cmd.arg(&path).arg("stdout");
        // 內建語言資料有這個語言就用內建的，否則用系統安裝的
        if let Some(dir) = bundled_tessdata().filter(|_| bundled_has(code)) {
            cmd.arg("--tessdata-dir").arg(dir);
        }
        // 用 -c 指定 TSV 輸出，不靠 tessdata/configs/tsv 設定檔（內建的語言資料夾裡沒有）
        cmd.args(["-l", lang(code), "--psm", "6"]).args([
            "-c",
            "tessedit_create_tsv=1",
            "-c",
            "tessedit_create_txt=0",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW：不要跳出命令列視窗
        }
        let out = cmd.output().map_err(|_| {
            "找不到 tesseract：請用安裝檔重新安裝（內建 Tesseract），或自行安裝 tesseract"
                .to_string()
        })?;
        let _ = std::fs::remove_file(&path);

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "Tesseract 錯誤（可能缺少「{}」語言資料）：{}",
                lang(code),
                err.trim()
            ));
        }
        let (w, h) = img.dimensions();
        Ok(parse_tsv(
            &String::from_utf8_lossy(&out.stdout),
            w as f32,
            h as f32,
        ))
    }

    /// TSV 欄位：level page block par line word left top width height conf text
    /// 把同一行（block, par, line 相同）的字合併成一行，位置取聯集
    pub fn parse_tsv(tsv: &str, w: f32, h: f32) -> Vec<super::RawLine> {
        let mut lines: Vec<((u32, u32, u32), super::RawLine)> = Vec::new();
        for row in tsv.lines().skip(1) {
            let c: Vec<&str> = row.split('\t').collect();
            if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
                continue;
            }
            let n = |i: usize| c[i].parse::<f32>().unwrap_or(0.0);
            let key = (n(2) as u32, n(3) as u32, n(4) as u32);
            let (x0, y0, x1, y1) = (n(6) / w, n(7) / h, (n(6) + n(8)) / w, (n(7) + n(9)) / h);
            match lines.iter_mut().find(|(k, _)| *k == key) {
                Some((_, l)) => {
                    l.text.push(' ');
                    l.text.push_str(c[11].trim());
                    l.x0 = l.x0.min(x0);
                    l.y0 = l.y0.min(y0);
                    l.x1 = l.x1.max(x1);
                    l.y1 = l.y1.max(y1);
                }
                None => lines.push((
                    key,
                    super::RawLine {
                        text: c[11].trim().to_string(),
                        x0,
                        y0,
                        x1,
                        y1,
                    },
                )),
            }
        }
        lines.into_iter().map(|(_, l)| l).collect()
    }
}

// ---------- Windows 內建 OCR ----------

#[cfg(windows)]
mod windows_ocr {
    use super::{imageops, FilterType, RgbaImage};
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };

    fn werr(e: windows::core::Error) -> String {
        e.message()
    }

    /// 已安裝的 Windows OCR 語言標籤，例如 ["zh-Hant-TW", "en-US"]
    pub fn installed_tags() -> Result<Vec<String>, String> {
        let langs = OcrEngine::AvailableRecognizerLanguages().map_err(werr)?;
        let mut tags = Vec::new();
        for lang in &langs {
            tags.push(lang.LanguageTag().map_err(werr)?.to_string());
        }
        Ok(tags)
    }

    /// Windows 有沒有這個語言的辨識套件（auto：使用者設定的語言裡有沒有可用的）
    pub fn has_lang(code: &str) -> bool {
        engine_for(code).is_ok()
    }

    fn engine_for(code: &str) -> Result<OcrEngine, String> {
        let Some(l) = super::lang(code) else {
            // auto：用 Windows 使用者設定的語言
            return OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
                "Windows 沒有可用的文字辨識語言，請在主視窗按「安裝缺少的語言」".to_string()
            });
        };
        for tag in installed_tags()? {
            if l.prefixes.iter().any(|p| tag.starts_with(p)) {
                let lang = Language::CreateLanguage(&HSTRING::from(tag.as_str())).map_err(werr)?;
                return OcrEngine::TryCreateFromLanguage(&lang).map_err(werr);
            }
        }
        Err(format!(
            "未安裝「{}」文字辨識：請在主視窗按「安裝缺少的語言」",
            l.name
        ))
    }

    /// 用系統管理員權限執行 PowerShell 安裝 OCR 語言（Windows 會跳出 UAC 確認）。
    /// caps 只會是程式內語言表的固定字串。
    pub fn install(caps: &[&str]) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let names = caps
            .iter()
            .map(|c| format!("'Language.OCR~~~{c}~0.0.1.0'"))
            .collect::<Vec<_>>()
            .join(",");
        // 以系統管理員身分執行的部分；用 -EncodedCommand 傳，避免引號跳脫問題
        let inner = format!(
            "$ErrorActionPreference = 'Stop'; try {{ foreach ($n in @({names})) {{ Add-WindowsCapability -Online -Name $n | Out-Null }}; exit 0 }} catch {{ exit 1 }}"
        );
        let encoded = super::encode_ps(&inner);
        let outer = format!(
            "try {{ $p = Start-Process -FilePath powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-EncodedCommand','{encoded}'; exit $p.ExitCode }} catch {{ exit 1223 }}"
        );
        let status = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &outer,
            ])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
            .map_err(|e| format!("無法執行 PowerShell：{e}"))?;
        match status.code() {
            Some(0) => Ok(()),
            Some(1223) => Err("已取消：安裝語言需要系統管理員權限".into()),
            _ => Err(
                "安裝失敗：請確認電腦有連上網路，或改從「設定 → 時間與語言 → 語言與地區」新增語言"
                    .into(),
            ),
        }
    }

    pub fn recognize(img: &RgbaImage, code: &str) -> Result<Vec<super::RawLine>, String> {
        // Windows OCR 有最大尺寸限制，超過就等比縮小
        let max = OcrEngine::MaxImageDimension().map_err(werr)?;
        let (w, h) = img.dimensions();
        let img = if w > max || h > max {
            let k = max as f64 / w.max(h) as f64;
            imageops::resize(
                img,
                (w as f64 * k) as u32,
                (h as f64 * k) as u32,
                FilterType::Triangle,
            )
        } else {
            img.clone()
        };
        let (w, h) = img.dimensions();

        // RGBA → BGRA
        let mut bgra = img.into_raw();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let writer = DataWriter::new().map_err(werr)?;
        writer.WriteBytes(&bgra).map_err(werr)?;
        let buffer = writer.DetachBuffer().map_err(werr)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
        )
        .map_err(werr)?;

        let engine = engine_for(code)?;
        let result = engine
            .RecognizeAsync(&bitmap)
            .map_err(werr)?
            .get()
            .map_err(werr)?;

        let (fw, fh) = (w as f32, h as f32);
        let mut out = Vec::new();
        let lines = result.Lines().map_err(werr)?;
        for line in &lines {
            let text = line.Text().map_err(werr)?.to_string();
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0.0f32, 0.0f32);
            let words = line.Words().map_err(werr)?;
            for word in &words {
                let r = word.BoundingRect().map_err(werr)?;
                x0 = x0.min(r.X);
                y0 = y0.min(r.Y);
                x1 = x1.max(r.X + r.Width);
                y1 = y1.max(r.Y + r.Height);
            }
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            out.push(super::RawLine {
                text,
                x0: x0 / fw,
                y0: y0 / fh,
                x1: x1 / fw,
                y1: y1 / fh,
            });
        }
        Ok(out)
    }
}

/// 標準 Base64 編碼（PowerShell -EncodedCommand、毛玻璃縮圖）
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn base64_matches_standard() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64("繁中 ja".as_bytes()), "57mB5LitIGph");
    }

    #[test]
    fn glass_thumb_is_small_png() {
        let img = super::RgbaImage::from_pixel(800, 200, xcap::image::Rgba([10, 20, 30, 255]));
        let url = super::glass_thumb(&img).unwrap();
        assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));
        assert!(url.len() < 2000, "{}", url.len());
    }

    #[test]
    fn tesseract_tsv_groups_words_into_lines() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   5\t1\t1\t1\t1\t1\t10\t20\t40\t10\t95\tHello\n\
                   5\t1\t1\t1\t1\t2\t60\t18\t50\t14\t95\tworld\n\
                   5\t1\t1\t1\t2\t1\t10\t50\t30\t10\t95\tBye\n";
        let l = super::tesseract::parse_tsv(tsv, 200.0, 100.0);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].text, "Hello world");
        assert_eq!(
            (l[0].x0, l[0].y0, l[0].x1, l[0].y1),
            (0.05, 0.18, 0.55, 0.32)
        );
        assert_eq!(l[1].text, "Bye");
    }

    #[test]
    fn colors_pick_background_and_text() {
        // 深藍底、白字的一行
        let mut img =
            xcap::image::RgbaImage::from_pixel(100, 40, xcap::image::Rgba([10, 20, 60, 255]));
        for x in 30..70 {
            for y in 15..25 {
                if (x + y) % 3 == 0 {
                    img.put_pixel(x, y, xcap::image::Rgba([250, 250, 250, 255]));
                }
            }
        }
        let (bg, fg) = super::sample_colors(&img, 0.3, 0.375, 0.7, 0.625);
        assert_eq!(bg, "#0a143c");
        assert_eq!(fg, "#fafafa");
    }

    #[test]
    fn language_table_has_essentials() {
        let need: Vec<_> = super::LANGS
            .iter()
            .filter(|l| l.essential)
            .map(|l| l.code)
            .collect();
        assert_eq!(need, ["zh-TW", "zh-CN", "en", "ja", "de", "fr", "es"]);
    }

    #[test]
    fn removes_spaces_between_cjk_and_noise_lines() {
        assert_eq!(
            tidy("古 老 的 鑰 匙\n-,\n\nHello  world"),
            "古老的鑰匙\nHello world"
        );
        assert_eq!(tidy("任務: 找到 燈塔"), "任務:找到燈塔");
    }
}
