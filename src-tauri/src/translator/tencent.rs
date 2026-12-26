//! 騰訊雲機器翻譯（TextTranslate，API 3.0，簽名方法 v3：TC3-HMAC-SHA256）
//! https://cloud.tencent.com/document/product/551/15619

use super::{api_error, http, sign, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

const HOST: &str = "tmt.tencentcloudapi.com";
const SERVICE: &str = "tmt";
const CONTENT_TYPE: &str = "application/json; charset=utf-8";

pub struct Tencent {
    secret_id: String,
    secret_key: String,
    region: String,
}

impl Tencent {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let secret_id = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入騰訊雲 SecretId".into()))?;
        let secret_key = EngineConfig::get(&cfg.api_secret)
            .ok_or_else(|| TranslateError::Config("請填入騰訊雲 SecretKey".into()))?;
        let region = EngineConfig::get(&cfg.region).unwrap_or("ap-guangzhou");
        Ok(Self {
            secret_id: secret_id.into(),
            secret_key: secret_key.into(),
            region: region.into(),
        })
    }
}

fn code(c: &str) -> &str {
    match c {
        "zh-CN" => "zh",
        other => other, // auto、zh-TW、en、ja、ko、fr、de、es
    }
}

/// TC3-HMAC-SHA256 的 Authorization 標頭
pub fn authorization(
    secret_id: &str,
    secret_key: &str,
    action: &str,
    payload: &str,
    ts: u64,
) -> String {
    let (y, m, d, ..) = sign::utc(ts);
    let date = format!("{y:04}-{m:02}-{d:02}");
    let signed_headers = "content-type;host;x-tc-action";
    let canonical = format!(
        "POST\n/\n\ncontent-type:{CONTENT_TYPE}\nhost:{HOST}\nx-tc-action:{}\n\n{signed_headers}\n{}",
        action.to_lowercase(),
        sign::sha256_hex(payload.as_bytes())
    );
    let scope = format!("{date}/{SERVICE}/tc3_request");
    let to_sign = format!(
        "TC3-HMAC-SHA256\n{ts}\n{scope}\n{}",
        sign::sha256_hex(canonical.as_bytes())
    );
    let k_date = sign::hmac_sha256(format!("TC3{secret_key}").as_bytes(), &date);
    let k_service = sign::hmac_sha256(&k_date, SERVICE);
    let k_signing = sign::hmac_sha256(&k_service, "tc3_request");
    let signature = sign::hex(&sign::hmac_sha256(&k_signing, &to_sign));
    format!("TC3-HMAC-SHA256 Credential={secret_id}/{scope}, SignedHeaders={signed_headers}, Signature={signature}")
}

#[derive(Deserialize)]
struct Resp {
    #[serde(rename = "Response")]
    response: Inner,
}
#[derive(Deserialize)]
struct Inner {
    #[serde(rename = "TargetText")]
    target_text: Option<String>,
    #[serde(rename = "Source")]
    source: Option<String>,
    #[serde(rename = "Error")]
    error: Option<Err>,
}
#[derive(Deserialize)]
struct Err {
    #[serde(rename = "Code")]
    code: String,
    #[serde(rename = "Message")]
    message: String,
}

#[async_trait]
impl Translator for Tencent {
    fn name(&self) -> &'static str {
        "騰訊翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let payload = json!({ "SourceText": text, "Source": code(source), "Target": code(target), "ProjectId": 0 }).to_string();
        let ts = sign::now_secs();
        let res = http()
            .post(format!("https://{HOST}"))
            .header(
                "Authorization",
                authorization(
                    &self.secret_id,
                    &self.secret_key,
                    "TextTranslate",
                    &payload,
                    ts,
                ),
            )
            .header("Content-Type", CONTENT_TYPE)
            .header("Host", HOST)
            .header("X-TC-Action", "TextTranslate")
            .header("X-TC-Timestamp", ts.to_string())
            .header("X-TC-Version", "2018-03-21")
            .header("X-TC-Region", &self.region)
            .body(payload)
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let r: Resp = res.json().await?;
        if let Some(e) = r.response.error {
            let hint = if e.code.starts_with("AuthFailure") {
                "（請確認 SecretId / SecretKey，以及電腦時間是否正確）"
            } else {
                ""
            };
            return Err(TranslateError::Api(format!(
                "騰訊翻譯錯誤 {}：{}{hint}",
                e.code, e.message
            )));
        }
        Ok(TranslateResult {
            text: r.response.target_text.unwrap_or_default(),
            engine: "騰訊翻譯".into(),
            detected_source: r.response.source.filter(|_| source == "auto"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_has_expected_shape() {
        let a = authorization(
            "AKIDtest",
            "secret",
            "TextTranslate",
            r#"{"a":1}"#,
            1551113065,
        );
        assert!(a.starts_with("TC3-HMAC-SHA256 Credential=AKIDtest/2019-02-25/tmt/tc3_request, SignedHeaders=content-type;host;x-tc-action, Signature="));
        let sig = a.rsplit('=').next().unwrap();
        assert_eq!(sig.len(), 64);
        // 同樣的輸入 → 同樣的簽名；內容改一個字 → 簽名不同
        assert_eq!(
            a,
            authorization(
                "AKIDtest",
                "secret",
                "TextTranslate",
                r#"{"a":1}"#,
                1551113065
            )
        );
        assert_ne!(
            a,
            authorization(
                "AKIDtest",
                "secret",
                "TextTranslate",
                r#"{"a":2}"#,
                1551113065
            )
        );
    }
}
