//! Microsoft Translator（Azure AI Translator v3）
//! 文件：https://learn.microsoft.com/azure/ai-services/translator/reference/v3-0-translate

use super::{api_error, http, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct Microsoft {
    api_key: String,
    region: Option<String>,
}

impl Microsoft {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let api_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 Azure Translator 金鑰".into()))?
            .to_string();
        let region = EngineConfig::get(&cfg.region).map(String::from);
        Ok(Self { api_key, region })
    }
}

fn to_ms(code: &str) -> &str {
    match code {
        "zh-TW" => "zh-Hant",
        "zh-CN" => "zh-Hans",
        other => other,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    detected_language: Option<Detected>,
    translations: Vec<Out>,
}
#[derive(Deserialize)]
struct Detected {
    language: String,
}
#[derive(Deserialize)]
struct Out {
    text: String,
}

#[async_trait]
impl Translator for Microsoft {
    fn name(&self) -> &'static str {
        "Microsoft"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let mut query = vec![("api-version", "3.0"), ("to", to_ms(target))];
        if source != "auto" {
            query.push(("from", to_ms(source)));
        }

        let mut req = http()
            .post("https://api.cognitive.microsofttranslator.com/translate")
            .query(&query)
            .header("Ocp-Apim-Subscription-Key", &self.api_key)
            .json(&json!([{ "Text": text }]));
        if let Some(region) = &self.region {
            req = req.header("Ocp-Apim-Subscription-Region", region);
        }

        let res = req.send().await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }

        let items: Vec<Item> = res.json().await?;
        let item = items
            .into_iter()
            .next()
            .ok_or_else(|| TranslateError::Api("空的回應".into()))?;
        let text = item
            .translations
            .into_iter()
            .next()
            .map(|t| t.text)
            .ok_or_else(|| TranslateError::Api("空的回應".into()))?;

        Ok(TranslateResult {
            text,
            engine: self.name().into(),
            detected_source: item.detected_language.map(|d| d.language),
        })
    }
}
