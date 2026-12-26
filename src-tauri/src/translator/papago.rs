//! Papago（NAVER Cloud Platform）：https://papago.apigw.ntruss.com/nmt/v1/translation
//! 標頭帶 Client ID / Client Secret

use super::{api_error, http, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct Papago {
    id: String,
    secret: String,
}

impl Papago {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let id = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 Papago Client ID".into()))?;
        let secret = EngineConfig::get(&cfg.api_secret)
            .ok_or_else(|| TranslateError::Config("請填入 Papago Client Secret".into()))?;
        Ok(Self {
            id: id.into(),
            secret: secret.into(),
        })
    }
}

#[derive(Deserialize)]
struct Resp {
    message: Msg,
}
#[derive(Deserialize)]
struct Msg {
    result: Res,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Res {
    src_lang_type: Option<String>,
    translated_text: String,
}

#[async_trait]
impl Translator for Papago {
    fn name(&self) -> &'static str {
        "Papago"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        // Papago 的代碼和介面一樣：auto、zh-CN、zh-TW、en、ja、ko、fr、de、es
        let res = http()
            .post("https://papago.apigw.ntruss.com/nmt/v1/translation")
            .header("X-NCP-APIGW-API-KEY-ID", &self.id)
            .header("X-NCP-APIGW-API-KEY", &self.secret)
            .json(&json!({ "source": source, "target": target, "text": text }))
            .send()
            .await?;
        if res.status().as_u16() == 401 {
            return Err(TranslateError::Config("Papago 驗證失敗：請確認 Client ID / Secret，並在 NAVER Cloud 開通 Papago Translation".into()));
        }
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let r: Resp = res.json().await?;
        Ok(TranslateResult {
            text: r.message.result.translated_text,
            engine: "Papago".into(),
            detected_source: r.message.result.src_lang_type.filter(|_| source == "auto"),
        })
    }
}
