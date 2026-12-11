//! DeepL API（需要 API Key；免費版 key 結尾是 ":fx"，會自動走 api-free 網域）
//! 文件：https://developers.deepl.com/docs

use super::{api_error, http, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct DeepL {
    api_key: String,
}

impl DeepL {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let api_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 DeepL API Key".into()))?
            .to_string();
        Ok(Self { api_key })
    }

    fn endpoint(&self) -> &'static str {
        if self.api_key.ends_with(":fx") {
            "https://api-free.deepl.com/v2/translate"
        } else {
            "https://api.deepl.com/v2/translate"
        }
    }
}

#[derive(Deserialize)]
struct Resp {
    translations: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    detected_source_language: Option<String>,
    text: String,
}

/// 目標語言轉成 DeepL 格式
fn to_target(code: &str) -> String {
    match code {
        "zh-TW" => "ZH-HANT".into(),
        "zh-CN" => "ZH-HANS".into(),
        "en" => "EN-US".into(),
        other => other.to_uppercase(),
    }
}

#[async_trait]
impl Translator for DeepL {
    fn name(&self) -> &'static str {
        "DeepL"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let mut body = json!({ "text": [text], "target_lang": to_target(target) });
        if source != "auto" {
            // 來源語言 DeepL 只接受不含地區的代碼，例如 ZH、EN
            let src = source.split('-').next().unwrap_or(source).to_uppercase();
            body["source_lang"] = json!(src);
        }

        let res = http()
            .post(self.endpoint())
            .header("Authorization", format!("DeepL-Auth-Key {}", self.api_key))
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }

        let resp: Resp = res.json().await?;
        let item = resp
            .translations
            .into_iter()
            .next()
            .ok_or_else(|| TranslateError::Api("空的回應".into()))?;

        Ok(TranslateResult {
            text: item.text,
            engine: self.name().into(),
            detected_source: item.detected_source_language,
        })
    }
}
