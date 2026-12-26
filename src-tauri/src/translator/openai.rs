//! AI 翻譯：任何 OpenAI 相容的 Chat Completions API
//! 例如 OpenAI、DeepSeek、通義千問（DashScope 相容模式）、本機 Ollama / LM Studio

use super::{
    api_error, http, EngineConfig, TranslateError, TranslateResult, TranslateStyle, Translator,
    TRUNCATED,
};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct OpenAi {
    base_url: String,
    api_key: Option<String>,
    model: String,
    style: Option<TranslateStyle>,
}

impl OpenAi {
    pub fn new(cfg: EngineConfig, style: Option<TranslateStyle>) -> Result<Self, TranslateError> {
        let base_url = EngineConfig::get(&cfg.base_url)
            .unwrap_or("https://api.openai.com/v1")
            .trim_end_matches('/')
            .to_string();
        let model = EngineConfig::get(&cfg.model)
            .ok_or_else(|| TranslateError::Config("請填入模型名稱".into()))?
            .to_string();
        let api_key = EngineConfig::get(&cfg.api_key).map(String::from);
        Ok(Self {
            base_url,
            api_key,
            model,
            style,
        })
    }

    async fn post(&self, body: &serde_json::Value) -> Result<reqwest::Response, TranslateError> {
        let mut req = http()
            .post(format!("{}/chat/completions", self.base_url))
            .json(body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        Ok(req.send().await?)
    }
}

/// AI 翻譯共用的系統指示（OpenAI 相容、Gemini 都用這個）；
/// 第二個值表示有沒有套用插件的翻譯風格（俚語模式等）
pub(super) fn system_prompt(
    text: &str,
    source: &str,
    target: &str,
    style: Option<&TranslateStyle>,
) -> (String, bool) {
    let from = if source == "auto" {
        "the source language (detect it automatically)".to_string()
    } else {
        lang_name(source).to_string()
    };
    let mut system = format!(
        "You are a professional translator. Translate the user's text from {from} into {}. \
         Keep the original meaning, tone and formatting. \
         Output ONLY the translation, with no explanations or quotes.",
        lang_name(target)
    );
    // 插件設定的翻譯風格（俚語模式、詞庫）
    let styled = style.and_then(|s| s.instructions(text));
    if let Some(extra) = &styled {
        system.push_str("\n\n");
        system.push_str(extra);
        system.push_str(
            "\n\nWhatever the style, still output ONLY the translation, \
             keeping the same number of lines as the input.",
        );
    }
    (system, styled.is_some())
}

/// 給模型看的語言名稱
fn lang_name(code: &str) -> &str {
    match code {
        "en" => "English",
        "zh-TW" => "Traditional Chinese (Taiwan)",
        "zh-CN" => "Simplified Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "fr" => "French",
        "de" => "German",
        "es" => "Spanish",
        other => other,
    }
}

#[derive(Deserialize)]
struct Resp {
    choices: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    message: Msg,
    finish_reason: Option<String>,
}
#[derive(Deserialize)]
struct Msg {
    content: String,
}

fn extract(r: Resp) -> Result<String, TranslateError> {
    let c = r
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| TranslateError::Api("模型沒有回傳內容".into()))?;
    if c.finish_reason.as_deref() == Some("length") {
        return Err(TranslateError::Api(TRUNCATED.into()));
    }
    Ok(c.message.content.trim().to_string())
}

#[async_trait]
impl Translator for OpenAi {
    fn name(&self) -> &'static str {
        "AI 翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let (system, styled) = system_prompt(text, source, target, self.style.as_ref());

        let mut body = json!({
            "model": self.model,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": text }
            ]
        });
        let mut res = self.post(&body).await?;
        if res.status().as_u16() == 400 {
            let err = api_error(res).await;
            if !err.to_string().contains("temperature") {
                return Err(err);
            }
            // 有些模型不接受 temperature：拿掉再試一次
            body.as_object_mut().map(|b| b.remove("temperature"));
            res = self.post(&body).await?;
        }
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let text = extract(res.json().await?)?;

        Ok(TranslateResult {
            text,
            engine: if styled {
                format!("{} · {} · 風格", self.name(), self.model)
            } else {
                format!("{} · {}", self.name(), self.model)
            },
            detected_source: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_reply_is_an_error() {
        let reply = |why: &str| {
            let j = format!(
                r#"{{"choices":[{{"message":{{"content":" 半句 "}},"finish_reason":{why}}}]}}"#
            );
            extract(serde_json::from_str(&j).unwrap())
        };
        assert_eq!(reply("\"stop\"").unwrap(), "半句");
        assert_eq!(reply("null").unwrap(), "半句"); // 有些相容服務不給原因
        assert!(reply("\"length\"")
            .unwrap_err()
            .to_string()
            .contains("截斷"));
    }
}
