//! Claude（Anthropic Messages API）：https://docs.claude.com/
//! 標頭 x-api-key、anthropic-version；俚語模式（翻譯風格）也會套用

use super::{
    api_error, http, openai::system_prompt, EngineConfig, TranslateError, TranslateResult,
    TranslateStyle, Translator, TRUNCATED,
};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

/// 預設用 Haiku：快、便宜，翻譯綽綽有餘；可以改成其他模型
pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";

pub struct Claude {
    base_url: String,
    api_key: String,
    model: String,
    style: Option<TranslateStyle>,
}

impl Claude {
    pub fn new(cfg: EngineConfig, style: Option<TranslateStyle>) -> Result<Self, TranslateError> {
        let api_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 Claude API Key".into()))?;
        Ok(Self {
            base_url: EngineConfig::get(&cfg.base_url)
                .unwrap_or("https://api.anthropic.com")
                .trim_end_matches('/')
                .into(),
            api_key: api_key.into(),
            model: EngineConfig::get(&cfg.model)
                .unwrap_or(DEFAULT_MODEL)
                .into(),
            style,
        })
    }
}

#[derive(Deserialize)]
struct Resp {
    #[serde(default)]
    content: Vec<Block>,
    stop_reason: Option<String>,
}
#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

fn extract(r: Resp) -> Result<String, TranslateError> {
    if r.stop_reason.as_deref() == Some("max_tokens") {
        return Err(TranslateError::Api(TRUNCATED.into()));
    }
    let text: String = r
        .content
        .into_iter()
        .filter(|b| b.kind == "text")
        .filter_map(|b| b.text)
        .collect();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(TranslateError::Api(match r.stop_reason.as_deref() {
            Some("refusal") => "Claude 沒有翻譯這段內容".into(),
            _ => "Claude 沒有回傳譯文".into(),
        }));
    }
    Ok(text)
}

#[async_trait]
impl Translator for Claude {
    fn name(&self) -> &'static str {
        "Claude"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let (system, styled) = system_prompt(text, source, target, self.style.as_ref());
        let res = http()
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": self.model, "max_tokens": 8192, "system": system,
                "messages": [{ "role": "user", "content": text }]
            }))
            .send()
            .await?;
        match res.status().as_u16() {
            401 => return Err(TranslateError::Config("Claude API Key 不正確".into())),
            404 => {
                return Err(TranslateError::Config(format!(
                    "找不到模型「{}」：請確認模型名稱（例如 {DEFAULT_MODEL}）",
                    self.model
                )))
            }
            _ => {}
        }
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let text = extract(res.json().await?)?;
        Ok(TranslateResult {
            text,
            engine: if styled {
                format!("Claude · {} · 風格", self.model)
            } else {
                format!("Claude · {}", self.model)
            },
            detected_source: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_blocks() {
        let r: Resp = serde_json::from_str(r#"{"content":[{"type":"text","text":"古老的鑰匙藏在橋下。"}],"stop_reason":"end_turn"}"#).unwrap();
        assert_eq!(extract(r).unwrap(), "古老的鑰匙藏在橋下。");
        let r: Resp = serde_json::from_str(r#"{"content":[],"stop_reason":"refusal"}"#).unwrap();
        assert!(extract(r).unwrap_err().to_string().contains("沒有翻譯"));
    }

    #[test]
    fn truncated_reply_is_an_error() {
        let r = serde_json::from_str(
            r#"{"content":[{"type":"text","text":"半句"}],"stop_reason":"max_tokens"}"#,
        )
        .unwrap();
        assert!(extract(r).unwrap_err().to_string().contains("截斷"));
    }
}
