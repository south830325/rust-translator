//! MyMemory 免費翻譯 API（不需金鑰；每日有字數上限，單次約 500 字元）
//! 文件：https://mymemory.translated.net/doc/spec.php

use super::{api_error, http, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;

pub struct MyMemory;

#[derive(Deserialize)]
struct Resp {
    #[serde(rename = "responseData")]
    data: RespData,
    #[serde(rename = "responseStatus")]
    status: serde_json::Value,
}

#[derive(Deserialize)]
struct RespData {
    #[serde(rename = "translatedText")]
    translated_text: String,
}

#[async_trait]
impl Translator for MyMemory {
    fn name(&self) -> &'static str {
        "MyMemory"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        // MyMemory 不支援 auto，這裡以英文當預設來源
        let src = if source == "auto" { "en" } else { source };
        let langpair = format!("{src}|{target}");

        let res = http()
            .get("https://api.mymemory.translated.net/get")
            .query(&[("q", text), ("langpair", langpair.as_str())])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let resp: Resp = res.json().await?;

        let ok = resp.status.as_u64() == Some(200) || resp.status.as_str() == Some("200");
        if !ok {
            return Err(TranslateError::Api(resp.data.translated_text));
        }

        Ok(TranslateResult {
            text: resp.data.translated_text,
            engine: self.name().into(),
            detected_source: None,
        })
    }
}
