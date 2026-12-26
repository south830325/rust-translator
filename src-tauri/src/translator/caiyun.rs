//! 彩雲小譯：https://api.interpreter.caiyunai.com/v1/translator
//! 標頭 X-Authorization: token <Token>；翻譯方向 trans_type 例如 ja2zh、auto2zh-Hant

use super::{api_error, http, sign, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

pub struct Caiyun {
    token: String,
}

impl Caiyun {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let token = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入彩雲小譯 Token".into()))?;
        Ok(Self {
            token: token.into(),
        })
    }
}

fn code(c: &str) -> &str {
    match c {
        "zh-TW" => "zh-Hant",
        "zh-CN" => "zh",
        other => other, // auto、en、ja、ko、fr、de、es
    }
}

pub fn trans_type(source: &str, target: &str) -> String {
    format!("{}2{}", code(source), code(target))
}

#[derive(Deserialize)]
struct Resp {
    #[serde(default)]
    target: Vec<String>,
    message: Option<String>,
}

#[async_trait]
impl Translator for Caiyun {
    fn name(&self) -> &'static str {
        "彩雲小譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let lines: Vec<&str> = text.lines().collect();
        let res = http()
            .post("https://api.interpreter.caiyunai.com/v1/translator")
            .header("X-Authorization", format!("token {}", self.token))
            .json(&json!({
                "source": lines, "trans_type": trans_type(source, target),
                "detect": source == "auto", "media": "text", "request_id": sign::salt()
            }))
            .send()
            .await?;
        if res.status().as_u16() == 401 || res.status().as_u16() == 403 {
            return Err(TranslateError::Config(
                "彩雲小譯驗證失敗：請確認 Token".into(),
            ));
        }
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let r: Resp = res.json().await?;
        if r.target.is_empty() {
            return Err(TranslateError::Api(format!(
                "彩雲小譯沒有回傳譯文：{}",
                r.message.unwrap_or_default()
            )));
        }
        Ok(TranslateResult {
            text: r.target.join("\n"),
            engine: "彩雲小譯".into(),
            detected_source: None,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_trans_type() {
        assert_eq!(super::trans_type("auto", "zh-TW"), "auto2zh-Hant");
        assert_eq!(super::trans_type("ja", "zh-CN"), "ja2zh");
    }
}
