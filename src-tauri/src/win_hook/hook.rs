use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, OnceLock};

use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HC_ACTION, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONDOWN,
};

use super::shell_detect::{detect_files_at_cursor, is_explorer_or_desktop_window};

pub const RADIAL_WINDOW_WIDTH: i32 = 560;
pub const RADIAL_WINDOW_HEIGHT: i32 = 560;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookEvent {
    RadialTrigger {
        cursor_x: i32,
        cursor_y: i32,
        window_x: i32,
        window_y: i32,
        files: Vec<String>,
    },
    RadialMouseUp {
        cursor_x: i32,
        cursor_y: i32,
    },
    RadialDismiss,
}

#[derive(Debug, Clone, Copy)]
struct RadialRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl RadialRect {
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerBinding {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub middle_button: bool,
}

impl Default for TriggerBinding {
    fn default() -> Self {
        Self {
            ctrl: true,
            shift: true,
            alt: false,
            middle_button: false,
        }
    }
}

impl TriggerBinding {
    pub fn parse(spec: &str) -> Self {
        let lower = spec.to_ascii_lowercase();
        let ctrl = lower.contains("ctrl");
        let shift = lower.contains("shift");
        let alt = lower.contains("alt");
        let middle_button = lower.contains("middle");
        if !middle_button && !ctrl && !shift && !alt {
            return Self::default();
        }
        Self {
            ctrl,
            shift,
            alt,
            middle_button,
        }
    }

    fn modifiers_match(&self) -> bool {
        let ctrl_down = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift_down = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
        let alt_down = unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } < 0;
        (!self.ctrl || ctrl_down)
            && (!self.shift || shift_down)
            && (!self.alt || alt_down)
            && (self.ctrl || !ctrl_down)
            && (self.shift || !shift_down)
            && (self.alt || !alt_down)
    }
}

struct HookShared {
    tx: Mutex<UnboundedSender<HookEvent>>,
    enabled: Mutex<Arc<AtomicBool>>,
    radial_open: Mutex<Arc<AtomicBool>>,
    radial_rect: Mutex<Option<RadialRect>>,
    trigger_binding: Mutex<TriggerBinding>,
    armed: AtomicBool,
    detect_tx: std_mpsc::Sender<(i32, i32)>,
}

static HOOK_SHARED: OnceLock<Arc<HookShared>> = OnceLock::new();
static HOOK_STARTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn clamp_rect_to_work_area(
    cursor_x: i32,
    cursor_y: i32,
    win_w: i32,
    win_h: i32,
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
) -> (i32, i32) {
    let w = win_w.max(0);
    let h = win_h.max(0);
    let ideal_x = cursor_x - w / 2;
    let ideal_y = cursor_y - h / 2;

    let max_x = (work_right - w).max(work_left);
    let max_y = (work_bottom - h).max(work_top);

    (ideal_x.clamp(work_left, max_x), ideal_y.clamp(work_top, max_y))
}

/// Center an overlay window of `(win_w, win_h)` on `(cursor_x, cursor_y)` and clamp it
/// cleanly inside the target monitor's `rcWork` work area.
pub fn clamp_to_monitor_work_area(
    cursor_x: i32,
    cursor_y: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    let pt = POINT {
        x: cursor_x,
        y: cursor_y,
    };
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    if unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        let rc = info.rcWork;
        clamp_rect_to_work_area(
            cursor_x,
            cursor_y,
            win_w,
            win_h,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
        )
    } else {
        (cursor_x - win_w / 2, cursor_y - win_h / 2)
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code != HC_ACTION as i32 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let msg = w_param.0 as u32;
    if msg != WM_LBUTTONDOWN
        && msg != WM_LBUTTONUP
        && msg != WM_RBUTTONDOWN
        && msg != WM_MBUTTONDOWN
        && msg != WM_MBUTTONUP
    {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let Some(shared) = HOOK_SHARED.get() else {
        return CallNextHookEx(None, n_code, w_param, l_param);
    };

    let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
    let binding = shared
        .trigger_binding
        .lock()
        .map(|g| *g)
        .unwrap_or_default();

    let is_trigger_down = (binding.middle_button && msg == WM_MBUTTONDOWN)
        || (!binding.middle_button && msg == WM_LBUTTONDOWN);
    let is_trigger_up = (binding.middle_button && msg == WM_MBUTTONUP)
        || (!binding.middle_button && msg == WM_LBUTTONUP);

    if is_trigger_down {
        let is_enabled = shared
            .enabled
            .lock()
            .map(|guard| guard.load(Ordering::Relaxed))
            .unwrap_or(false);

        if is_enabled && binding.modifiers_match() {
            let hwnd = windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(info.pt);
            if is_explorer_or_desktop_window(hwnd) {
                shared.armed.store(true, Ordering::SeqCst);
                let _ = shared.detect_tx.send((info.pt.x, info.pt.y));
                // Consume the click immediately without blocking the hook callback.
                return LRESULT(1);
            }
        }
    }

    if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
        let is_radial_open = shared
            .radial_open
            .lock()
            .map(|guard| guard.load(Ordering::Relaxed))
            .unwrap_or(false);

        if is_radial_open {
            let inside_radial = shared
                .radial_rect
                .lock()
                .ok()
                .and_then(|guard| *guard)
                .map(|rc| rc.contains(info.pt.x, info.pt.y))
                .unwrap_or(false);

            if !inside_radial {
                if let Ok(guard) = shared.radial_open.lock() {
                    guard.store(false, Ordering::SeqCst);
                }
                if let Ok(mut guard) = shared.radial_rect.lock() {
                    *guard = None;
                }
                if let Ok(tx) = shared.tx.lock() {
                    let _ = tx.send(HookEvent::RadialDismiss);
                }
            }
        }
    } else if is_trigger_up && shared.armed.swap(false, Ordering::SeqCst) {
        if let Ok(tx) = shared.tx.lock() {
            let _ = tx.send(HookEvent::RadialMouseUp {
                cursor_x: info.pt.x,
                cursor_y: info.pt.y,
            });
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}

/// Update the active trigger shortcut binding (e.g., "Ctrl+Shift+LeftClick", "Ctrl+Alt+LeftClick", "MiddleClick").
pub fn set_trigger_hotkey(hotkey: &str) {
    if let Some(shared) = HOOK_SHARED.get() {
        if let Ok(mut guard) = shared.trigger_binding.lock() {
            *guard = TriggerBinding::parse(hotkey);
        }
    }
}

/// Update the active screen bounding rectangle of the radial overlay window so outside clicks dismiss immediately.
pub fn set_radial_overlay_bounds(bounds: Option<(i32, i32, i32, i32)>) {
    if let Some(shared) = HOOK_SHARED.get() {
        if let Ok(mut guard) = shared.radial_rect.lock() {
            *guard = bounds.map(|(x, y, w, h)| RadialRect {
                left: x,
                top: y,
                right: x + w.max(0),
                bottom: y + h.max(0),
            });
        }
    }
}

/// Start the global low-level mouse hook (`WH_MOUSE_LL`) on a dedicated Win32 thread
/// with a `GetMessageW` pump and a dedicated STA shell-detection worker thread.
pub fn start_mouse_hook(
    tx: UnboundedSender<HookEvent>,
    enabled: Arc<AtomicBool>,
    radial_open: Arc<AtomicBool>,
) -> Result<(), String> {
    if HOOK_STARTED.load(Ordering::SeqCst) {
        if let Some(shared) = HOOK_SHARED.get() {
            if let Ok(mut guard) = shared.tx.lock() {
                *guard = tx;
            }
            if let Ok(mut guard) = shared.enabled.lock() {
                *guard = enabled;
            }
            if let Ok(mut guard) = shared.radial_open.lock() {
                *guard = radial_open;
            }
        }
        return Ok(());
    }

    let (detect_tx, detect_rx) = std_mpsc::channel::<(i32, i32)>();
    let shared = Arc::new(HookShared {
        tx: Mutex::new(tx),
        enabled: Mutex::new(enabled),
        radial_open: Mutex::new(radial_open),
        radial_rect: Mutex::new(None),
        trigger_binding: Mutex::new(TriggerBinding::default()),
        armed: AtomicBool::new(false),
        detect_tx,
    });

    let _ = HOOK_SHARED.set(shared.clone());

    // Dedicated STA worker thread for COM/UIA Explorer selection detection so the WH_MOUSE_LL
    // callback never blocks past LowLevelHooksTimeout.
    let worker_shared = shared.clone();
    std::thread::Builder::new()
        .name("orbit-shell-detect".into())
        .spawn(move || {
            while let Ok((cursor_x, cursor_y)) = detect_rx.recv() {
                let paths = detect_files_at_cursor(cursor_x, cursor_y);
                let files: Vec<String> = paths
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();

                if files.is_empty() {
                    continue;
                }

                let (window_x, window_y) = clamp_to_monitor_work_area(
                    cursor_x,
                    cursor_y,
                    RADIAL_WINDOW_WIDTH,
                    RADIAL_WINDOW_HEIGHT,
                );

                if let Ok(tx_guard) = worker_shared.tx.lock() {
                    let _ = tx_guard.send(HookEvent::RadialTrigger {
                        cursor_x,
                        cursor_y,
                        window_x,
                        window_y,
                        files,
                    });
                }
            }
        })
        .map_err(|e| format!("Failed to spawn shell-detect thread: {}", e))?;

    let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<(), String>>(1);

    std::thread::Builder::new()
        .name("orbit-mouse-hook".into())
        .spawn(move || unsafe {
            let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0) {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("SetWindowsHookExW failed: {}", e)));
                    return;
                }
            };

            HOOK_STARTED.store(true, Ordering::SeqCst);
            let _ = ready_tx.send(Ok(()));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnhookWindowsHookEx(hook);
            HOOK_STARTED.store(false, Ordering::SeqCst);
        })
        .map_err(|e| format!("Failed to spawn mouse-hook thread: {}", e))?;

    ready_rx
        .recv()
        .map_err(|e| format!("Mouse hook thread exited before initialization: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_centers_inside_work_area() {
        let pos = clamp_rect_to_work_area(960, 540, 560, 560, 0, 0, 1920, 1040);
        assert_eq!(pos, (680, 260));
    }

    #[test]
    fn clamp_handles_top_left_corner() {
        let pos = clamp_rect_to_work_area(10, 20, 560, 560, 0, 0, 1920, 1040);
        assert_eq!(pos, (0, 0));
    }

    #[test]
    fn clamp_handles_bottom_right_taskbar_work_area() {
        // 1920x1080 screen with 40px bottom taskbar -> rcWork bottom = 1040
        let pos = clamp_rect_to_work_area(1900, 1030, 560, 560, 0, 0, 1920, 1040);
        assert_eq!(pos, (1360, 480));
    }

    #[test]
    fn clamp_handles_secondary_monitor_negative_coordinates() {
        // Secondary monitor to the left: [-1920, 0] .. [0, 1040]
        let pos = clamp_rect_to_work_area(-1900, 10, 560, 560, -1920, 0, 0, 1040);
        assert_eq!(pos, (-1920, 0));

        let pos_right_edge = clamp_rect_to_work_area(-10, 1020, 560, 560, -1920, 0, 0, 1040);
        assert_eq!(pos_right_edge, (-560, 480));
    }

    #[test]
    fn clamp_handles_oversized_window_without_panicking() {
        let pos = clamp_rect_to_work_area(100, 100, 1000, 1000, 0, 0, 800, 600);
        assert_eq!(pos, (0, 0));
    }

    #[test]
    fn monitor_clamp_live_api_returns_finite_coords() {
        let (x, y) = clamp_to_monitor_work_area(100, 100, 560, 560);
        assert!(x > -100_000 && x < 100_000);
        assert!(y > -100_000 && y < 100_000);
    }

    #[test]
    fn trigger_binding_parses_presets_cleanly() {
        assert_eq!(
            TriggerBinding::parse("Ctrl+Shift+LeftClick"),
            TriggerBinding {
                ctrl: true,
                shift: true,
                alt: false,
                middle_button: false,
            }
        );
        assert_eq!(
            TriggerBinding::parse("Ctrl+Alt+LeftClick"),
            TriggerBinding {
                ctrl: true,
                shift: false,
                alt: true,
                middle_button: false,
            }
        );
        assert_eq!(
            TriggerBinding::parse("MiddleClick"),
            TriggerBinding {
                ctrl: false,
                shift: false,
                alt: false,
                middle_button: true,
            }
        );
    }
}
