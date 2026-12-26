//! 全域快捷鍵：在任何程式裡按都有效。
//!
//! 按鍵設定存在前端（Dock 的「快捷鍵」卡片），啟動時和每次修改都呼叫 `shortcuts_apply`。
//! 按下時：
//! - `main`（顯示／隱藏翻譯視窗）、`clip`（翻譯剪貼簿）由這裡直接處理
//! - 其他動作送出 `shortcut` 事件，由 Dock 處理（Dock 知道遮罩目前的模式）

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, str::FromStr, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

/// 前端可以設定的動作（其他字串一律拒絕）
pub const ACTIONS: &[&str] = &["main", "clip", "edit", "lock", "toggle", "refresh", "speak"];

/// 快捷鍵 id → 動作
#[derive(Default)]
pub struct ShortcutMap {
    map: Mutex<HashMap<u32, &'static str>>,
}

#[derive(Debug, Deserialize)]
pub struct Binding {
    action: String,
    /// 例如 "Ctrl+Alt+KeyT"；空字串代表不設定
    keys: String,
}

#[derive(Debug, Serialize)]
pub struct BindResult {
    action: String,
    ok: bool,
    error: Option<String>,
}

/// 外掛的處理函式：放開時不做事，避免一次按鍵觸發兩次
pub fn handle<R: Runtime>(app: &AppHandle<R>, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let action = {
        let state = app.state::<ShortcutMap>();
        let map = state.map.lock().unwrap();
        map.get(&shortcut.id()).copied()
    };
    match action {
        Some("main") => toggle_main(app),
        Some("clip") => translate_clipboard(app),
        Some(a) => {
            let _ = app.emit_to("dock", "shortcut", a);
        }
        None => {}
    }
}

fn toggle_main<R: Runtime>(app: &AppHandle<R>) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    let shown = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
    if shown && w.is_focused().unwrap_or(false) {
        let _ = w.hide();
    } else {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn translate_clipboard<R: Runtime>(app: &AppHandle<R>) {
    let text = app.clipboard().read_text().unwrap_or_default();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit_to("main", "translate-text", text);
}

/// 換成新的快捷鍵設定；回傳每個動作是否註冊成功（例如被別的程式佔用）
#[tauri::command]
pub fn shortcuts_apply(
    app: AppHandle,
    state: tauri::State<'_, ShortcutMap>,
    bindings: Vec<Binding>,
) -> Vec<BindResult> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut map = state.map.lock().unwrap();
    map.clear();
    let mut out = Vec::new();
    for b in bindings {
        let Some(action) = ACTIONS.iter().copied().find(|a| *a == b.action) else {
            continue;
        };
        let keys = b.keys.trim();
        if keys.is_empty() {
            continue;
        }
        let result = match Shortcut::from_str(keys) {
            Err(_) => Err("按鍵組合無效".to_string()),
            Ok(sc) if map.contains_key(&sc.id()) => Err("和其他快捷鍵重複".to_string()),
            Ok(sc) => match gs.register(sc) {
                Ok(()) => {
                    map.insert(sc.id(), action);
                    Ok(())
                }
                Err(_) => Err("已被其他程式使用，請換一組".to_string()),
            },
        };
        out.push(BindResult {
            action: action.to_string(),
            ok: result.is_ok(),
            error: result.err(),
        });
    }
    out
}

/// 錄製新快捷鍵時先暫停全部，否則按下的組合會直接觸發動作
#[tauri::command]
pub fn shortcuts_suspend(app: AppHandle, state: tauri::State<'_, ShortcutMap>) {
    let _ = app.global_shortcut().unregister_all();
    state.map.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_key_codes_parse() {
        for k in [
            "Ctrl+Alt+KeyT",
            "Ctrl+Shift+Digit1",
            "Alt+F9",
            "Ctrl+Alt+ArrowUp",
            "Shift+Super+Numpad5",
            "Ctrl+Alt+Backquote",
        ] {
            assert!(Shortcut::from_str(k).is_ok(), "{k}");
        }
        assert!(Shortcut::from_str("Ctrl+Alt").is_err());
    }

    #[test]
    fn frontend_actions_are_all_known() {
        let js = include_str!("../../src/keys.js");
        let ids: Vec<&str> = js
            .lines()
            .filter(|l| l.contains("def: \""))
            .filter_map(|l| l.split("id: \"").nth(1)?.split('"').next())
            .collect();
        assert_eq!(ids.len(), ACTIONS.len());
        for id in ids {
            assert!(ACTIONS.contains(&id), "{id}");
        }
    }
}
