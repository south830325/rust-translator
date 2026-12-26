//! 翻譯引擎的金鑰：存在系統的認證管理員（Windows 認證管理員），不放在網頁的 localStorage。
//!
//! 前端只知道「這個欄位有沒有存」，翻譯時由這裡把金鑰補進設定（`fill`）。
//! 認證管理員不能用時（例如部分 Linux），`secret_set` 會回傳錯誤，前端就照舊存在本機設定裡。

use crate::translator::{registry, EngineConfig};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

const SERVICE: &str = "Mask Translator";

/// 讀過的金鑰留在記憶體，自動翻譯時不用每次都問系統；None = 確定沒有存
static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// 只接受引擎清單裡標成「機密」的欄位，回傳認證管理員裡的名稱
fn account(engine: &str, field: &str) -> Result<String, String> {
    registry()
        .iter()
        .find(|e| e.id == engine)
        .and_then(|e| e.fields.iter().find(|f| f.key == field && f.secret))
        .map(|f| format!("engine:{engine}:{}", f.key))
        .ok_or_else(|| "無效的金鑰欄位".to_string())
}

fn entry(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, account).map_err(|e| e.to_string())
}

fn remember(account: &str, value: Option<String>) {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(HashMap::new)
        .insert(account.to_string(), value);
}

fn load(account: &str) -> Option<String> {
    {
        let c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = c.as_ref().and_then(|m| m.get(account)) {
            return v.clone();
        }
    }
    match entry(account).ok()?.get_password() {
        Ok(v) => {
            remember(account, Some(v.clone()));
            Some(v)
        }
        Err(keyring::Error::NoEntry) => {
            remember(account, None);
            None
        }
        Err(_) => None, // 暫時讀不到：不要記住，下次再試
    }
}

/// 儲存或清除（value 空字串）一個金鑰
#[tauri::command]
pub fn secret_set(engine: String, field: String, value: String) -> Result<(), String> {
    let account = account(&engine, &field)?;
    let value = value.trim();
    let e = entry(&account)?;
    if value.is_empty() {
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(format!("無法清除金鑰：{e}")),
        }
        remember(&account, None);
    } else {
        e.set_password(value)
            .map_err(|e| format!("無法存到系統認證管理員：{e}"))?;
        remember(&account, Some(value.to_string()));
    }
    Ok(())
}

/// 全部已存的金鑰 { 引擎: { 欄位: 值 } }。只給雲端同步用（前端會先用同步密碼加密才上傳）
#[tauri::command]
pub fn secrets_export() -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for e in registry() {
        for f in e.fields.iter().filter(|f| f.secret) {
            if let Some(v) = load(&format!("engine:{}:{}", e.id, f.key)) {
                out.entry(e.id.into()).or_default().insert(f.key.into(), v);
            }
        }
    }
    out
}

/// 翻譯前把沒帶到的金鑰補進設定
pub fn fill(engine: &str, cfg: &mut EngineConfig) {
    for (field, slot) in [
        ("apiKey", &mut cfg.api_key),
        ("apiSecret", &mut cfg.api_secret),
    ] {
        if EngineConfig::get(slot).is_none() {
            if let Ok(a) = account(engine, field) {
                *slot = load(&a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_secret_fields_are_accepted() {
        assert_eq!(account("claude", "apiKey").unwrap(), "engine:claude:apiKey");
        assert!(account("baidu", "apiKey").is_err()); // APP ID 不是機密
        assert!(account("claude", "model").is_err());
        assert!(account("google", "refresh").is_err()); // 碰不到登入憑證
    }

    #[test]
    fn fill_uses_saved_key_but_keeps_explicit_one() {
        remember("engine:deepl:apiKey", Some("saved".into()));
        let mut cfg = EngineConfig::default();
        fill("deepl", &mut cfg);
        assert_eq!(cfg.api_key.as_deref(), Some("saved"));
        cfg.api_key = Some("typed".into());
        fill("deepl", &mut cfg);
        assert_eq!(cfg.api_key.as_deref(), Some("typed"));
    }

    #[test]
    fn all_secret_fields_can_be_filled() {
        for e in registry() {
            for f in e.fields.iter().filter(|f| f.secret) {
                assert!(
                    ["apiKey", "apiSecret"].contains(&f.key),
                    "{}:{}",
                    e.id,
                    f.key
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn live_credential_store() {
        let set = |v: &str| secret_set("papago".into(), "apiSecret".into(), v.into());
        set("測試-key").unwrap();
        *CACHE.lock().unwrap() = None; // 不看記憶體，真的從系統讀
        assert_eq!(load("engine:papago:apiSecret").as_deref(), Some("測試-key"));
        assert_eq!(secrets_export()["papago"]["apiSecret"], "測試-key");
        set("").unwrap();
        *CACHE.lock().unwrap() = None;
        assert_eq!(load("engine:papago:apiSecret"), None);
    }
}
