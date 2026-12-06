pub mod config;
pub mod converters;
pub mod tools;
pub mod types;
pub mod win_hook;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};
use tokio::sync::RwLock;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::converters::ConverterRegistry;
use crate::types::{
    AppConfig, ConvertOptions, DetectedTools, FileCategory, HistoryEntry, ProgressStatus,
    ProgressUpdate, RadialMenuPayload, ThemeId,
};
use crate::win_hook::hook::{RADIAL_WINDOW_HEIGHT, RADIAL_WINDOW_WIDTH};
use crate::win_hook::HookEvent;

const PROGRESS_CAPSULE_WIDTH: f64 = 380.0;
const PROGRESS_CAPSULE_HEIGHT: f64 = 130.0;
const PROGRESS_CAPSULE_MARGIN: f64 = 16.0;

pub struct AppState {
    pub config: Arc<RwLock<AppConfig>>,
    pub tools: Arc<RwLock<DetectedTools>>,
    pub history: Arc<RwLock<Vec<HistoryEntry>>>,
    pub registry: Arc<ConverterRegistry>,
    pub hook_enabled: Arc<AtomicBool>,
    pub radial_open: Arc<AtomicBool>,
}

fn hide_radial_overlay(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.radial_open.store(false, Ordering::SeqCst);
    }
    win_hook::set_radial_overlay_bounds(None);
    if let Some(win) = app.get_webview_window("radial-overlay") {
        let _ = win.emit("radial://dismiss", ());
        let _ = win.hide();
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RadialMouseUpPayload {
    cursor_x: i32,
    cursor_y: i32,
}

fn is_turkish_locale(pref: &str) -> bool {
    match pref.trim().to_ascii_lowercase().as_str() {
        "tr" => true,
        "en" => false,
        _ => {
            #[cfg(windows)]
            {
                use windows::Win32::Globalization::GetUserDefaultUILanguage;
                let lang_id = unsafe { GetUserDefaultUILanguage() };
                (lang_id & 0x03FF) == 0x001F
            }
            #[cfg(not(windows))]
            {
                std::env::var("LANG")
                    .map(|v| v.to_ascii_lowercase().starts_with("tr"))
                    .unwrap_or(false)
            }
        }
    }
}

fn apply_liquid_glass_backdrop(win: &WebviewWindow, theme: ThemeId) {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        };

        if let Ok(raw_hwnd) = win.hwnd() {
            let hwnd = windows::Win32::Foundation::HWND(raw_hwnd.0);
            let is_light = matches!(theme, ThemeId::LiquidGlassLight);
            let dark_mode: i32 = if is_light { 0 } else { 1 };
            let corner_pref: u32 = DWMWCP_ROUND.0 as u32;
            let acrylic_type: u32 = DWMSBT_TRANSIENTWINDOW.0 as u32;
            let mica_type: u32 = DWMSBT_MAINWINDOW.0 as u32;

            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&dark_mode as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&corner_pref as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                );
                if DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    (&acrylic_type as *const u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
                .is_err()
                {
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_SYSTEMBACKDROP_TYPE,
                        (&mica_type as *const u32).cast(),
                        std::mem::size_of::<u32>() as u32,
                    );
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (win, theme);
    }
}

fn show_settings_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("settings-dashboard") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn toggle_settings_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("settings-dashboard") {
        let visible = win.is_visible().unwrap_or(false);
        let minimized = win.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = win.hide();
        } else {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}

fn get_primary_work_area() -> (i32, i32, i32, i32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        };

        let mut rc = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut rc as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if ok.is_ok() {
            return (rc.left, rc.top, rc.right, rc.bottom);
        }
    }
    (0, 0, 1920, 1040)
}

fn position_progress_capsule(win: &WebviewWindow) {
    let (left, top, right, bottom) = get_primary_work_area();
    let scale = win.scale_factor().unwrap_or(1.0);
    let (win_w, win_h) = match win.outer_size() {
        Ok(size) if size.width > 0 && size.height > 0 => (size.width as i32, size.height as i32),
        _ => (
            (PROGRESS_CAPSULE_WIDTH * scale).round() as i32,
            (PROGRESS_CAPSULE_HEIGHT * scale).round() as i32,
        ),
    };
    let margin = (PROGRESS_CAPSULE_MARGIN * scale).round() as i32;
    let x = (right - win_w - margin).max(left);
    let y = (bottom - win_h - margin).max(top);
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

fn is_same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

async fn open_radial_for_files(
    app: &AppHandle,
    files: Vec<String>,
    cursor_x: i32,
    cursor_y: i32,
    explicit_window_pos: Option<(i32, i32)>,
) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }

    let state = app.state::<AppState>();
    let cfg = state.config.read().await.clone();
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();

    let is_tr = is_turkish_locale(&cfg.language);
    let display_name = if paths.len() > 1 {
        if is_tr {
            format!("{} dosya", paths.len())
        } else {
            format!("{} files", paths.len())
        }
    } else {
        paths[0]
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| files[0].clone())
    };

    let paths_for_size = paths.clone();
    let total_size_bytes = tokio::task::spawn_blocking(move || {
        paths_for_size
            .iter()
            .map(|p| converters::dir_or_file_size(p))
            .fold(0u64, |acc, s| acc.saturating_add(s))
    })
    .await
    .unwrap_or(0);

    let category = FileCategory::classify_paths(&paths);
    let tools = state.tools.read().await.clone();
    let actions = state.registry.actions_for_paths(&paths, &tools);

    let win = app
        .get_webview_window("radial-overlay")
        .ok_or_else(|| "radial-overlay window not found".to_string())?;

    let (win_w, win_h) = match win.outer_size() {
        Ok(size) if size.width > 0 && size.height > 0 => (size.width as i32, size.height as i32),
        _ => {
            let scale = win.scale_factor().unwrap_or(1.0);
            (
                (RADIAL_WINDOW_WIDTH as f64 * scale).round() as i32,
                (RADIAL_WINDOW_HEIGHT as f64 * scale).round() as i32,
            )
        }
    };

    let (window_x, window_y) = match explicit_window_pos {
        Some(pos) => pos,
        None => win_hook::clamp_to_monitor_work_area(cursor_x, cursor_y, win_w, win_h),
    };

    let payload = RadialMenuPayload {
        files,
        display_name,
        total_size_bytes,
        category,
        cursor_x,
        cursor_y,
        window_x,
        window_y,
        actions,
        theme: cfg.theme,
        missing_tool_behavior: cfg.missing_tool_behavior,
        sound_enabled: cfg.sound_enabled,
        language: cfg.language,
    };

    win_hook::set_radial_overlay_bounds(Some((window_x, window_y, win_w, win_h)));
    state.radial_open.store(true, Ordering::SeqCst);

    let _ = win.set_position(PhysicalPosition::new(window_x, window_y));
    let _ = win.show();
    let _ = win.set_focus();
    win.emit("radial://open", &payload)
        .map_err(|e| format!("Failed to emit radial://open: {e}"))?;

    Ok(())
}

fn ensure_demo_target(category: Option<FileCategory>) -> Result<Vec<String>, String> {
    let demo_dir = std::env::temp_dir().join("orbitconvert-demo");
    std::fs::create_dir_all(&demo_dir)
        .map_err(|e| format!("Failed to create demo directory: {e}"))?;

    let target = match category.unwrap_or(FileCategory::Image) {
        FileCategory::Folder => {
            let folder = demo_dir.join("OrnekKlasor");
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("Failed to create demo folder: {e}"))?;
            let note = folder.join("readme.txt");
            if !note.exists() {
                let _ = std::fs::write(&note, "OrbitConvert demo klasörü");
            }
            folder
        }
        FileCategory::Data => {
            let file = demo_dir.join("ornek-veri.json");
            std::fs::write(
                &file,
                "{\n  \"app\": \"OrbitConvert\",\n  \"mode\": \"demo\",\n  \"items\": [1, 2, 3]\n}\n",
            )
            .map_err(|e| format!("Failed to write demo JSON: {e}"))?;
            file
        }
        FileCategory::Document => {
            let file = demo_dir.join("ornek-belge.md");
            std::fs::write(
                &file,
                "# OrbitConvert Demo\n\nRadyal menü test belgesi.\n",
            )
            .map_err(|e| format!("Failed to write demo Markdown: {e}"))?;
            file
        }
        FileCategory::Archive => {
            let file = demo_dir.join("ornek-arsiv.zip");
            if !file.exists() {
                let f = std::fs::File::create(&file)
                    .map_err(|e| format!("Failed to create demo zip: {e}"))?;
                let mut zip = zip::ZipWriter::new(f);
                let opts = zip::write::SimpleFileOptions::default();
                zip.start_file("readme.txt", opts)
                    .map_err(|e| format!("Zip error: {e}"))?;
                use std::io::Write;
                zip.write_all(b"OrbitConvert demo archive")
                    .map_err(|e| format!("Zip write error: {e}"))?;
                zip.finish().map_err(|e| format!("Zip finish error: {e}"))?;
            }
            file
        }
        FileCategory::Audio => {
            let file = demo_dir.join("ornek-ses.mp3");
            if !file.exists() {
                let _ = std::fs::write(&file, b"ID3");
            }
            file
        }
        FileCategory::Video => {
            let file = demo_dir.join("ornek-video.mp4");
            if !file.exists() {
                let _ = std::fs::write(&file, b"");
            }
            file
        }
        FileCategory::Ebook => {
            let file = demo_dir.join("ornek-kitap.epub");
            if !file.exists() {
                let _ = std::fs::write(&file, b"");
            }
            file
        }
        FileCategory::Office => {
            let file = demo_dir.join("ornek-rapor.docx");
            if !file.exists() {
                let _ = std::fs::write(&file, b"");
            }
            file
        }
        FileCategory::Image | FileCategory::Mixed | FileCategory::Unknown => {
            let file = demo_dir.join("ornek-gorsel.png");
            if !file.exists() {
                let img = image::RgbaImage::from_fn(128, 128, |x, y| {
                    image::Rgba([
                        (x * 2) as u8,
                        (y * 2) as u8,
                        220u8.saturating_sub(((x + y) / 2) as u8),
                        255,
                    ])
                });
                img.save(&file)
                    .map_err(|e| format!("Failed to create demo PNG: {e}"))?;
            }
            file
        }
    };

    Ok(vec![target.to_string_lossy().into_owned()])
}

async fn trigger_demo_radial_inner(
    app: &AppHandle,
    category: Option<FileCategory>,
) -> Result<(), String> {
    let files = tokio::task::spawn_blocking(move || ensure_demo_target(category))
        .await
        .map_err(|e| format!("Demo task failed: {e}"))??;

    let (left, top, right, bottom) = get_primary_work_area();
    let center_x = (left + right) / 2;
    let center_y = (top + bottom) / 2;

    open_radial_for_files(app, files, center_x, center_y, None).await
}

async fn apply_and_save_config(
    app: &AppHandle,
    state: &AppState,
    new_config: AppConfig,
) -> Result<(), String> {
    let old_autostart = state.config.read().await.autostart;
    if new_config.autostart != old_autostart {
        config::set_autostart(new_config.autostart)?;
    }

    state
        .hook_enabled
        .store(new_config.enable_explorer_hook, Ordering::Relaxed);
    win_hook::set_trigger_hotkey(&new_config.trigger_hotkey);

    config::save_config(app, &new_config)?;
    *state.config.write().await = new_config.clone();

    if let Some(dash) = app.get_webview_window("settings-dashboard") {
        apply_liquid_glass_backdrop(&dash, new_config.theme);
    }

    let _ = app.emit("config://updated", &new_config);
    Ok(())
}

#[tauri::command]
async fn get_config(state: tauri::State<'_, AppState>) -> Result<AppConfig, String> {
    Ok(state.config.read().await.clone())
}

#[tauri::command]
async fn save_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    apply_and_save_config(&app, &state, config).await
}

#[tauri::command]
async fn update_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    new_config: AppConfig,
) -> Result<(), String> {
    apply_and_save_config(&app, &state, new_config).await
}

#[tauri::command]
async fn get_tools(state: tauri::State<'_, AppState>) -> Result<DetectedTools, String> {
    Ok(state.tools.read().await.clone())
}

#[tauri::command]
async fn get_detected_tools(state: tauri::State<'_, AppState>) -> Result<DetectedTools, String> {
    Ok(state.tools.read().await.clone())
}

#[tauri::command]
async fn rescan_tools(state: tauri::State<'_, AppState>) -> Result<DetectedTools, String> {
    let cfg = state.config.read().await.clone();
    let detected = tools::detect_all_tools(&cfg).await;
    *state.tools.write().await = detected.clone();
    Ok(detected)
}

#[tauri::command]
async fn get_history(state: tauri::State<'_, AppState>) -> Result<Vec<HistoryEntry>, String> {
    Ok(state.history.read().await.clone())
}

#[tauri::command]
async fn clear_history(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    config::save_history(&app, &[])?;
    state.history.write().await.clear();
    Ok(())
}

#[tauri::command]
async fn dismiss_radial(app: tauri::AppHandle) -> Result<(), String> {
    hide_radial_overlay(&app);
    Ok(())
}

#[tauri::command]
async fn hide_progress_capsule(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("progress-capsule") {
        win.hide()
            .map_err(|e| format!("Failed to hide progress-capsule: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
async fn reveal_in_explorer(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    #[cfg(windows)]
    {
        if target.exists() {
            let raw_arg = format!("/select,\"{}\"", target.display());
            std::process::Command::new("explorer.exe")
                .raw_arg(raw_arg)
                .spawn()
                .map_err(|e| format!("Explorer başlatılamadı: {e}"))?;
            return Ok(());
        }
        if let Some(parent) = target.parent().filter(|p| p.exists()) {
            let raw_arg = format!("\"{}\"", parent.display());
            std::process::Command::new("explorer.exe")
                .raw_arg(raw_arg)
                .spawn()
                .map_err(|e| format!("Explorer başlatılamadı: {e}"))?;
            return Ok(());
        }
        Err(format!("Dosya veya klasör bulunamadı: {path}"))
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Explorer yalnızca Windows'ta desteklenir".to_string())
    }
}

#[tauri::command]
async fn trigger_demo_radial(
    app: tauri::AppHandle,
    category: Option<FileCategory>,
) -> Result<(), String> {
    trigger_demo_radial_inner(&app, category).await
}

#[tauri::command]
async fn open_external_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Yalnızca http(s) bağlantıları açılabilir".to_string());
    }
    hide_radial_overlay(&app);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .creation_flags(CREATE_NO_WINDOW_FLAG)
            .spawn()
            .map_err(|e| format!("Tarayıcı açılamadı: {e}"))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Yalnızca Windows desteklenir".to_string())
    }
}

#[tauri::command]
async fn start_conversion(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    files: Vec<String>,
    converter_id: String,
    action_id: String,
    target_ext: Option<String>,
    options: Option<ConvertOptions>,
) -> Result<String, String> {
    if files.is_empty() {
        return Err("Dönüştürülecek dosya seçilmedi".to_string());
    }

    hide_radial_overlay(&app);

    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let converter = state
        .registry
        .get(&converter_id)
        .or_else(|| {
            if action_id.starts_with("archive_")
                || action_id == "extract_archive"
                || action_id.starts_with("repack_")
            {
                state.registry.get("archive")
            } else {
                paths
                    .first()
                    .and_then(|p| p.extension().and_then(|e| e.to_str()))
                    .and_then(|ext| state.registry.find_for_extension(ext).into_iter().next())
            }
        })
        .ok_or_else(|| format!("Dönüştürücü bulunamadı: {converter_id}"))?;

    let cfg = state.config.read().await.clone();
    let tools = state.tools.read().await.clone();
    let history_arc = state.history.clone();

    let mut opts = options.unwrap_or_default();
    if opts.action_id.is_empty() {
        opts.action_id = action_id.clone();
    }
    if opts.target_ext.is_none() {
        opts.target_ext = target_ext.clone();
    }
    if opts.output_behavior.is_none() {
        opts.output_behavior = Some(cfg.output_behavior);
    }

    let is_preset_compress =
        opts.action_id == "compress_balanced" || opts.action_id == "compress_high";
    if opts.quality.is_none() && !is_preset_compress {
        let extra_has_quality = opts
            .extra
            .as_ref()
            .and_then(|v| v.get("quality"))
            .is_some();
        if !extra_has_quality {
            opts.quality = Some(cfg.default_quality);
        }
    }

    let should_delete_source = opts
        .delete_source
        .unwrap_or(cfg.delete_source_after_success);

    let job_id = uuid::Uuid::new_v4().to_string();
    let category = FileCategory::classify_paths(&paths);
    let primary_source = files[0].clone();
    let total_files = files.len();

    let paths_for_size = paths.clone();
    let input_size_bytes = tokio::task::spawn_blocking(move || {
        paths_for_size
            .iter()
            .map(|p| converters::dir_or_file_size(p))
            .fold(0u64, |acc, s| acc.saturating_add(s))
    })
    .await
    .unwrap_or(0);

    if let Some(capsule) = app.get_webview_window("progress-capsule") {
        position_progress_capsule(&capsule);
        let _ = capsule.show();
    }

    let initial_label = opts.action_id.clone();
    let _ = app.emit(
        "conversion://progress",
        ProgressUpdate {
            job_id: job_id.clone(),
            file_index: 0,
            total_files,
            source_path: primary_source.clone(),
            output_path: None,
            action_label: initial_label.clone(),
            input_size_bytes,
            output_size_bytes: 0,
            percent: 0.0,
            status: ProgressStatus::Queued,
            message: Some("Dönüşüm başlatılıyor...".to_string()),
            elapsed_ms: 0,
        },
    );

    let app_handle = app.clone();
    let job_id_ret = job_id.clone();

    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ProgressUpdate>();
        let last_label = Arc::new(std::sync::Mutex::new(initial_label));

        let forward_app = app_handle.clone();
        let forward_label = last_label.clone();
        let forward_job_id = job_id.clone();
        let forwarder = tauri::async_runtime::spawn(async move {
            while let Some(mut update) = rx.recv().await {
                if !update.action_label.is_empty() {
                    if let Ok(mut guard) = forward_label.lock() {
                        *guard = update.action_label.clone();
                    }
                }
                // Hold final Completed/Failed status until post-processing & history save finish.
                if matches!(
                    update.status,
                    ProgressStatus::Completed | ProgressStatus::Failed
                ) {
                    update.status = ProgressStatus::Running;
                    if update.file_index + 1 < update.total_files {
                        update.percent = (((update.file_index + 1) as f32)
                            / (update.total_files.max(1) as f32))
                            * 100.0;
                    }
                }
                update.job_id = forward_job_id.clone();
                let _ = forward_app.emit("conversion://progress", &update);
            }
        });

        let result = converter.convert(&paths, &opts, &tools, tx).await;
        let _ = forwarder.await;

        let action_label = last_label
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| opts.action_id.clone());
        let duration_ms = started.elapsed().as_millis() as u64;

        match result {
            Ok(output_paths) => {
                if should_delete_source && !output_paths.is_empty() {
                    let all_outputs_exist = output_paths.iter().all(|o| o.exists());
                    if all_outputs_exist {
                        let srcs = paths.clone();
                        let outs = output_paths.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            for src in &srcs {
                                if src.exists() && !outs.iter().any(|out| is_same_path(src, out)) {
                                    let _ = trash::delete(src);
                                }
                            }
                        })
                        .await;
                    }
                }

                let outs_for_size = output_paths.clone();
                let output_size_bytes = tokio::task::spawn_blocking(move || {
                    outs_for_size
                        .iter()
                        .map(|p| converters::dir_or_file_size(p))
                        .fold(0u64, |acc, s| acc.saturating_add(s))
                })
                .await
                .unwrap_or(0);

                let output_strings: Vec<String> = output_paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                let primary_output = output_strings.first().cloned();

                let entry = HistoryEntry {
                    id: job_id.clone(),
                    timestamp: chrono::Utc::now(),
                    source_paths: files,
                    output_paths: output_strings,
                    action_id: opts.action_id,
                    converter_id,
                    category,
                    input_size_bytes,
                    output_size_bytes,
                    success: true,
                    duration_ms,
                    error_message: None,
                };

                {
                    let mut guard = history_arc.write().await;
                    guard.insert(0, entry);
                    guard.truncate(cfg.max_history_entries.max(1));
                    let _ = config::save_history(&app_handle, &guard);
                }

                let _ = app_handle.emit(
                    "conversion://progress",
                    ProgressUpdate {
                        job_id,
                        file_index: total_files.saturating_sub(1),
                        total_files,
                        source_path: primary_source,
                        output_path: primary_output,
                        action_label,
                        input_size_bytes,
                        output_size_bytes,
                        percent: 100.0,
                        status: ProgressStatus::Completed,
                        message: Some("Dönüşüm tamamlandı".to_string()),
                        elapsed_ms: duration_ms,
                    },
                );
            }
            Err(err) => {
                let err_msg = err.to_string();
                let entry = HistoryEntry {
                    id: job_id.clone(),
                    timestamp: chrono::Utc::now(),
                    source_paths: files,
                    output_paths: Vec::new(),
                    action_id: opts.action_id,
                    converter_id,
                    category,
                    input_size_bytes,
                    output_size_bytes: 0,
                    success: false,
                    duration_ms,
                    error_message: Some(err_msg.clone()),
                };

                {
                    let mut guard = history_arc.write().await;
                    guard.insert(0, entry);
                    guard.truncate(cfg.max_history_entries.max(1));
                    let _ = config::save_history(&app_handle, &guard);
                }

                let _ = app_handle.emit(
                    "conversion://progress",
                    ProgressUpdate {
                        job_id,
                        file_index: total_files.saturating_sub(1),
                        total_files,
                        source_path: primary_source,
                        output_path: None,
                        action_label,
                        input_size_bytes,
                        output_size_bytes: 0,
                        percent: 0.0,
                        status: ProgressStatus::Failed,
                        message: Some(err_msg),
                        elapsed_ms: duration_ms,
                    },
                );
            }
        }
    });

    Ok(job_id_ret)
}

fn setup_tray(app: &tauri::App, language: &str) -> tauri::Result<()> {
    let is_tr = is_turkish_locale(language);
    let item_settings = MenuItem::with_id(
        app,
        "settings",
        if is_tr {
            "Ayarlar & Geçmiş"
        } else {
            "Settings & History"
        },
        true,
        None::<&str>,
    )?;
    let item_test = MenuItem::with_id(
        app,
        "test-radial",
        if is_tr {
            "Test Radyal Menü"
        } else {
            "Test Radial Menu"
        },
        true,
        None::<&str>,
    )?;
    let item_quit = MenuItem::with_id(
        app,
        "quit",
        if is_tr { "Çıkış" } else { "Quit" },
        true,
        None::<&str>,
    )?;

    let menu = Menu::with_items(app, &[&item_settings, &item_test, &item_quit])?;

    let icon = match app.default_window_icon().cloned() {
        Some(icon) => icon,
        None => tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))?,
    };

    TrayIconBuilder::with_id("orbit-tray")
        .icon(icon)
        .tooltip("OrbitConvert")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "settings" => show_settings_window(app),
            "test-radial" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = trigger_demo_radial_inner(&handle, None).await;
                });
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_settings_window(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

#[cfg(windows)]
struct SingleInstanceGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn acquire_single_instance_or_focus_existing() -> Option<SingleInstanceGuard> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    unsafe {
        let Ok(handle) = CreateMutexW(None, false, w!("Local\\OrbitConvert_SingleInstance_Mutex"))
        else {
            return None;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            if let Ok(hwnd) = FindWindowW(None, w!("OrbitConvert")) {
                if !hwnd.0.is_null() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_or_focus_existing() {
        Some(guard) => guard,
        None => return,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if window.label() == "settings-dashboard" {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
            tauri::WindowEvent::Focused(false) => {
                if window.label() == "radial-overlay" {
                    hide_radial_overlay(window.app_handle());
                }
            }
            _ => {}
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let loaded_config = config::load_config(&handle);
            let loaded_history = config::load_history(&handle);
            let initial_theme = loaded_config.theme;
            let initial_autostart = loaded_config.autostart;
            let initial_language = loaded_config.language.clone();
            let initial_hotkey = loaded_config.trigger_hotkey.clone();
            let hook_enabled = Arc::new(AtomicBool::new(loaded_config.enable_explorer_hook));
            let radial_open = Arc::new(AtomicBool::new(false));

            let state = AppState {
                config: Arc::new(RwLock::new(loaded_config.clone())),
                tools: Arc::new(RwLock::new(DetectedTools::default())),
                history: Arc::new(RwLock::new(loaded_history)),
                registry: Arc::new(ConverterRegistry::new()),
                hook_enabled: hook_enabled.clone(),
                radial_open: radial_open.clone(),
            };

            let tools_arc = state.tools.clone();
            tauri::async_runtime::spawn(async move {
                let detected = tools::detect_all_tools(&loaded_config).await;
                *tools_arc.write().await = detected;
            });

            app.manage(state);
            setup_tray(app, &initial_language)?;

            if initial_autostart {
                let _ = config::set_autostart(true);
            }

            if let Some(dash) = handle.get_webview_window("settings-dashboard") {
                apply_liquid_glass_backdrop(&dash, initial_theme);
            }

            if !std::env::args().any(|a| a == "--minimized") {
                show_settings_window(&handle);
            }

            let (hook_tx, mut hook_rx) = tokio::sync::mpsc::unbounded_channel::<HookEvent>();
            if let Err(err) =
                win_hook::hook::start_mouse_hook(hook_tx, hook_enabled, radial_open)
            {
                eprintln!("Warning: failed to start Windows mouse hook: {err}");
            } else {
                win_hook::set_trigger_hotkey(&initial_hotkey);
            }

            let hook_app = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(event) = hook_rx.recv().await {
                    match event {
                        HookEvent::RadialTrigger {
                            cursor_x,
                            cursor_y,
                            window_x,
                            window_y,
                            files,
                        } => {
                            if files.is_empty() {
                                continue;
                            }
                            if let Err(err) = open_radial_for_files(
                                &hook_app,
                                files,
                                cursor_x,
                                cursor_y,
                                Some((window_x, window_y)),
                            )
                            .await
                            {
                                eprintln!("Failed to open radial overlay: {err}");
                            }
                        }
                        HookEvent::RadialMouseUp { cursor_x, cursor_y } => {
                            if let Some(win) = hook_app.get_webview_window("radial-overlay") {
                                let _ = win.emit(
                                    "radial://mouse-up",
                                    RadialMouseUpPayload { cursor_x, cursor_y },
                                );
                            }
                        }
                        HookEvent::RadialDismiss => {
                            hide_radial_overlay(&hook_app);
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            update_config,
            get_tools,
            get_detected_tools,
            rescan_tools,
            get_history,
            clear_history,
            dismiss_radial,
            hide_progress_capsule,
            reveal_in_explorer,
            trigger_demo_radial,
            open_external_url,
            start_conversion,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OrbitConvert Tauri application");
}
