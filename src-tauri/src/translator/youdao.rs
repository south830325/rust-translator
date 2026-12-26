//! 有道智雲（文本翻譯 API）：https://ai.youdao.com/
//! sign = sha256(應用ID + input + salt + curtime + 應用密鑰)；input：q 超過 20 字時取「前 10 字 + 長度 + 後 10 字」

use super::{api_error, http, sign, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;

pub struct Youdao {
    app_key: String,
    secret: String,
}

impl Youdao {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let app_key = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入有道應用 ID".into()))?;
        let secret = EngineConfig::get(&cfg.api_secret)
            .ok_or_else(|| TranslateError::Config("請填入有道應用密鑰".into()))?;
        Ok(Self {
            app_key: app_key.into(),
            secret: secret.into(),
        })
    }
}

fn code(c: &str) -> &str {
    match c {
        "zh-TW" => "zh-CHT",
        "zh-CN" => "zh-CHS",
        other => other, // auto、en、ja、ko、fr、de、es
    }
}

/// 簽名用的 input（以字元計算，不是位元組）
pub fn truncate(q: &str) -> String {
    let chars: Vec<char> = q.chars().collect();
    if chars.len() <= 20 {
        return q.to_string();
    }
    let head: String = chars[..10].iter().collect();
    let tail: String = chars[chars.len() - 10..].iter().collect();
    format!("{head}{}{tail}", chars.len())
}

pub fn make_sign(app_key: &str, q: &str, salt: &str, curtime: &str, secret: &str) -> String {
    sign::sha256_hex(format!("{app_key}{}{salt}{curtime}{secret}", truncate(q)).as_bytes())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resp {
    error_code: String,
    #[serde(default)]
    translation: Vec<String>,
    l: Option<String>,
}

#[async_trait]
impl Translator for Youdao {
    fn name(&self) -> &'static str {
        "有道翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let salt = sign::salt();
        let curtime = sign::now_secs().to_string();
        let s = make_sign(&self.app_key, text, &salt, &curtime, &self.secret);
        let res = http()
            .post("https://openapi.youdao.com/api")
            .form(&[
                ("q", text),
                ("from", code(source)),
                ("to", code(target)),
                ("appKey", &self.app_key),
                ("salt", &salt),
                ("sign", &s),
                ("signType", "v3"),
                ("curtime", &curtime),
            ])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let r: Resp = res.json().await?;
        if r.error_code != "0" {
            let hint = match r.error_code.as_str() {
                "108" => "應用 ID 不正確",
                "202" => "簽名錯誤：請確認應用密鑰",
                "401" => "帳戶已欠費",
                "411" => "請求太頻繁",
                _ => "請查有道智雲的錯誤碼說明",
            };
            return Err(TranslateError::Api(format!(
                "有道翻譯錯誤 {}（{hint}）",
                r.error_code
            )));
        }
        let detected =
            r.l.as_deref()
                .and_then(|l| l.split('2').next())
                .map(String::from)
                .filter(|_| source == "auto");
        Ok(TranslateResult {
            text: r.translation.join("\n"),
            engine: "有道翻譯".into(),
            detected_source: detected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_by_characters() {
        assert_eq!(truncate("短い文"), "短い文");
        let long = "一二三四五六七八九十abcdefghijklmnopqrstuvwxyz";
        assert_eq!(long.chars().count(), 36);
        assert_eq!(truncate(long), "一二三四五六七八九十36qrstuvwxyz");
    }

    #[test]
    fn sign_is_sha256_of_parts() {
        let s = make_sign("app", "hello", "salt", "100", "sec");
        assert_eq!(s, sign::sha256_hex(b"apphellosalt100sec"));
    }
}
