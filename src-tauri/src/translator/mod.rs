//! 翻譯引擎層
//!
//! 新增一個引擎的步驟：
//! 1. 在這個資料夾新增檔案，實作 `Translator` trait
//! 2. 在下面 `pub mod` 加上模組
//! 3. 在 `registry()` 加一筆 `EngineInfo`（名稱、需要哪些設定欄位）
//! 4. 在 `build()` 的 match 加一個分支
//!
//! 前端的下拉選單和設定欄位會自動從 `registry()` 產生，不需要改 HTML。

pub mod baidu;
pub mod caiyun;
pub mod claude;
pub mod deepl;
pub mod gemini;
pub mod google_cloud;
pub mod google_free;
pub mod libre;
pub mod microsoft;
pub mod mymemory;
pub mod openai;
pub mod papago;
pub mod sign;
pub mod tencent;
pub mod volcengine;
pub mod youdao;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{sync::OnceLock, time::Duration};

#[derive(Debug, thiserror::Error)]
pub enum TranslateError {
    #[error("網路錯誤：{0}")]
    Http(reqwest::Error),
    #[error("翻譯服務回應錯誤：{0}")]
    Api(String),
    #[error("設定不完整：{0}")]
    Config(String),
    #[error("不支援的翻譯引擎：{0}")]
    UnknownEngine(String),
}

/// 網路錯誤的訊息不帶網址：網址裡可能有金鑰或要翻譯的文字
impl From<reqwest::Error> for TranslateError {
    fn from(e: reqwest::Error) -> Self {
        Self::Http(e.without_url())
    }
}

/// 回傳給前端的結果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResult {
    pub text: String,
    pub engine: String,
    pub detected_source: Option<String>,
}

/// AI 的回覆有長度上限：被截斷的譯文少了後半段，不能當成翻好了
pub const TRUNCATED: &str = "內容太長，譯文被截斷，沒有翻完。請分成幾段再翻譯";

/// 使用者在介面上填的設定，各引擎只取自己需要的欄位
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineConfig {
    pub api_key: Option<String>,
    /// 第二把金鑰（百度、有道、騰訊、火山、Papago 都是「ID + 密鑰」兩組）
    pub api_secret: Option<String>,
    pub region: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
}

/// 翻譯風格：由插件（例如「翻譯品質核心」）設定，附加在 AI 翻譯的指令後面。
/// 一般翻譯引擎（Google、DeepL…）沒有辦法接受指令，會忽略。
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateStyle {
    /// 額外指示，例如「保留網路迷因、遊戲黑話與口語語氣，不要直譯」
    #[serde(default)]
    pub prompt: String,
    /// 詞庫：[原文, 建議譯法]
    #[serde(default)]
    pub glossary: Vec<(String, String)>,
}

impl TranslateStyle {
    pub const MAX_PROMPT: usize = 2000;
    pub const MAX_TERMS: usize = 60;

    /// 組成要附加在 system prompt 後面的文字。
    /// 詞庫只放「這段文字裡真的有出現」的詞（不分大小寫），避免整本詞庫塞給模型。
    pub fn instructions(&self, text: &str) -> Option<String> {
        let prompt: String = self.prompt.trim().chars().take(Self::MAX_PROMPT).collect();
        let lower = text.to_lowercase();
        let terms: Vec<String> = self
            .glossary
            .iter()
            .map(|(a, b)| (a.trim(), b.trim()))
            .filter(|(a, b)| !a.is_empty() && !b.is_empty() && a.chars().count() <= 80)
            .filter(|(a, _)| contains_term(&lower, &a.to_lowercase()))
            .take(Self::MAX_TERMS)
            .map(|(a, b)| format!("- {a} → {}", b.chars().take(120).collect::<String>()))
            .collect();
        if prompt.is_empty() && terms.is_empty() {
            return None;
        }
        let mut out = String::new();
        if !prompt.is_empty() {
            out.push_str("Additional style instructions from the user:\n");
            out.push_str(&prompt);
        }
        if !terms.is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(
                "Glossary of slang / jargon found in this text. Prefer these renderings, \
                 adapting them naturally to the sentence:\n",
            );
            out.push_str(&terms.join("\n"));
        }
        Some(out)
    }
}

/// 文字裡有沒有這個詞。英文詞要對齊單字開頭（"l" 不會比對到 "hello"）；
/// 3 個字母以上的英文詞允許後面接字尾（"nerf" 可以比對到 "nerfed"），
/// 2 個字母以下的要整個單字（"op"、"gg"、"w"）。中日文直接找子字串。
fn contains_term(text: &str, term: &str) -> bool {
    if !term.is_ascii() {
        return text.contains(term);
    }
    let is_word = |c: char| c.is_ascii_alphanumeric();
    let whole = term.chars().count() <= 2;
    text.match_indices(term).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + term.len()..].chars().next();
        let start_ok = !(before.is_some_and(is_word) && term.starts_with(is_word));
        let end_ok = !whole || !(after.is_some_and(is_word) && term.ends_with(is_word));
        start_ok && end_ok
    })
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
            id: "offline",
            name: "離線翻譯（本機）",
            note: "在自己的電腦上翻譯，不用網路、不用金鑰、文字不會送出去（Mozilla Firefox 翻譯的同一套引擎和模型）。第一次翻譯某個語言組合時會自動下載模型（每組約 17–44 MB），之後就能離線使用。中日韓等語言會經由英文中轉。",
            fields: vec![],
        },
        EngineInfo {
            id: "gemini",
            name: "Google Gemini",
            note: "Google 的 AI 模型。到 Google AI Studio（aistudio.google.com）按「Get API key」建立金鑰（有免費額度）。模型留空會用 gemini-3.8-flash；想更快更便宜可以改成 gemini-3.5-flash-lite。俚語模式（翻譯品質核心）也會套用。",
            fields: vec![
                field("apiKey", "API Key", "AIza...", true, true),
                field("model", "模型", "留空 = gemini-3.8-flash", false, false),
            ],
        },
        EngineInfo {
            id: "claude",
            name: "Claude（Anthropic）",
            note: "Anthropic 的 AI 模型。到 console.anthropic.com 建立 API Key。模型留空會用 claude-haiku-5-5（快、便宜）；想要更好的品質可以填 claude-sonnet-5-6。俚語模式也會套用。",
            fields: vec![
                field("apiKey", "API Key", "sk-ant-...", true, true),
                field("model", "模型", "留空 = claude-haiku-5-5", false, false),
            ],
        },
        EngineInfo {
            id: "baidu",
            name: "百度翻譯",
            note: "到百度翻譯開放平台（fanyi-api.baidu.com）註冊、開通「通用文本翻譯」，在管理控制台取得 APP ID 和密鑰。標準版每月有免費額度。",
            fields: vec![
                field("apiKey", "APP ID", "2015063000000001", false, true),
                field("apiSecret", "密鑰", "", true, true),
            ],
        },
        EngineInfo {
            id: "youdao",
            name: "有道翻譯（有道智雲）",
            note: "到有道智雲（ai.youdao.com）建立應用並綁定「文本翻譯」服務，取得應用 ID 和應用密鑰。新帳戶有體驗金。",
            fields: vec![
                field("apiKey", "應用 ID", "", false, true),
                field("apiSecret", "應用密鑰", "", true, true),
            ],
        },
        EngineInfo {
            id: "papago",
            name: "Papago（NAVER）",
            note: "韓文翻譯特別好。到 NAVER Cloud Platform 開通 Papago Translation、建立 Application，取得 Client ID 和 Client Secret。",
            fields: vec![
                field("apiKey", "Client ID", "", false, true),
                field("apiSecret", "Client Secret", "", true, true),
            ],
        },
        EngineInfo {
            id: "caiyun",
            name: "彩雲小譯",
            note: "中日英翻譯很順。到彩雲科技開放平台（platform.caiyunapp.com）申請小譯 Token（每月有免費額度）。",
            fields: vec![field("apiKey", "Token", "", true, true)],
        },
        EngineInfo {
            id: "tencent",
            name: "騰訊翻譯（騰訊雲）",
            note: "到騰訊雲開通「機器翻譯」，在「訪問管理 → API 密鑰」建立 SecretId / SecretKey。每月有免費額度。請確認電腦時間正確（簽名會檢查時間）。",
            fields: vec![
                field("apiKey", "SecretId", "AKID...", false, true),
                field("apiSecret", "SecretKey", "", true, true),
                field("region", "地域", "留空 = ap-guangzhou", false, false),
            ],
        },
        EngineInfo {
            id: "volcengine",
            name: "火山翻譯（字節跳動）",
            note: "到火山引擎開通「機器翻譯」，在「訪問控制 → 密鑰管理」建立 Access Key。每月前 200 萬字免費。",
            fields: vec![
                field("apiKey", "Access Key ID", "AKLT...", false, true),
                field("apiSecret", "Secret Access Key", "", true, true),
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
pub fn build(
    id: &str,
    cfg: EngineConfig,
    style: Option<TranslateStyle>,
) -> Result<Box<dyn Translator>, TranslateError> {
    Ok(match id {
        "google_free" => Box::new(google_free::GoogleFree),
        "google_cloud" => Box::new(google_cloud::GoogleCloud::new(cfg)?),
        "deepl" => Box::new(deepl::DeepL::new(cfg)?),
        "microsoft" => Box::new(microsoft::Microsoft::new(cfg)?),
        "openai" => Box::new(openai::OpenAi::new(cfg, style)?),
        "gemini" => Box::new(gemini::Gemini::new(cfg, style)?),
        "claude" => Box::new(claude::Claude::new(cfg, style)?),
        "baidu" => Box::new(baidu::Baidu::new(cfg)?),
        "youdao" => Box::new(youdao::Youdao::new(cfg)?),
        "papago" => Box::new(papago::Papago::new(cfg)?),
        "caiyun" => Box::new(caiyun::Caiyun::new(cfg)?),
        "tencent" => Box::new(tencent::Tencent::new(cfg)?),
        "volcengine" => Box::new(volcengine::Volcengine::new(cfg)?),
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
            .user_agent("mask-translator/0.1")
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

#[cfg(test)]
mod tests {
    use super::TranslateStyle;

    fn style() -> TranslateStyle {
        TranslateStyle {
            prompt: "保留網路迷因與口語語氣，不要直譯".into(),
            glossary: vec![
                ("nerf".into(), "削弱".into()),
                ("GG".into(), "GG（認輸）".into()),
                ("ツンデレ".into(), "傲嬌".into()),
            ],
        }
    }

    #[test]
    fn glossary_only_includes_terms_in_text() {
        let s = style()
            .instructions("They NERFED my main again, gg")
            .unwrap();
        assert!(s.contains("不要直譯"));
        assert!(s.contains("- nerf → 削弱"));
        assert!(s.contains("- GG → GG（認輸）"));
        assert!(!s.contains("傲嬌"));
    }

    #[test]
    fn short_english_terms_need_whole_words() {
        use super::contains_term as has;
        assert!(has("gg wp", "gg"));
        assert!(!has("eggs", "gg"));
        assert!(has("big w for us", "w"));
        assert!(!has("hello world", "l"));
        assert!(has("they nerfed it", "nerf"));
        assert!(!has("unnerfable", "nerf"));
        assert!(has("so based.", "based"));
        assert!(has("ツンデレすぎ", "ツンデレ"));
    }

    #[test]
    fn empty_style_adds_nothing() {
        let empty = TranslateStyle::default();
        assert!(empty.instructions("hello").is_none());
        let only_terms = TranslateStyle {
            prompt: " ".into(),
            ..style()
        };
        assert!(only_terms.instructions("nothing relevant").is_none());
    }

    #[test]
    fn network_errors_hide_the_url() {
        let e = tauri::async_runtime::block_on(async {
            reqwest::Client::new()
                .get("https://127.0.0.1:1/x")
                .query(&[("key", "SECRET")])
                .send()
                .await
                .unwrap_err()
        });
        assert!(!super::TranslateError::from(e)
            .to_string()
            .contains("SECRET"));
    }
}
