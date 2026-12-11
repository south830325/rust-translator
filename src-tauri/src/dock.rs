//! 右側懸浮 Dock 控制台
//!
//! Dock 是一個透明、無邊框、永遠在最上層的視窗（label = "dock"，頁面 src/dock.html），
//! 貼在螢幕右側、垂直置中。
//!
//! 透明視窗的透明部分預設還是會擋住滑鼠，所以這裡用一個背景執行緒每 33ms 檢查一次
//! 滑鼠位置：滑鼠在 Dock（前端回報的「可點擊範圍」）裡面時接收滑鼠，
//! 離開時切成點擊穿透，讓底下的程式可以正常操作。

use serde::Deserialize;
use std::{sync::Mutex, thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// Dock 視窗大小（邏輯像素）。寬度要容納放大後的圖示、提示文字和設定卡片
pub const DOCK_W: f64 = 420.0;
pub const DOCK_H: f64 = 760.0;

/// 前端回報的可點擊範圍（Dock 頁面裡的 CSS 像素）
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl HitRect {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct DockState {
    rects: Mutex<Vec<HitRect>>,
    /// 主視窗是否置頂（使用者可以在主視窗切換）
    main_on_top: Mutex<bool>,
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            rects: Mutex::default(),
            main_on_top: Mutex::new(true),
        }
    }
}

/// 主視窗的「置頂」開關
#[tauri::command]
pub fn main_set_on_top(
    app: AppHandle,
    state: tauri::State<'_, DockState>,
    on: bool,
) -> Result<(), String> {
    *state.main_on_top.lock().unwrap() = on;
    let w = app.get_webview_window("main").ok_or("找不到主視窗")?;
    w.set_always_on_top(on).map_err(|e| e.to_string())?;
    raise(&app);
    Ok(())
}

/// 重新宣告置頂：其他也設定成「永遠在最上層」的程式（例如部分遊戲、工具）
/// 被打開後可能蓋過我們，這裡把自己的視窗拉回最前面。
/// 順序很重要：主視窗 → 遮罩 → Dock，越後面越上層，Dock 永遠在最上面。
fn reassert_on_top(app: &AppHandle) {
    let visible = |label: &str| {
        app.get_webview_window(label)
            .filter(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
    };
    let main_on_top = app
        .try_state::<DockState>()
        .map(|s| *s.main_on_top.lock().unwrap())
        .unwrap_or(true);
    if main_on_top {
        if let Some(w) = visible("main") {
            let _ = w.set_always_on_top(true);
        }
    }
    if let Some(w) = visible("overlay") {
        let _ = w.set_always_on_top(true);
    }
    if let Some(w) = visible("dock") {
        let _ = w.set_always_on_top(true);
    }
}

#[tauri::command]
pub fn dock_set_hit_rects(state: tauri::State<'_, DockState>, rects: Vec<HitRect>) {
    *state.rects.lock().unwrap() = rects;
}

/// 顯示並聚焦主視窗
#[tauri::command]
pub fn main_show(app: AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("找不到主視窗")?;
    let err = |e: tauri::Error| e.to_string();
    w.unminimize().map_err(err)?;
    w.show().map_err(err)?;
    w.set_focus().map_err(err)
}

/// 結束程式
#[tauri::command]
pub fn app_exit(app: AppHandle) {
    app.exit(0);
}

/// 把 Dock 放到主螢幕右側、垂直置中
fn place(w: &WebviewWindow) -> tauri::Result<()> {
    if let Some(m) = w.primary_monitor()? {
        let s = m.scale_factor();
        let (mw, mh) = (m.size().width as f64, m.size().height as f64);
        let (ww, wh) = (DOCK_W * s, (DOCK_H * s).min(mh));
        w.set_size(PhysicalSize::new(ww.round() as u32, wh.round() as u32))?;
        w.set_position(PhysicalPosition::new(
            m.position().x + (mw - ww).round() as i32,
            m.position().y + ((mh - wh) / 2.0).round() as i32,
        ))?;
    }
    Ok(())
}

/// 讓 Dock 回到所有視窗最上層（遮罩打開後呼叫，避免 Dock 被遮罩蓋住）
pub fn raise(app: &AppHandle) {
    if let Some(d) = app.get_webview_window("dock") {
        let _ = d.set_always_on_top(false);
        let _ = d.set_always_on_top(true);
    }
}

/// 在 setup 裡呼叫：擺放 Dock 並啟動滑鼠偵測
pub fn init(app: &AppHandle) -> tauri::Result<()> {
    app.manage(DockState::default());
    let Some(w) = app.get_webview_window("dock") else {
        return Ok(());
    };
    place(&w)?;
    w.show()?;

    let app = app.clone();
    thread::spawn(move || {
        let mut inside_prev: Option<bool> = None;
        let mut tick: u32 = 0;
        loop {
            thread::sleep(Duration::from_millis(33));
            tick = tick.wrapping_add(1);
            if tick.is_multiple_of(60) {
                reassert_on_top(&app); // 約每 2 秒
            }
            // 同一個執行緒也處理遮罩在鎖定模式下的滑鼠偵測
            crate::overlay::poll(&app);
            let Some(w) = app.get_webview_window("dock") else {
                break;
            };
            if !w.is_visible().unwrap_or(false) {
                continue;
            }
            let (Ok(cur), Ok(pos), Ok(scale)) =
                (w.cursor_position(), w.outer_position(), w.scale_factor())
            else {
                continue;
            };
            // 螢幕座標（實體像素）→ Dock 頁面的 CSS 座標
            let x = (cur.x - pos.x as f64) / scale;
            let y = (cur.y - pos.y as f64) / scale;
            let inside = app
                .state::<DockState>()
                .rects
                .lock()
                .unwrap()
                .iter()
                .any(|r| r.contains(x, y));

            if inside_prev != Some(inside) {
                let _ = w.set_ignore_cursor_events(!inside);
                let _ = app.emit_to("dock", "dock-pointer", inside);
                inside_prev = Some(inside);
            }
        }
    });
    Ok(())
}
