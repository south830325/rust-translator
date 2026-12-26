//! 火山翻譯（火山引擎機器翻譯 TranslateText，版本 2020-06-01，HMAC-SHA256 簽名）
//! https://www.volcengine.com/docs/4640/65067

use super::{http, sign, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

const HOST: &str = "translate.volcengineapi.com";
const QUERY: &str = "Action=TranslateText&Version=2020-06-01";
const REGION: &str = "cn-north-1";
const SERVICE: &str = "translate";

pub struct Volcengine {
    ak: String,
    sk: String,
}

impl Volcengine {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let ak = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入火山引擎 Access Key ID".into()))?;
        let sk = EngineConfig::get(&cfg.api_secret)
            .ok_or_else(|| TranslateError::Config("請填入火山引擎 Secret Access Key".into()))?;
        Ok(Self {
            ak: ak.into(),
            sk: sk.into(),
        })
    }
}

fn code(c: &str) -> &str {
    match c {
        "zh-TW" => "zh-Hant",
        "zh-CN" => "zh",
        other => other,
    }
}

/// 回傳 (X-Date, X-Content-Sha256, Authorization)
pub fn signed_headers(ak: &str, sk: &str, body: &str, ts: u64) -> (String, String, String) {
    let (y, mo, d, h, mi, s) = sign::utc(ts);
    let short = format!("{y:04}{mo:02}{d:02}");
    let x_date = format!("{short}T{h:02}{mi:02}{s:02}Z");
    let hash = sign::sha256_hex(body.as_bytes());
    let names = "content-type;host;x-content-sha256;x-date";
    let canonical = format!(
        "POST\n/\n{QUERY}\ncontent-type:application/json\nhost:{HOST}\nx-content-sha256:{hash}\nx-date:{x_date}\n\n{names}\n{hash}"
    );
    let scope = format!("{short}/{REGION}/{SERVICE}/request");
    let to_sign = format!(
        "HMAC-SHA256\n{x_date}\n{scope}\n{}",
        sign::sha256_hex(canonical.as_bytes())
    );
    let k_date = sign::hmac_sha256(sk.as_bytes(), &short);
    let k_region = sign::hmac_sha256(&k_date, REGION);
    let k_service = sign::hmac_sha256(&k_region, SERVICE);
    let k_signing = sign::hmac_sha256(&k_service, "request");
    let signature = sign::hex(&sign::hmac_sha256(&k_signing, &to_sign));
    let auth = format!(
        "HMAC-SHA256 Credential={ak}/{scope}, SignedHeaders={names}, Signature={signature}"
    );
    (x_date, hash, auth)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Resp {
    #[serde(default)]
    translation_list: Vec<Item>,
    response_metadata: Option<Meta>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    translation: String,
    detected_source_language: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Meta {
    error: Option<Err>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Err {
    code: String,
    message: String,
}

#[async_trait]
impl Translator for Volcengine {
    fn name(&self) -> &'static str {
        "火山翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let lines: Vec<&str> = text.lines().collect();
        let mut body = json!({ "TargetLanguage": code(target), "TextList": lines });
        if source != "auto" {
            body["SourceLanguage"] = json!(code(source)); // 不填 = 自動偵測
        }
        let body = body.to_string();
        let (x_date, hash, auth) = signed_headers(&self.ak, &self.sk, &body, sign::now_secs());
        let res = http()
            .post(format!("https://{HOST}/?{QUERY}"))
            .header("Content-Type", "application/json")
            .header("X-Date", x_date)
            .header("X-Content-Sha256", hash)
            .header("Authorization", auth)
            .body(body)
            .send()
            .await?;
        let status = res.status();
        let text_body = res.text().await?;
        let r: Resp = serde_json::from_str(&text_body).map_err(|_| {
            TranslateError::Api(format!(
                "{status} {}",
                text_body.chars().take(300).collect::<String>()
            ))
        })?;
        if let Some(e) = r.response_metadata.and_then(|m| m.error) {
            return Err(TranslateError::Api(format!(
                "火山翻譯錯誤 {}：{}",
                e.code, e.message
            )));
        }
        if !status.is_success() {
            return Err(TranslateError::Api(format!("火山翻譯回應錯誤（{status}）")));
        }
        let detected = r
            .translation_list
            .first()
            .and_then(|i| i.detected_source_language.clone())
            .filter(|_| source == "auto");
        Ok(TranslateResult {
            text: r
                .translation_list
                .into_iter()
                .map(|i| i.translation)
                .collect::<Vec<_>>()
                .join("\n"),
            engine: "火山翻譯".into(),
            detected_source: detected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_request() {
        let (x_date, hash, auth) = signed_headers("AKLTtest", "sk", r#"{"x":1}"#, 1551113065);
        assert_eq!(x_date, "20190225T164425Z");
        assert_eq!(hash, sign::sha256_hex(br#"{"x":1}"#));
        assert!(auth.starts_with("HMAC-SHA256 Credential=AKLTtest/20190225/cn-north-1/translate/request, SignedHeaders=content-type;host;x-content-sha256;x-date, Signature="));
        assert_eq!(auth.rsplit('=').next().unwrap().len(), 64);
    }
}
