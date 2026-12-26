//! 朗讀（TTS）：用 Windows 內建的語音合成（Windows.Media.SpeechSynthesis）。
//! 完全在本機執行、不用網路也不用金鑰；合成結果是 WAV，交給前端播放。
//! 其他平台沒有這個 API，前端會改用瀏覽器內建的 Web Speech。

use serde::Serialize;
use tauri::ipc::Response;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    /// 語言標籤，例如 "zh-TW"、"ja-JP"
    pub lang: String,
    pub female: bool,
}

/// 單次朗讀的文字上限（太長的文字合成很久，也沒人會聽完）
const MAX_CHARS: usize = 3000;

fn clip(text: &str) -> String {
    text.chars().take(MAX_CHARS).collect()
}

#[cfg_attr(not(windows), allow(dead_code))] // 非 Windows 只有測試會用到
/// 依翻譯語言代碼挑最適合的語音：完整標籤 → 同書寫系統 → 同語言
pub fn pick<'a>(voices: &'a [Voice], code: &str) -> Option<&'a Voice> {
    let code = code.to_ascii_lowercase();
    let lang = |v: &Voice| v.lang.to_ascii_lowercase();
    // 繁中優先台灣，其次香港；簡中優先中國大陸
    let prefer: &[&str] = match code.as_str() {
        "zh-tw" | "zh-hant" => &["zh-tw", "zh-hk", "zh-hant"],
        "zh-cn" | "zh-hans" | "zh" => &["zh-cn", "zh-sg", "zh-hans"],
        _ => &[],
    };
    for p in prefer {
        if let Some(v) = voices.iter().find(|v| lang(v).starts_with(p)) {
            return Some(v);
        }
    }
    if let Some(v) = voices.iter().find(|v| lang(v) == code) {
        return Some(v);
    }
    let base = code.split('-').next().unwrap_or("");
    voices
        .iter()
        .find(|v| lang(v).split('-').next() == Some(base))
}

#[tauri::command]
pub async fn tts_voices() -> Result<Vec<Voice>, String> {
    tauri::async_runtime::spawn_blocking(platform::voices)
        .await
        .map_err(|e| e.to_string())?
}

/// 合成語音，回傳 WAV 檔的位元組。
/// voice 空字串 = 依 lang 自動挑；rate 0.5～3（1 = 正常）；volume 0～1
#[tauri::command]
pub async fn tts_speak(
    text: String,
    lang: String,
    voice: String,
    rate: f64,
    volume: f64,
) -> Result<Response, String> {
    let text = clip(text.trim());
    if text.is_empty() {
        return Err("沒有可以朗讀的文字".into());
    }
    let rate = if rate.is_finite() {
        rate.clamp(0.5, 3.0)
    } else {
        1.0
    };
    let volume = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let wav = tauri::async_runtime::spawn_blocking(move || {
        platform::speak(&text, &lang, &voice, rate, volume)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(Response::new(wav))
}

#[cfg(windows)]
mod platform {
    use super::{pick, Voice};
    use windows::{
        core::HSTRING,
        Media::SpeechSynthesis::{SpeechSynthesizer, VoiceGender, VoiceInformation},
        Storage::Streams::DataReader,
    };

    fn werr(e: windows::core::Error) -> String {
        format!("Windows 語音合成失敗：{}", e.message())
    }

    fn all() -> Result<Vec<(Voice, VoiceInformation)>, String> {
        let list = SpeechSynthesizer::AllVoices().map_err(werr)?;
        let mut out = Vec::new();
        for v in &list {
            let info = Voice {
                id: v.Id().map_err(werr)?.to_string(),
                name: v.DisplayName().map_err(werr)?.to_string(),
                lang: v.Language().map_err(werr)?.to_string(),
                female: v.Gender().map_err(werr)? == VoiceGender::Female,
            };
            out.push((info, v));
        }
        Ok(out)
    }

    pub fn voices() -> Result<Vec<Voice>, String> {
        Ok(all()?.into_iter().map(|(v, _)| v).collect())
    }

    pub fn speak(
        text: &str,
        lang: &str,
        voice: &str,
        rate: f64,
        volume: f64,
    ) -> Result<Vec<u8>, String> {
        let synth = SpeechSynthesizer::new().map_err(werr)?;
        let list = all()?;
        let chosen = if voice.is_empty() {
            let infos: Vec<Voice> = list.iter().map(|(v, _)| v.clone()).collect();
            pick(&infos, lang).map(|p| p.id.clone())
        } else {
            Some(voice.to_string())
        };
        match chosen.and_then(|id| list.iter().find(|(v, _)| v.id == id)) {
            Some((_, info)) => synth.SetVoice(info).map_err(werr)?,
            // 沒指定語言（自動偵測）就用 Windows 預設語音
            None if voice.is_empty() && (lang.is_empty() || lang == "auto") => {}
            None if !voice.is_empty() => {
                return Err("找不到選擇的語音，可能已被移除；請在朗讀設定重新選擇".into())
            }
            None => {
                return Err(format!(
                    "Windows 沒有「{lang}」的語音。請到 Windows 設定 → 時間與語言 → 語音 → 新增語音"
                ))
            }
        }
        // 語速和音量要 Windows 10 1709 以後才有；舊版設定失敗就用預設值
        if let Ok(opt) = synth.Options() {
            let _ = opt.SetSpeakingRate(rate);
            let _ = opt.SetAudioVolume(volume);
        }
        let stream = synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))
            .map_err(werr)?
            .get()
            .map_err(werr)?;
        let size = stream.Size().map_err(werr)?;
        let size = u32::try_from(size).map_err(|_| "語音太長".to_string())?;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(werr)?)
            .map_err(werr)?;
        reader.LoadAsync(size).map_err(werr)?.get().map_err(werr)?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf).map_err(werr)?;
        Ok(buf)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Voice;

    const NONE: &str = "這個系統沒有 Windows 語音合成，改用瀏覽器內建語音";

    pub fn voices() -> Result<Vec<Voice>, String> {
        Err(NONE.into())
    }

    pub fn speak(_: &str, _: &str, _: &str, _: f64, _: f64) -> Result<Vec<u8>, String> {
        Err(NONE.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, lang: &str) -> Voice {
        Voice {
            id: id.into(),
            name: id.into(),
            lang: lang.into(),
            female: true,
        }
    }

    #[test]
    fn picks_best_voice() {
        let list = vec![
            v("en", "en-US"),
            v("hk", "zh-HK"),
            v("tw", "zh-TW"),
            v("cn", "zh-CN"),
            v("ja", "ja-JP"),
        ];
        assert_eq!(pick(&list, "zh-TW").unwrap().id, "tw");
        assert_eq!(pick(&list, "zh-CN").unwrap().id, "cn");
        assert_eq!(pick(&list, "ja").unwrap().id, "ja");
        assert_eq!(pick(&list, "en").unwrap().id, "en");
        assert!(pick(&list, "de").is_none());
        // 沒有台灣語音時退回香港
        assert_eq!(pick(&list[..2], "zh-TW").unwrap().id, "hk");
    }

    #[test]
    fn clips_long_text() {
        assert_eq!(clip(&"字".repeat(5000)).chars().count(), MAX_CHARS);
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_speech() {
        let v = platform::voices().unwrap();
        println!("{v:?}");
        let wav = platform::speak("Hello", "en", "", 1.0, 1.0).unwrap();
        assert!(wav.starts_with(b"RIFF") && wav.len() > 5000);
    }
}
