//! 工作區域遮罩視窗
//!
//! 遮罩是一個全螢幕、透明、無邊框、永遠在最上層的視窗（label = "overlay"，
//! 頁面是 src/overlay.html）。它有兩種模式：
//! - 編輯模式：接收滑鼠，可以拉出 / 移動 / 縮放 / 刪除工作區域
//! - 鎖定模式：滑鼠「穿透」遮罩，遮罩只負責顯示，底下的程式照常操作

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

fn overlay(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window("overlay")
        .ok_or_else(|| "找不到遮罩視窗".to_string())
}

/// 讓遮罩蓋滿滑鼠所在的螢幕（找不到就用主螢幕）
fn cover_screen(w: &WebviewWindow) -> tauri::Result<()> {
    let monitor = match w.cursor_position() {
        Ok(p) => w.monitor_from_point(p.x, p.y)?,
        Err(_) => None,
    };
    let monitor = match monitor {
        Some(m) => Some(m),
        None => w.primary_monitor()?,
    };
    if let Some(m) = monitor {
        w.set_position(*m.position())?;
        w.set_size(*m.size())?;
    }
    Ok(())
}

/// 顯示遮罩。edit = true 為編輯模式，false 為鎖定（點擊穿透）模式
#[tauri::command]
pub fn overlay_show(app: AppHandle, edit: bool) -> Result<(), String> {
    let w = overlay(&app)?;
    let err = |e: tauri::Error| e.to_string();

    if !w.is_visible().map_err(err)? {
        cover_screen(&w).map_err(err)?;
    }
    // 先顯示再設定點擊穿透：Linux 上對尚未顯示的視窗設定穿透會當掉
    w.show().map_err(err)?;
    w.set_ignore_cursor_events(!edit).map_err(err)?;
    if edit {
        w.set_focus().map_err(err)?;
    }
    // 遮罩也是置頂視窗，打開後把 Dock 拉回最上層
    crate::dock::raise(&app);
    app.emit("overlay-mode", if edit { "edit" } else { "locked" })
        .map_err(|e| e.to_string())
}

/// 隱藏遮罩（工作區域會保留，下次顯示時還在）
#[tauri::command]
pub fn overlay_hide(app: AppHandle) -> Result<(), String> {
    let w = overlay(&app)?;
    w.hide().map_err(|e| e.to_string())?;
    app.emit("overlay-mode", "hidden").map_err(|e| e.to_string())
}
