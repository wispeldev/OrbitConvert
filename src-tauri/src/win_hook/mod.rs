pub mod hook;
pub mod shell_detect;

pub use hook::{
    clamp_to_monitor_work_area, set_radial_overlay_bounds, set_trigger_hotkey, start_mouse_hook,
    HookEvent,
};
pub use shell_detect::{detect_files_at_cursor, is_explorer_or_desktop_window};

use tauri::AppHandle;

#[derive(Debug, Clone)]
pub struct HookTriggerEvent {
    pub files: Vec<String>,
    pub cursor_x: i32,
    pub cursor_y: i32,
}

pub fn start_hooks(_app: AppHandle) {
    // Phase 2 orchestration wires `start_mouse_hook` to Tauri events and `AppState`.
}

pub fn stop_hooks() {
    // Cleanup hook resources on shutdown.
}
