//! Google 翻譯（免費、非官方）
//! 使用 translate.googleapis.com 的 `client=gtx` 介面，也就是許多開源翻譯工具使用的方式。
//! 不需金鑰，但這不是正式公開的 API：沒有服務保證，量大時可能被限流或改版失效。

use super::{api_error, http, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde_json::Value;

pub struct GoogleFree;

#[async_trait]
impl Translator for GoogleFree {
    fn name(&self) -> &'static str {
        "Google 翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        // 用 POST 送文字，避免長文超過網址長度上限
        let res = http()
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", "gtx"),
                ("sl", source),
                ("tl", target),
                ("dt", "t"),
            ])
            .form(&[("q", text)])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }

        // 回應格式：[[["譯文片段","原文片段",...], ...], null, "偵測到的語言", ...]
        let v: Value = res.json().await?;
        let translated: String = v
            .get(0)
            .and_then(Value::as_array)
            .ok_or_else(|| TranslateError::Api("無法解析 Google 回應".into()))?
            .iter()
            .filter_map(|seg| seg.get(0).and_then(Value::as_str))
            .collect();

        Ok(TranslateResult {
            text: translated,
            engine: self.name().into(),
            detected_source: v.get(2).and_then(Value::as_str).map(String::from),
        })
    }
}
