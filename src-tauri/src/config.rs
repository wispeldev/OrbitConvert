use std::path::PathBuf;
use tauri::{AppHandle, Manager};

use crate::types::{AppConfig, HistoryEntry};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|e| format!("Failed to resolve app config dir: {e}"))
}

pub fn load_config(app: &AppHandle) -> AppConfig {
    let Ok(dir) = config_dir(app) else {
        return AppConfig::default();
    };
    let path = dir.join("config.json");
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let dir = config_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create config dir: {e}"))?;
    let json =
        serde_json::to_string_pretty(config).map_err(|e| format!("Serialize error: {e}"))?;
    std::fs::write(dir.join("config.json"), json)
        .map_err(|e| format!("Failed to write config: {e}"))
}

pub fn load_history(app: &AppHandle) -> Vec<HistoryEntry> {
    let Ok(dir) = config_dir(app) else {
        return Vec::new();
    };
    let path = dir.join("history.json");
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_history(app: &AppHandle, history: &[HistoryEntry]) -> Result<(), String> {
    let dir = config_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create config dir: {e}"))?;
    let json =
        serde_json::to_string_pretty(history).map_err(|e| format!("Serialize error: {e}"))?;
    std::fs::write(dir.join("history.json"), json)
        .map_err(|e| format!("Failed to write history: {e}"))
}

/// Synchronize Windows Registry Run key `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\OrbitConvert`.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        const VALUE_NAME: &str = "OrbitConvert";

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to determine current executable path: {e}"))?;
            let quoted_exe = format!("\"{}\" --minimized", exe.display());

            let mut cmd = std::process::Command::new("reg.exe");
            cmd.args([
                "add",
                RUN_KEY,
                "/v",
                VALUE_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &quoted_exe,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW);

            let output = cmd
                .output()
                .map_err(|e| format!("Failed to execute reg.exe: {e}"))?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(format!("Failed to enable autostart: {err}"));
            }
        } else {
            let mut cmd = std::process::Command::new("reg.exe");
            cmd.args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])
                .creation_flags(CREATE_NO_WINDOW);

            // Ignore error when the registry value does not exist yet.
            let _ = cmd.output();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
    }
    Ok(())
}
