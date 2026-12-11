//! 工作區域文字辨識：擷取螢幕上的區域 → OCR → 回傳文字
//!
//! 支援的 OCR 引擎：
//! - `windows`：Windows 10/11 內建的 Windows.Media.Ocr（免費、離線；需安裝對應語言）
//! - `tesseract`：開源 Tesseract（跨平台；需另外安裝 tesseract 與語言資料）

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
        name: "Tesseract",
    });
    v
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
pub async fn ocr_region(app: AppHandle, req: OcrRequest) -> Result<String, String> {
    let overlay = app.get_webview_window("overlay").ok_or("找不到遮罩視窗")?;
    let pos = overlay.outer_position().map_err(|e| e.to_string())?;
    let scale = overlay.scale_factor().map_err(|e| e.to_string())?;

    // 擷取與 OCR 都是耗時的同步工作，放到背景執行緒，避免卡住介面
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let img = capture(&req, pos.x, pos.y, scale);
        // 通知前端擷取完成（不支援排除遮罩的平台，前端會在此時恢復顯示）
        let _ = app2.emit_to("overlay", "ocr-captured", ());
        let img = prepare(img?);
        let text = match req.engine.as_str() {
            #[cfg(windows)]
            "windows" => windows_ocr::recognize(&img, &req.lang)?,
            "tesseract" => tesseract::recognize(&img, &req.lang)?,
            other => return Err(format!("這個平台不支援 OCR 引擎：{other}")),
        };
        Ok(tidy(&text))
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
    let m = find_monitor(px, py, scale)?;
    let mw = m.width().map_err(|e| e.to_string())?;
    let mh = m.height().map_err(|e| e.to_string())?;

    // 遮罩蓋滿整個螢幕，所以「螢幕座標 = CSS 座標 × (螢幕寬 / 頁面寬)」，各平台通用
    let kx = mw as f64 / req.view_w;
    let ky = mh as f64 / req.view_h;
    let x = ((req.x * kx).round().max(0.0) as u32).min(mw.saturating_sub(1));
    let y = ((req.y * ky).round().max(0.0) as u32).min(mh.saturating_sub(1));
    let w = ((req.w * kx).round() as u32).min(mw - x);
    let h = ((req.h * ky).round() as u32).min(mh - y);
    if w < 4 || h < 4 {
        return Err("區域太小".into());
    }
    m.capture_region(x, y, w, h)
        .map_err(|e| format!("螢幕擷取失敗：{e}"))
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

// ---------- 文字整理 ----------

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x303F | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF |
        0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

/// OCR 常在中日韓文字之間插入空白，這裡移除；並去掉空行和
/// 完全沒有文字的雜訊行（例如對話框邊框被辨識成「-,」）
fn tidy(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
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
        if out.chars().any(|c| c.is_alphanumeric()) {
            lines.push(out);
        }
    }
    lines.join("\n")
}

// ---------- Tesseract ----------

mod tesseract {
    use super::RgbaImage;
    use std::process::Command;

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
        // 先找 PATH；Windows 再試預設安裝位置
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

    pub fn recognize(img: &RgbaImage, code: &str) -> Result<String, String> {
        let path = std::env::temp_dir().join(format!("rt-ocr-{}.png", std::process::id()));
        img.save(&path).map_err(|e| e.to_string())?;

        let mut cmd = command();
        cmd.arg(&path)
            .arg("stdout")
            .args(["-l", lang(code), "--psm", "6"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW：不要跳出命令列視窗
        }
        let out = cmd.output().map_err(|_| {
            "找不到 tesseract。請先安裝：Windows 可用 UB Mannheim 安裝包，macOS 用 brew install tesseract，Linux 用套件管理器".to_string()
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
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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

    /// 我們的語言代碼 → Windows OCR 語言標籤的開頭
    fn prefix(code: &str) -> Option<&'static str> {
        Some(match code {
            "en" => "en",
            "zh-TW" => "zh-Hant",
            "zh-CN" => "zh-Hans",
            "ja" => "ja",
            "ko" => "ko",
            "fr" => "fr",
            "de" => "de",
            "es" => "es",
            _ => return None, // auto：用 Windows 使用者設定的語言
        })
    }

    fn engine_for(code: &str) -> Result<OcrEngine, String> {
        let Some(prefix) = prefix(code) else {
            return OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
                "Windows 沒有可用的 OCR 語言，請在「設定 → 時間與語言 → 語言」新增語言".to_string()
            });
        };
        let langs = OcrEngine::AvailableRecognizerLanguages().map_err(werr)?;
        for lang in &langs {
            let tag = lang.LanguageTag().map_err(werr)?.to_string();
            if tag.starts_with(prefix) {
                let l = Language::CreateLanguage(&HSTRING::from(tag.as_str())).map_err(werr)?;
                return OcrEngine::TryCreateFromLanguage(&l).map_err(werr);
            }
        }
        Err(format!(
            "Windows 尚未安裝「{prefix}」的 OCR 語言套件：請到「設定 → 時間與語言 → 語言」新增該語言（需包含「光學字元辨識」功能）"
        ))
    }

    pub fn recognize(img: &RgbaImage, code: &str) -> Result<String, String> {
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

        let mut out = Vec::new();
        let lines = result.Lines().map_err(werr)?;
        for line in &lines {
            out.push(line.Text().map_err(werr)?.to_string());
        }
        Ok(out.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn removes_spaces_between_cjk_and_noise_lines() {
        assert_eq!(
            tidy("古 老 的 鑰 匙\n-,\n\nHello  world"),
            "古老的鑰匙\nHello world"
        );
        assert_eq!(tidy("任務: 找到 燈塔"), "任務:找到燈塔");
    }
}
