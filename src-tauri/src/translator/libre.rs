//! LibreTranslate（開源，可自架）
//! 文件：https://docs.libretranslate.com/

use super::{api_error, http, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct Libre {
    base_url: String,
    api_key: Option<String>,
}

impl Libre {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let base_url = EngineConfig::get(&cfg.base_url)
            .ok_or_else(|| TranslateError::Config("請填入 LibreTranslate 伺服器網址".into()))?
            .trim_end_matches('/')
            .to_string();
        let api_key = EngineConfig::get(&cfg.api_key).map(String::from);
        Ok(Self { base_url, api_key })
    }
}

/// 新版 LibreTranslate 用 zh-Hans / zh-Hant；若你的伺服器是舊版，
/// 可在網址 /languages 查看實際代碼（舊版為 zh / zt）再修改這裡
fn to_libre(code: &str) -> &str {
    match code {
        "zh-TW" => "zh-Hant",
        "zh-CN" => "zh-Hans",
        other => other,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resp {
    translated_text: Option<String>,
    detected_language: Option<Detected>,
    error: Option<String>,
}
#[derive(Deserialize)]
struct Detected {
    language: String,
}

#[async_trait]
impl Translator for Libre {
    fn name(&self) -> &'static str {
        "LibreTranslate"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let mut body = json!({
            "q": text,
            "source": to_libre(source),
            "target": to_libre(target),
            "format": "text",
        });
        if let Some(key) = &self.api_key {
            body["api_key"] = json!(key);
        }

        let res = http()
            .post(format!("{}/translate", self.base_url))
            .json(&body)
            .send()
            .await?;
        let status = res.status();
        if !status.is_success() && status.as_u16() != 400 {
            return Err(api_error(res).await);
        }

        let resp: Resp = res.json().await?;
        if let Some(e) = resp.error {
            return Err(TranslateError::Api(e));
        }
        Ok(TranslateResult {
            text: resp.translated_text.unwrap_or_default(),
            engine: self.name().into(),
            detected_source: resp.detected_language.map(|d| d.language),
        })
    }
}
