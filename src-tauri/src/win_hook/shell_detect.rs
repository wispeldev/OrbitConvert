use std::collections::HashSet;
use std::path::PathBuf;

use windows::core::{Interface, BSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{HWND, POINT, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider,
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, UIA_DataItemControlTypeId, UIA_ListItemControlTypeId,
};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellFolderViewDual, IShellItemArray, IShellView, IShellWindows,
    ShellWindows, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_ALLVIEW,
    SVGIO_BACKGROUND, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetAncestor, GetClassNameW, IsChild, WindowFromPoint, GA_PARENT, GA_ROOT,
};

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Result<Self, ()> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread in another apartment model.
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(())
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

fn get_window_class(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// Returns `true` if `hwnd` or its ancestor chain belongs to Windows File Explorer or the Desktop.
pub fn is_explorer_or_desktop_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }

    let mut curr = hwnd;
    let mut saw_list_or_dui = false;

    for _ in 0..32 {
        if curr.0.is_null() {
            break;
        }
        let cls = get_window_class(curr);
        match cls.as_str() {
            "Progman" | "CabinetWClass" | "ExploreWClass" | "ExplorerWClass"
            | "SHELLDLL_DefView" => {
                return true;
            }
            "WorkerW" => {
                // Only treat WorkerW as Desktop if it hosts SHELLDLL_DefView or we walked up from a shell view list.
                if saw_list_or_dui
                    || unsafe {
                        FindWindowExW(
                            curr,
                            HWND::default(),
                            windows::core::w!("SHELLDLL_DefView"),
                            None,
                        )
                    }
                    .is_ok_and(|h| !h.0.is_null())
                {
                    return true;
                }
            }
            "SysListView32" | "DirectUIHWND" => {
                saw_list_or_dui = true;
            }
            _ => {}
        }

        let parent = unsafe { GetAncestor(curr, GA_PARENT) };
        if parent.0.is_null() || parent == curr {
            break;
        }
        curr = parent;
    }

    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    Desktop,
    Explorer,
}

fn classify_target_window(hwnd: HWND) -> Option<(TargetKind, Option<HWND>)> {
    let mut curr = hwnd;
    let mut def_view_hwnd = None;
    let mut is_explorer = false;
    let mut is_desktop = false;

    for _ in 0..32 {
        if curr.0.is_null() {
            break;
        }
        let cls = get_window_class(curr);
        match cls.as_str() {
            "SHELLDLL_DefView" => {
                if def_view_hwnd.is_none() {
                    def_view_hwnd = Some(curr);
                }
            }
            "CabinetWClass" | "ExploreWClass" | "ExplorerWClass" => {
                is_explorer = true;
            }
            "Progman" => {
                is_desktop = true;
            }
            "WorkerW" => {
                if def_view_hwnd.is_some()
                    || unsafe {
                        FindWindowExW(
                            curr,
                            HWND::default(),
                            windows::core::w!("SHELLDLL_DefView"),
                            None,
                        )
                    }
                    .is_ok_and(|h| !h.0.is_null())
                {
                    is_desktop = true;
                }
            }
            _ => {}
        }

        let parent = unsafe { GetAncestor(curr, GA_PARENT) };
        if parent.0.is_null() || parent == curr {
            break;
        }
        curr = parent;
    }

    if is_explorer {
        Some((TargetKind::Explorer, def_view_hwnd))
    } else if is_desktop || def_view_hwnd.is_some() {
        Some((TargetKind::Desktop, def_view_hwnd))
    } else {
        None
    }
}

fn pwstr_to_string(pwstr: PWSTR) -> Option<String> {
    if pwstr.is_null() {
        return None;
    }
    let result = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.as_ptr() as *const core::ffi::c_void)) };
    result
}

fn find_shell_view(
    hwnd: HWND,
    root_hwnd: HWND,
    kind: TargetKind,
    def_view_hwnd: Option<HWND>,
) -> Option<IShellView> {
    let shell_windows: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }.ok()?;

    if kind == TargetKind::Desktop {
        let mut desktop_hwnd: i32 = 0;
        let empty = VARIANT::default();
        let disp = unsafe {
            shell_windows.FindWindowSW(
                &empty,
                &empty,
                SWC_DESKTOP,
                &mut desktop_hwnd,
                SWFO_NEEDDISPATCH,
            )
        }
        .ok()?;
        let sp: IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = unsafe { sp.QueryService(&SID_STopLevelBrowser) }.ok()?;
        return unsafe { browser.QueryActiveShellView() }.ok();
    }

    let count = unsafe { shell_windows.Count() }.ok()?;
    let mut fallback_view: Option<IShellView> = None;

    for idx in 0..count {
        let var_idx = VARIANT::from(idx);
        let Ok(disp) = (unsafe { shell_windows.Item(&var_idx) }) else {
            continue;
        };
        let Ok(sp) = disp.cast::<IServiceProvider>() else {
            continue;
        };
        let Ok(browser) = (unsafe { sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) })
        else {
            continue;
        };
        let Ok(browser_hwnd) = (unsafe { browser.GetWindow() }) else {
            continue;
        };

        let same_window =
            browser_hwnd == root_hwnd || unsafe { IsChild(browser_hwnd, hwnd) }.as_bool();
        if !same_window {
            continue;
        }

        let Ok(view) = (unsafe { browser.QueryActiveShellView() }) else {
            continue;
        };

        // On Windows 11 tabbed Explorer, multiple tabs can share the same CabinetWClass root.
        // Match the active tab's SHELLDLL_DefView window when possible.
        if let Some(target_def_view) = def_view_hwnd {
            if let Ok(view_hwnd) = unsafe { view.GetWindow() } {
                if view_hwnd == target_def_view
                    || unsafe { IsChild(view_hwnd, hwnd) }.as_bool()
                {
                    return Some(view);
                }
            }
            if fallback_view.is_none() {
                fallback_view = Some(view);
            }
        } else {
            return Some(view);
        }
    }

    fallback_view
}

#[derive(Debug, Clone)]
struct ShellEntry {
    path: PathBuf,
    display_name: String,
}

fn collect_items_from_array(arr: &IShellItemArray) -> Vec<ShellEntry> {
    let mut out = Vec::new();
    let Ok(count) = (unsafe { arr.GetCount() }) else {
        return out;
    };
    for i in 0..count {
        let Ok(item) = (unsafe { arr.GetItemAt(i) }) else {
            continue;
        };
        let Some(fs_path) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) })
            .ok()
            .and_then(pwstr_to_string)
        else {
            continue;
        };
        let path = PathBuf::from(&fs_path);
        if !path.exists() {
            continue;
        }
        let display_name = (unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })
            .ok()
            .and_then(pwstr_to_string)
            .unwrap_or_else(|| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string()
            });
        out.push(ShellEntry { path, display_name });
    }
    out
}

fn get_selected_entries(view: &IShellView) -> Vec<ShellEntry> {
    if let Ok(fv) = view.cast::<IFolderView>() {
        if let Ok(arr) = unsafe { fv.Items::<IShellItemArray>(SVGIO_SELECTION) } {
            let entries = collect_items_from_array(&arr);
            if !entries.is_empty() {
                return entries;
            }
        }
    }

    if let Ok(dual) = unsafe { view.GetItemObject::<IShellFolderViewDual>(SVGIO_BACKGROUND) } {
        if let Ok(items) = unsafe { dual.SelectedItems() } {
            let mut out = Vec::new();
            let count = unsafe { items.Count() }.unwrap_or(0);
            for i in 0..count {
                let var = VARIANT::from(i);
                if let Ok(item) = unsafe { items.Item(&var) } {
                    if let Ok(path_bstr) = unsafe { item.Path() } {
                        let path = PathBuf::from(path_bstr.to_string());
                        if path.exists() {
                            let display_name = unsafe { item.Name() }
                                .map(|b| b.to_string())
                                .unwrap_or_else(|_| {
                                    path.file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or_default()
                                        .to_string()
                                });
                            out.push(ShellEntry { path, display_name });
                        }
                    }
                }
            }
            return out;
        }
    }

    Vec::new()
}

#[derive(Debug)]
enum CursorUiaResult {
    /// Cursor is directly over an item (ListItem/DataItem) with its UIA display name.
    ItemName(String),
    /// Cursor hit non-item background/chrome inside Explorer/Desktop.
    NotAnItem,
    /// UIA failed to query.
    UiaUnavailable,
}

fn get_item_name_at_point_uia(pt: POINT) -> CursorUiaResult {
    let Ok(uia) = (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
    else {
        return CursorUiaResult::UiaUnavailable;
    };
    let Ok(mut elem) = (unsafe { uia.ElementFromPoint(pt) }) else {
        return CursorUiaResult::UiaUnavailable;
    };
    let walker = unsafe { uia.ControlViewWalker() }.ok();

    for _ in 0..5 {
        if let Ok(ctrl_type) = unsafe { elem.CurrentControlType() } {
            if ctrl_type == UIA_ListItemControlTypeId || ctrl_type == UIA_DataItemControlTypeId {
                let name = unsafe { elem.CurrentName() }
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let trimmed = name.trim().to_string();
                if trimmed.is_empty() {
                    return CursorUiaResult::NotAnItem;
                }
                return CursorUiaResult::ItemName(trimmed);
            }
        }
        let Some(ref w) = walker else {
            break;
        };
        match unsafe { w.GetParentElement(&elem) } {
            Ok(parent) => elem = parent,
            Err(_) => break,
        }
    }

    CursorUiaResult::NotAnItem
}

fn entry_matches_name(entry: &ShellEntry, name: &str) -> bool {
    if entry.display_name.eq_ignore_ascii_case(name) {
        return true;
    }
    if let Some(file_name) = entry.path.file_name().and_then(|n| n.to_str()) {
        if file_name.eq_ignore_ascii_case(name) {
            return true;
        }
    }
    if let Some(stem) = entry.path.file_stem().and_then(|n| n.to_str()) {
        if stem.eq_ignore_ascii_case(name) {
            return true;
        }
    }
    false
}

fn resolve_single_item_by_name(view: &IShellView, name: &str) -> Option<PathBuf> {
    // 1. Fast O(1) lookup via IShellFolderViewDual::Folder().ParseName(name)
    if let Ok(dual) = unsafe { view.GetItemObject::<IShellFolderViewDual>(SVGIO_BACKGROUND) } {
        if let Ok(folder) = unsafe { dual.Folder() } {
            let bstr_name = BSTR::from(name);
            if let Ok(item) = unsafe { folder.ParseName(&bstr_name) } {
                if let Ok(path_bstr) = unsafe { item.Path() } {
                    let p = PathBuf::from(path_bstr.to_string());
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
    }

    // 2. Fallback: scan view items (handles hidden file extensions where UIA Name lacks the extension)
    if let Ok(fv) = view.cast::<IFolderView>() {
        if let Ok(arr) = unsafe { fv.Items::<IShellItemArray>(SVGIO_ALLVIEW) } {
            let count = unsafe { arr.GetCount() }.unwrap_or(0).min(4000);
            let mut stem_match: Option<PathBuf> = None;

            for i in 0..count {
                let Ok(item) = (unsafe { arr.GetItemAt(i) }) else {
                    continue;
                };
                let normal_display = (unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })
                    .ok()
                    .and_then(pwstr_to_string);

                let matches_display = normal_display
                    .as_deref()
                    .is_some_and(|d| d.eq_ignore_ascii_case(name));

                if matches_display {
                    if let Some(fs_path) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) })
                        .ok()
                        .and_then(pwstr_to_string)
                    {
                        let p = PathBuf::from(fs_path);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                } else if stem_match.is_none() {
                    if let Some(fs_path) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) })
                        .ok()
                        .and_then(pwstr_to_string)
                    {
                        let p = PathBuf::from(&fs_path);
                        let exact_file_name = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.eq_ignore_ascii_case(name));
                        if exact_file_name && p.exists() {
                            return Some(p);
                        }
                        let matches_stem = p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case(name));
                        if matches_stem && p.exists() {
                            stem_match = Some(p);
                        }
                    }
                }
            }

            if stem_match.is_some() {
                return stem_match;
            }
        }
    }

    None
}

fn dedup_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        let key = p.to_string_lossy().to_ascii_lowercase();
        if seen.insert(key) {
            out.push(p);
        }
    }
    out
}

/// Detect the file(s) or folder(s) under `(cursor_x, cursor_y)` in File Explorer or Desktop.
///
/// If the clicked item is part of the active selection, returns all selected items;
/// otherwise returns just the item under the cursor.
pub fn detect_files_at_cursor(cursor_x: i32, cursor_y: i32) -> Vec<PathBuf> {
    let pt = POINT {
        x: cursor_x,
        y: cursor_y,
    };
    let hwnd = unsafe { WindowFromPoint(pt) };
    if !is_explorer_or_desktop_window(hwnd) {
        return Vec::new();
    }

    let Some((kind, def_view_hwnd)) = classify_target_window(hwnd) else {
        return Vec::new();
    };
    let root_hwnd = unsafe { GetAncestor(hwnd, GA_ROOT) };

    let Ok(_com_guard) = ComGuard::init_sta() else {
        return Vec::new();
    };

    let Some(view) = find_shell_view(hwnd, root_hwnd, kind, def_view_hwnd) else {
        return Vec::new();
    };

    let selected = get_selected_entries(&view);

    match get_item_name_at_point_uia(pt) {
        CursorUiaResult::ItemName(item_name) => {
            if !selected.is_empty()
                && selected.iter().any(|entry| entry_matches_name(entry, &item_name))
            {
                return dedup_paths(selected.into_iter().map(|e| e.path).collect());
            }

            if let Some(single) = resolve_single_item_by_name(&view, &item_name) {
                return vec![single];
            }

            // Last-resort check on focused item if UIA name didn't resolve directly
            if let Ok(dual) =
                unsafe { view.GetItemObject::<IShellFolderViewDual>(SVGIO_BACKGROUND) }
            {
                if let Ok(focused) = unsafe { dual.FocusedItem() } {
                    if let Ok(path_bstr) = unsafe { focused.Path() } {
                        let p = PathBuf::from(path_bstr.to_string());
                        if p.exists() {
                            return vec![p];
                        }
                    }
                }
            }

            Vec::new()
        }
        CursorUiaResult::NotAnItem => {
            // Clicked empty whitespace or header chrome rather than an item.
            Vec::new()
        }
        CursorUiaResult::UiaUnavailable => {
            if !selected.is_empty() {
                dedup_paths(selected.into_iter().map(|e| e.path).collect())
            } else {
                Vec::new()
            }
        }
    }
}
