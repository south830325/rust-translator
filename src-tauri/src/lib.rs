mod account;
mod dock;
mod japanese;
mod migrate;
mod ocr;
mod offline;
mod overlay;
mod report;
mod secrets;
mod shortcuts;
mod translator;
mod tts;

use serde::Deserialize;
use tauri::Manager;
use translator::{EngineConfig, EngineInfo, TranslateResult, TranslateStyle};

/// 前端傳進來的翻譯請求
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranslateRequest {
    text: String,
    source: String, // "auto" 或語言代碼，如 "en"
    target: String, // 例如 "zh-TW"
    engine: String, // 引擎 id，見 translator::registry()
    #[serde(default)]
    config: EngineConfig,
    /// 翻譯風格（插件設定的俚語模式、詞庫等）；只有 AI 引擎會用到
    #[serde(default)]
    style: Option<TranslateStyle>,
}

/// 版本編號（例如「v0.1.0 0b066e7 12/12 20:40」），用來確認執行中的是哪一版
pub fn build_id() -> String {
    format!(
        "v{} {}",
        env!("CARGO_PKG_VERSION"),
        option_env!("BUILD_ID").unwrap_or("dev")
    )
}

#[tauri::command]
fn app_build() -> String {
    build_id()
}

/// 列出所有可用的翻譯引擎與其設定欄位，前端據此產生下拉選單
#[tauri::command]
fn list_engines() -> Vec<EngineInfo> {
    translator::registry()
}

/// 執行翻譯：invoke("translate", { req: {...} })
#[tauri::command]
async fn translate(
    app: tauri::AppHandle,
    req: TranslateRequest,
) -> Result<TranslateResult, String> {
    let text = req.text.trim();
    if text.is_empty() {
        return Err("請輸入要翻譯的文字".into());
    }
    if req.source != "auto" && req.source == req.target {
        return Err("來源語言和目標語言相同".into());
    }

    // 離線翻譯：模型在本機，翻譯在隱藏的 engine 視窗裡跑（見 offline.rs）
    if req.engine == "offline" {
        return offline::translate(&app, text, &req.source, &req.target).await;
    }
    let mut config = req.config;
    secrets::fill(&req.engine, &mut config); // 金鑰存在認證管理員，這裡才補上
    let engine = translator::build(&req.engine, config, req.style).map_err(|e| e.to_string())?;
    engine
        .translate(text, &req.source, &req.target)
        .await
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    migrate::run(&context.config().identifier);
    tauri::Builder::default()
        // 只允許開一份（要最先註冊）：再點一次圖示時，把已經在執行的主視窗叫出來
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = dock::main_show(app.clone());
        }))
        // 剪貼簿（給 Dock 插件用；權限只開給 dock 視窗，見 capabilities/dock-plugins.json）
        .plugin(tauri_plugin_clipboard_manager::init())
        // 全域快捷鍵（按鍵設定由 Dock 傳進來，見 shortcuts.rs）
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcuts::handle)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            app_build,
            tts::tts_voices,
            tts::tts_speak,
            japanese::jp_furigana,
            japanese::dict_status,
            japanese::dict_install,
            japanese::dict_delete,
            japanese::dict_lookup,
            offline::offline_done,
            offline::offline_file,
            offline::offline_list,
            offline::offline_delete,
            offline::offline_plan,
            offline::offline_updates,
            offline::offline_update,
            secrets::secret_set,
            secrets::secrets_export,
            report::report_log,
            report::report_info,
            report::report_redact,
            report::report_open_github,
            report::report_save,
            account::account_providers,
            account::account_login,
            account::account_status,
            account::account_logout,
            account::cloud_upload,
            account::cloud_download,
            shortcuts::shortcuts_apply,
            shortcuts::shortcuts_suspend,
            list_engines,
            translate,
            overlay::overlay_show,
            overlay::overlay_hide,
            overlay::overlay_set_hit,
            ocr::ocr_region,
            ocr::list_ocr_engines,
            ocr::capture_excludes_overlay,
            ocr::capture_probe,
            ocr::glass_capture,
            ocr::ocr_language_status,
            ocr::ocr_install_languages,
            dock::dock_set_hit_rects,
            dock::main_show,
            dock::main_set_on_top,
            dock::app_exit
        ])
        // 共用狀態要在建立視窗之前註冊：設定檔裡的視窗會比 setup 更早建立，
        // 視窗一載入就可能呼叫用到這些狀態的指令（例如主視窗的置頂開關）
        .manage(overlay::OverlayState::default())
        .manage(offline::OfflineState::default())
        .manage(account::AccountState::default())
        .manage(shortcuts::ShortcutMap::default())
        .manage(dock::DockState::default())
        .manage(japanese::DictState::default())
        .setup(|app| {
            report::init(app.handle()); // 錯誤記錄（最先，之後的錯誤才記得到）
            ocr::tesseract::init(app.handle()); // 內建 Tesseract 的位置
            dock::init(app.handle())?;
            Ok(())
        })
        // 關閉主視窗時只是隱藏：程式繼續在右側 Dock 執行，從 Dock 的「結束」離開
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let _ = window.hide();
            }
            // 遮罩按 Alt+F4 = 隱藏；Dock 和離線引擎不能被關掉（關掉就要重開程式才會回來）
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == "overlay" {
                    let _ = overlay::overlay_hide(window.app_handle().clone());
                }
            }
            // 點了主視窗或遮罩會讓它跑到最前面（可能蓋住 Dock），馬上把 Dock 拉回最上層
            tauri::WindowEvent::Focused(true) if matches!(window.label(), "overlay" | "main") => {
                dock::raise(window.app_handle());
            }
            _ => {}
        })
        .run(context)
        .expect("error while running tauri application");
}
