//! 工作區域遮罩視窗
//!
//! 遮罩是一個全螢幕、透明、無邊框、永遠在最上層的視窗（label = "overlay"，
//! 頁面是 src/overlay.html）。它有兩種模式：
//! - 編輯模式：接收滑鼠，可以拉出 / 移動 / 縮放 / 刪除工作區域
//! - 鎖定模式：滑鼠「穿透」遮罩，遮罩只負責顯示，底下的程式照常操作。
//!   但滑鼠移進某個區域時會顯示它的標籤，標籤本身可以拖曳（移動區域）和解鎖，
//!   其餘地方仍然穿透 —— 由 `poll()` 每 33ms 檢查滑鼠位置來切換。

use crate::dock::HitRect;
use serde::Deserialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

/// 前端回報的區域位置（遮罩頁面的 CSS 像素）
#[derive(Debug, Clone, Deserialize)]
pub struct RegionRect {
    id: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Default)]
pub struct OverlayState {
    locked: Mutex<bool>,
    regions: Mutex<Vec<RegionRect>>,
    /// 鎖定模式下可以點的地方（滑鼠所在區域的標籤；拖曳中則是整個畫面）
    interactive: Mutex<Vec<HitRect>>,
    prev: Mutex<Prev>,
}

/// 上一次的偵測結果，只在有變化時才通知前端
#[derive(Default)]
struct Prev {
    hover: Option<String>,
    interactive: Option<bool>,
    edge: Option<bool>,
    /// 「關閉」要連續幾次才生效（避免單次偵測誤差打斷拖曳）
    off_ticks: u8,
}

/// 開啟立即生效；關閉（離開區域 / 不可點）要連續 2 次（約 66ms）才生效
const OFF_DEBOUNCE: u8 = 2;

/// 前端回報：所有區域位置 + 目前可以點的範圍
#[tauri::command]
pub fn overlay_set_hit(
    state: tauri::State<'_, OverlayState>,
    regions: Vec<RegionRect>,
    interactive: Vec<HitRect>,
) {
    *state.regions.lock().unwrap() = regions;
    *state.interactive.lock().unwrap() = interactive;
}

/// 鎖定模式下的滑鼠偵測（由 dock.rs 的背景執行緒呼叫）
pub fn poll(app: &AppHandle) {
    let Some(state) = app.try_state::<OverlayState>() else {
        return;
    };
    let Some(w) = app.get_webview_window("overlay") else {
        return;
    };
    if !w.is_visible().unwrap_or(false) {
        return; // 遮罩隱藏 = 沒有在工作，不需要偵測
    }
    let (Ok(cur), Ok(pos), Ok(size), Ok(scale)) = (
        w.cursor_position(),
        w.outer_position(),
        w.inner_size(),
        w.scale_factor(),
    ) else {
        return;
    };
    let x = (cur.x - pos.x as f64) / scale;
    let y = (cur.y - pos.y as f64) / scale;
    let (vw, vh) = (size.width as f64 / scale, size.height as f64 / scale);

    // 滑鼠碰到遮罩所在螢幕的邊緣 → 顯示「工作中」黃色邊框（編輯、鎖定模式都有效）
    let on_screen = x >= -1.0 && y >= -1.0 && x <= vw + 1.0 && y <= vh + 1.0;
    let edge = on_screen && (x <= 2.0 || y <= 2.0 || x >= vw - 3.0 || y >= vh - 3.0);

    let locked = *state.locked.lock().unwrap();
    // 滑鼠在哪個區域裡（後畫的在上面，所以從後面找）；只有鎖定模式需要
    let hover = if locked {
        state
            .regions
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|r| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
            .map(|r| r.id.clone())
    } else {
        None
    };
    let interactive = locked
        && state
            .interactive
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains(x, y));

    // 先決定要做什麼、更新紀錄並「放開鎖」，再呼叫視窗相關的 API。
    // 視窗 API 會等主執行緒處理；若這時還握著鎖，而主執行緒正好在 overlay_show 裡等同一把鎖，就會互相卡死。
    let (hover, interactive, hover_changed, interactive_changed, edge_changed) = {
        let mut prev = state.prev.lock().unwrap();
        // 「變少」（離開區域、變成不可點）要連續 OFF_DEBOUNCE 次才算數；「變多」立即生效
        let losing = locked
            && ((prev.interactive == Some(true) && !interactive)
                || (prev.hover.is_some() && hover != prev.hover));
        let apply = if losing {
            prev.off_ticks = prev.off_ticks.saturating_add(1);
            prev.off_ticks >= OFF_DEBOUNCE
        } else {
            true
        };
        let (hover, interactive) = if apply {
            prev.off_ticks = 0;
            (hover, interactive)
        } else {
            (prev.hover.clone(), prev.interactive.unwrap_or(false))
        };
        let hc = locked && prev.hover != hover;
        let ic = locked && prev.interactive != Some(interactive);
        let ec = prev.edge != Some(edge);
        if locked {
            prev.hover = hover.clone();
            prev.interactive = Some(interactive);
        }
        prev.edge = Some(edge);
        (hover, interactive, hc, ic, ec)
    };
    if edge_changed {
        let _ = app.emit_to("overlay", "overlay-edge", edge);
    }
    if hover_changed {
        let _ = app.emit_to("overlay", "overlay-hover", hover);
    }
    if interactive_changed {
        let _ = w.set_ignore_cursor_events(!interactive);
    }
}

fn set_locked(app: &AppHandle, locked: bool) {
    if let Some(state) = app.try_state::<OverlayState>() {
        *state.locked.lock().unwrap() = locked;
        // 重設，讓 poll() 重新判斷並通知
        *state.prev.lock().unwrap() = Prev::default();
    }
}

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
    // 編輯與鎖定模式都置頂，開其他程式也不會蓋住遮罩
    w.set_always_on_top(true).map_err(err)?;
    // 先顯示再設定點擊穿透：Linux 上對尚未顯示的視窗設定穿透會當掉
    w.show().map_err(err)?;
    w.set_ignore_cursor_events(!edit).map_err(err)?;
    set_locked(&app, !edit);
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
    set_locked(&app, false);
    w.hide().map_err(|e| e.to_string())?;
    app.emit("overlay-mode", "hidden")
        .map_err(|e| e.to_string())
}
