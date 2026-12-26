//! 百度翻譯（通用翻譯 API）：https://fanyi-api.baidu.com/
//! sign = md5(appid + q + salt + 密鑰)，q 簽名時不做 URL encode

use super::{api_error, http, sign, EngineConfig, TranslateError, TranslateResult, Translator};
use async_trait::async_trait;
use serde::Deserialize;

pub struct Baidu {
    app_id: String,
    secret: String,
}

impl Baidu {
    pub fn new(cfg: EngineConfig) -> Result<Self, TranslateError> {
        let app_id = EngineConfig::get(&cfg.api_key)
            .ok_or_else(|| TranslateError::Config("請填入百度翻譯 APP ID".into()))?;
        let secret = EngineConfig::get(&cfg.api_secret)
            .ok_or_else(|| TranslateError::Config("請填入百度翻譯密鑰".into()))?;
        Ok(Self {
            app_id: app_id.into(),
            secret: secret.into(),
        })
    }
}

fn code(c: &str) -> &str {
    match c {
        "zh-TW" => "cht",
        "zh-CN" => "zh",
        "ja" => "jp",
        "ko" => "kor",
        "fr" => "fra",
        "es" => "spa",
        other => other, // auto、en、de
    }
}

pub fn make_sign(app_id: &str, q: &str, salt: &str, secret: &str) -> String {
    sign::md5_hex(&format!("{app_id}{q}{salt}{secret}"))
}

#[derive(Deserialize)]
struct Resp {
    from: Option<String>,
    #[serde(default)]
    trans_result: Vec<Item>,
    error_code: Option<serde_json::Value>,
    error_msg: Option<String>,
}
#[derive(Deserialize)]
struct Item {
    dst: String,
}

fn error_text(code: &str, msg: &str) -> String {
    let hint = match code {
        "52003" => "APP ID 不正確或服務沒開通",
        "54001" => "簽名錯誤：請確認密鑰",
        "54003" => "請求太頻繁",
        "54004" => "帳戶餘額不足",
        "58001" => "不支援這個語言方向",
        _ => "",
    };
    format!(
        "百度翻譯錯誤 {code}：{msg}{}",
        if hint.is_empty() {
            String::new()
        } else {
            format!("（{hint}）")
        }
    )
}

#[async_trait]
impl Translator for Baidu {
    fn name(&self) -> &'static str {
        "百度翻譯"
    }

    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError> {
        let salt = sign::salt();
        let s = make_sign(&self.app_id, text, &salt, &self.secret);
        let res = http()
            .post("https://fanyi-api.baidu.com/api/trans/vip/translate")
            .form(&[
                ("q", text),
                ("from", code(source)),
                ("to", code(target)),
                ("appid", &self.app_id),
                ("salt", &salt),
                ("sign", &s),
            ])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(api_error(res).await);
        }
        let r: Resp = res.json().await?;
        if let Some(c) = r.error_code {
            let c = c
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| c.to_string());
            if c != "52000" {
                return Err(TranslateError::Api(error_text(
                    &c,
                    r.error_msg.as_deref().unwrap_or(""),
                )));
            }
        }
        // 多行原文會拆成多筆結果
        let text = r
            .trans_result
            .into_iter()
            .map(|i| i.dst)
            .collect::<Vec<_>>()
            .join("\n");
        Ok(TranslateResult {
            text,
            engine: "百度翻譯".into(),
            detected_source: r.from.filter(|_| source == "auto"),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sign_matches_official_example() {
        // 百度官方文件的範例：appid=2015063000000001 q=apple salt=1435660288 密鑰=12345678
        assert_eq!(
            super::make_sign("2015063000000001", "apple", "1435660288", "12345678"),
            "f89f9594663708c1605f3d736d01d2d4"
        );
    }
}
