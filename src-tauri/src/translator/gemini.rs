//! Google Gemini（Gemini API，generativelanguage.googleapis.com）
//! 到 Google AI Studio（aistudio.google.com）建立 API Key 就能用；有免費額度。

use super::{
    api_error, http, openai::system_prompt, EngineConfig, TranslateError, TranslateResult,
    TranslateStyle, Translator, TRUNCATED,
};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

/// 預設模型（Google 建議新專案使用的 Flash 模型）；可以在設定裡改成其他模型
pub const DEFAULT_MODEL: &str = "gemini-3.8-flash";
const BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

pub struct Gemini {
    base_url: String,
    api_key: String,
    model: String,
    style: Option<TranslateStyle>,
}

impl Gemini {
    pub fn new(cfg: EngineConfig, style: Option<TranslateStyle>) -> Result<Self, TranslateError> {
        let api_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入 Gemini API Key".into()))?
            .to_string();
        // 允許貼上「models/xxx」的完整名稱
        let model = EngineConfig::get(&cfg.model)
            .unwrap_or(DEFAULT_MODEL)
            .trim_start_matches("models/")
            .to_string();
        // 一般不用填；公司網路要走代理伺服器時可以換掉（介面沒有這個欄位，測試也用它）
        let base_url = EngineConfig::get(&cfg.base_url)
            .unwrap_or(BASE_URL)
            .trim_end_matches('/')
            .to_string();
        Ok(Self {
            base_url,
            api_key,
            model,
            style,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resp {
    #[serde(default)]
    candidates: Vec<Candidate>,
    prompt_feedback: Option<Feedback>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    content: Option<Content>,
    finish_reason: Option<String>,
}
#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    parts: Vec<Part>,
}
#[derive(Deserialize)]
struct Part {
    text: Option<String>,
    /// 思考過程（不是答案），要略過
    #[serde(default)]
    thought: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feedback {
    block_reason: Option<String>,
}

/// 從回應取出譯文；沒有譯文時說明原因
fn extract(resp: Resp) -> Result<String, TranslateError> {
    if let Some(reason) = resp.prompt_feedback.and_then(|f| f.block_reason) {
        return Err(TranslateError::Api(format!(
            "Gemini 拒絕翻譯這段內容（安全過濾：{reason}）"
        )));
    }
    let c = resp
        .candidates
        .into_iter()
        .next()
        .ok_or_else(|| TranslateError::Api("Gemini 沒有回傳內容".into()))?;
    if c.finish_reason.as_deref() == Some("MAX_TOKENS") {
        return Err(TranslateError::Api(TRUNCATED.into()));
    }
    let text: String = c
        .content
        .map(|c| {
            c.parts
                .into_iter()
                .filter(|p| !p.thought)
                .filter_map(|p| p.text)
                .collect()
        })
        .unwrap_or_default();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(TranslateError::Api(match c.finish_reason.as_deref() {
            Some("SAFETY") | Some("PROHIBITED_CONTENT") | Some("BLOCKLIST") => {
                "Gemini 因安全過濾沒有翻譯這段內容".into()
            }
            Some(r) => format!("Gemini 沒有回傳譯文（{r}）"),
            None => "Gemini 沒有回傳譯文".into(),
        }));
    }
    Ok(text)
}

#[async_trait]
impl Translator for Gemini {
    fn name(&self) -> &'static str {
        "Gemini"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let (system, styled) = system_prompt(text, source, target, self.style.as_ref());
        let res = http()
            .post(format!(
                "{}/models/{}:generateContent",
                self.base_url, self.model
            ))
            .header("x-goog-api-key", &self.api_key)
            .json(&json!({
                "systemInstruction": { "parts": [{ "text": system }] },
                "contents": [{ "role": "user", "parts": [{ "text": text }] }]
            }))
            .send()
            .await?;
        if res.status().as_u16() == 404 {
            return Err(TranslateError::Config(format!(
                "找不到模型「{}」：請確認模型名稱（例如 {DEFAULT_MODEL}）",
                self.model
            )));
        }
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let text = extract(res.json().await?)?;
        Ok(TranslateResult {
            text,
            engine: if styled {
                format!("Gemini · {} · 風格", self.model)
            } else {
                format!("Gemini · {}", self.model)
            },
            detected_source: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(j: &str) -> Result<String, TranslateError> {
        extract(serde_json::from_str(j).unwrap())
    }

    #[test]
    fn reads_text_and_skips_thoughts() {
        let r = parse(
            r#"{"candidates":[{"content":{"role":"model","parts":[
            {"text":"thinking...","thought":true},{"text":"古老的鑰匙"},{"text":"藏在橋下。\n"}]},
            "finishReason":"STOP"}],"usageMetadata":{"totalTokenCount":42}}"#,
        );
        assert_eq!(r.unwrap(), "古老的鑰匙藏在橋下。");
    }

    #[test]
    fn explains_blocks() {
        let e = parse(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#).unwrap_err();
        assert!(e.to_string().contains("安全過濾"), "{e}");
        let e = parse(r#"{"candidates":[{"finishReason":"SAFETY"}]}"#).unwrap_err();
        assert!(e.to_string().contains("安全過濾"), "{e}");
        let e = parse(r#"{"candidates":[]}"#).unwrap_err();
        assert!(e.to_string().contains("沒有回傳"), "{e}");
    }

    #[test]
    fn model_name_defaults_and_trims_prefix() {
        let g = Gemini::new(
            EngineConfig {
                api_key: Some("k".into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(g.model, DEFAULT_MODEL);
        let g = Gemini::new(
            EngineConfig {
                api_key: Some("k".into()),
                model: Some("models/gemini-3.5-flash-lite".into()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert_eq!(g.model, "gemini-3.5-flash-lite");
        assert!(Gemini::new(EngineConfig::default(), None).is_err());
    }

    /// 對本機假的 Gemini 伺服器跑一次完整翻譯：檢查網址、金鑰標頭、請求內容，以及俚語模式的指示有送出
    #[test]
    fn full_request_against_mock_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tauri::async_runtime::block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tauri::async_runtime::spawn(async move {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 65536];
                let mut req = String::new();
                loop {
                    let n = s.read(&mut buf).await.unwrap();
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if let Some(i) = req.find("\r\n\r\n") {
                        let len: usize = req
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length: ")
                                    .map(|v| v.trim().parse().unwrap())
                            })
                            .unwrap_or(0);
                        if req.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                let body = r#"{"candidates":[{"content":{"parts":[{"text":"他們又削弱了我的本命角色"}]},"finishReason":"STOP"}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                s.write_all(resp.as_bytes()).await.unwrap();
                req
            });
            let g = Gemini::new(
                EngineConfig {
                    api_key: Some("test-key".into()),
                    base_url: Some(format!("http://127.0.0.1:{port}/v1beta")),
                    ..Default::default()
                },
                Some(TranslateStyle {
                    prompt: "保留遊戲黑話".into(),
                    glossary: vec![("nerf".into(), "削弱".into())],
                }),
            )
            .unwrap();
            let out = g
                .translate("They nerfed my main again", "en", "zh-TW")
                .await
                .unwrap();
            assert_eq!(out.text, "他們又削弱了我的本命角色");
            assert_eq!(out.engine, format!("Gemini · {DEFAULT_MODEL} · 風格"));
            let req = server.await.unwrap();
            assert!(
                req.starts_with(&format!(
                    "POST /v1beta/models/{DEFAULT_MODEL}:generateContent HTTP/1.1"
                )),
                "{req}"
            );
            assert!(req.to_lowercase().contains("x-goog-api-key: test-key"));
            let body: serde_json::Value =
                serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
            let sys = body["systemInstruction"]["parts"][0]["text"]
                .as_str()
                .unwrap();
            assert!(
                sys.contains("Traditional Chinese (Taiwan)")
                    && sys.contains("保留遊戲黑話")
                    && sys.contains("nerf → 削弱")
            );
            assert_eq!(
                body["contents"][0]["parts"][0]["text"],
                "They nerfed my main again"
            );
        });
    }

    #[test]
    fn truncated_reply_is_an_error() {
        let r = serde_json::from_str(r#"{"candidates":[{"content":{"parts":[{"text":"半句"}]},"finishReason":"MAX_TOKENS"}]}"#).unwrap();
        assert!(extract(r).unwrap_err().to_string().contains("截斷"));
    }
}
