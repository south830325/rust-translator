//! Google Cloud Translation API（官方，v2 Basic，需 API Key）
//! 文件：https://cloud.google.com/translate/docs/reference/rest/v2/translate

use super::{http, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct GoogleCloud {
    api_key: String,
}

impl GoogleCloud {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let api_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 Google Cloud API Key".into()))?
            .to_string();
        Ok(Self { api_key })
    }
}

#[derive(Deserialize)]
struct Resp {
    data: Option<Data>,
    error: Option<ApiErr>,
}
#[derive(Deserialize)]
struct Data {
    translations: Vec<Item>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    translated_text: String,
    detected_source_language: Option<String>,
}
#[derive(Deserialize)]
struct ApiErr {
    message: String,
}

#[async_trait]
impl Translator for GoogleCloud {
    fn name(&self) -> &'static str {
        "Google Cloud"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let mut body = json!({ "q": text, "target": target, "format": "text" });
        if source != "auto" {
            body["source"] = json!(source);
        }

        let resp: Resp = http()
            .post("https://translation.googleapis.com/language/translate/v2")
            .header("x-goog-api-key", &self.api_key) // 不放在網址裡，才不會出現在記錄
            .json(&body)
            .send()
            .await?
            .json()
            .await?;

        if let Some(e) = resp.error {
            return Err(TranslateError::Api(e.message));
        }
        let item = resp
            .data
            .and_then(|d| d.translations.into_iter().next())
            .ok_or_else(|| TranslateError::Api("空的回應".into()))?;

        Ok(TranslateResult {
            text: item.translated_text,
            engine: self.name().into(),
            detected_source: item.detected_source_language,
        })
    }
}
