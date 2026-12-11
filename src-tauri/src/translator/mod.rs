//! 翻譯引擎層
//!
//! 新增一個引擎的步驟：
//! 1. 在這個資料夾新增檔案，實作 `Translator` trait
//! 2. 在下面 `pub mod` 加上模組
//! 3. 在 `registry()` 加一筆 `EngineInfo`（名稱、需要哪些設定欄位）
//! 4. 在 `build()` 的 match 加一個分支
//!
//! 前端的下拉選單和設定欄位會自動從 `registry()` 產生，不需要改 HTML。

pub mod deepl;
pub mod google_cloud;
pub mod google_free;
pub mod libre;
pub mod microsoft;
pub mod mymemory;
pub mod openai;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{sync::OnceLock, time::Duration};

#[derive(Debug, thiserror::Error)]
pub enum TranslateError {
    #[error("網路錯誤：{0}")]
    Http(#[from] reqwest::Error),
    #[error("翻譯服務回應錯誤：{0}")]
    Api(String),
    #[error("設定不完整：{0}")]
    Config(String),
    #[error("不支援的翻譯引擎：{0}")]
    UnknownEngine(String),
}

/// 回傳給前端的結果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResult {
    pub text: String,
    pub engine: String,
    pub detected_source: Option<String>,
}

/// 使用者在介面上填的設定，各引擎只取自己需要的欄位
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineConfig {
    pub api_key: Option<String>,
    pub region: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
}

impl EngineConfig {
    /// 取出非空字串
    pub fn get(v: &Option<String>) -> Option<&str> {
        v.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
}

/// 所有翻譯引擎的共同介面
#[async_trait]
pub trait Translator: Send + Sync {
    fn name(&self) -> &'static str;
    /// `source` 可能是 "auto"；語言代碼統一用 en / zh-TW / zh-CN / ja … 格式，
    /// 各引擎自己轉成服務需要的格式
    async fn translate(
        &self,
        text: &str,
        source: &str,
        target: &str,
    ) -> Result<TranslateResult, TranslateError>;
}

// ---------- 引擎清單（給前端產生介面用）----------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldInfo {
    /// 對應 EngineConfig 的欄位：apiKey / region / baseUrl / model
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub secret: bool,
    pub required: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub fields: Vec<FieldInfo>,
}

const fn field(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    secret: bool,
    required: bool,
) -> FieldInfo {
    FieldInfo {
        key,
        label,
        placeholder,
        secret,
        required,
    }
}

pub fn registry() -> Vec<EngineInfo> {
    vec![
        EngineInfo {
            id: "google_free",
            name: "Google 翻譯（免費）",
            note: "使用 Google 翻譯網頁版的非官方介面，免金鑰；量大可能被暫時限流，正式產品建議改用 Google Cloud。",
            fields: vec![],
        },
        EngineInfo {
            id: "google_cloud",
            name: "Google Cloud Translation",
            note: "Google 官方付費 API（每月有免費額度）。在 Google Cloud Console 啟用 Cloud Translation API 並建立 API Key。",
            fields: vec![field("apiKey", "API Key", "AIza...", true, true)],
        },
        EngineInfo {
            id: "deepl",
            name: "DeepL",
            note: "到 deepl.com 申請 API Key；免費版的 key 結尾是 :fx。",
            fields: vec![field("apiKey", "API Key", "xxxx-xxxx:fx", true, true)],
        },
        EngineInfo {
            id: "microsoft",
            name: "Microsoft Translator",
            note: "Azure 的 Translator 服務（每月有免費額度）。區域填 Azure 資源所在地，例如 eastasia；全域資源可留空。",
            fields: vec![
                field("apiKey", "API Key", "Azure Translator 金鑰", true, true),
                field("region", "區域", "eastasia", false, false),
            ],
        },
        EngineInfo {
            id: "openai",
            name: "AI 翻譯（OpenAI 相容）",
            note: "支援 OpenAI、DeepSeek、通義千問、本機 Ollama 等任何 OpenAI 相容 API。Ollama 範例：網址 http://localhost:11434/v1，金鑰留空。",
            fields: vec![
                field("baseUrl", "API 網址", "https://api.openai.com/v1", false, false),
                field("apiKey", "API Key", "sk-...（本機模型可留空）", true, false),
                field("model", "模型", "例如 gpt-4o-mini、deepseek-chat", false, true),
            ],
        },
        EngineInfo {
            id: "libre",
            name: "LibreTranslate",
            note: "開源翻譯服務，可自架（docker run -p 5000:5000 libretranslate/libretranslate）。",
            fields: vec![
                field("baseUrl", "伺服器網址", "http://localhost:5000", false, true),
                field("apiKey", "API Key", "自架通常不需要", true, false),
            ],
        },
        EngineInfo {
            id: "mymemory",
            name: "MyMemory（免費）",
            note: "免金鑰，每日有字數上限；不支援自動偵測，會把來源當成英文。",
            fields: vec![],
        },
    ]
}

/// 依 id 建立引擎
pub fn build(id: &str, cfg: EngineConfig) -> Result<Box<dyn Translator>, TranslateError> {
    Ok(match id {
        "google_free" => Box::new(google_free::GoogleFree),
        "google_cloud" => Box::new(google_cloud::GoogleCloud::new(cfg)?),
        "deepl" => Box::new(deepl::DeepL::new(cfg)?),
        "microsoft" => Box::new(microsoft::Microsoft::new(cfg)?),
        "openai" => Box::new(openai::OpenAi::new(cfg)?),
        "libre" => Box::new(libre::Libre::new(cfg)?),
        "mymemory" => Box::new(mymemory::MyMemory),
        other => return Err(TranslateError::UnknownEngine(other.into())),
    })
}

/// 全部引擎共用一個 HTTP client（連線可重複使用）
pub fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("rust-translator/0.1")
            .build()
            .expect("build http client")
    })
}

/// 把服務回傳的錯誤內容整理成一行
pub async fn api_error(res: reqwest::Response) -> TranslateError {
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    let body: String = body.chars().take(300).collect();
    TranslateError::Api(format!("{status} {body}"))
}
