use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use crate::types::{AppConfig, DetectedTools, ToolInfo};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const VERSION_TIMEOUT: Duration = Duration::from_millis(1500);

/// Detect all external and system tools asynchronously without blocking the Tokio runtime.
pub async fn detect_all_tools(config: &AppConfig) -> DetectedTools {
    let custom_paths = config.custom_tool_paths.clone();
    tokio::task::spawn_blocking(move || detect_tools(&custom_paths))
        .await
        .unwrap_or_default()
}

/// Synchronously scan custom paths, PATH, WinGet/Scoop/Chocolatey shims, standard Windows
/// install locations, and App Paths registry entries for all supported conversion tools.
pub fn detect_tools(custom_paths: &HashMap<String, String>) -> DetectedTools {
    let path_dirs = collect_path_dirs();
    let local_app_data = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let program_files = env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let program_files_x86 = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let user_profile = env::var_os("USERPROFILE").map(PathBuf::from);

    let ctx = SearchContext {
        custom_paths,
        path_dirs: &path_dirs,
        local_app_data: local_app_data.as_deref(),
        program_files: &program_files,
        program_files_x86: &program_files_x86,
        user_profile: user_profile.as_deref(),
    };

    std::thread::scope(|s| {
        let h_ffmpeg = s.spawn(|| detect_ffmpeg(&ctx));
        let h_ffprobe = s.spawn(|| detect_ffprobe(&ctx));
        let h_pandoc = s.spawn(|| detect_pandoc(&ctx));
        let h_libreoffice = s.spawn(|| detect_libreoffice(&ctx));
        let h_calibre = s.spawn(|| detect_calibre(&ctx));
        let h_ghostscript = s.spawn(|| detect_ghostscript(&ctx));
        let h_seven_zip = s.spawn(|| detect_seven_zip(&ctx));
        let h_msedge = s.spawn(|| detect_msedge(&ctx));
        let h_unrar = s.spawn(|| detect_unrar(&ctx));
        let h_ms_office = s.spawn(|| detect_ms_office(&ctx));
        let h_winrt_pdf = s.spawn(detect_winrt_pdf);

        DetectedTools {
            ffmpeg: h_ffmpeg.join().unwrap_or_default(),
            ffprobe: h_ffprobe.join().unwrap_or_default(),
            pandoc: h_pandoc.join().unwrap_or_default(),
            libreoffice: h_libreoffice.join().unwrap_or_default(),
            calibre: h_calibre.join().unwrap_or_default(),
            ghostscript: h_ghostscript.join().unwrap_or_default(),
            seven_zip: h_seven_zip.join().unwrap_or_default(),
            msedge: h_msedge.join().unwrap_or_default(),
            unrar: h_unrar.join().unwrap_or_default(),
            ms_office: h_ms_office.join().unwrap_or_default(),
            winrt_pdf: h_winrt_pdf.join().unwrap_or_default(),
        }
    })
}

struct SearchContext<'a> {
    custom_paths: &'a HashMap<String, String>,
    path_dirs: &'a [PathBuf],
    local_app_data: Option<&'a Path>,
    program_files: &'a Path,
    program_files_x86: &'a Path,
    user_profile: Option<&'a Path>,
}

fn collect_path_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            if !dir.as_os_str().is_empty() {
                dirs.push(dir);
            }
        }
    }
    dirs
}

fn resolve_custom_path(
    custom_paths: &HashMap<String, String>,
    keys: &[&str],
    exe_names: &[&str],
) -> Option<PathBuf> {
    for key in keys {
        if let Some(raw) = custom_paths.get(*key) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let candidate = PathBuf::from(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
            if candidate.is_dir() {
                for exe in exe_names {
                    let joined = candidate.join(exe);
                    if joined.is_file() {
                        return Some(joined);
                    }
                }
            }
        }
    }
    None
}

fn find_in_dirs(dirs: &[PathBuf], exe_names: &[&str]) -> Option<PathBuf> {
    for dir in dirs {
        for exe in exe_names {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_in_shim_dirs(ctx: &SearchContext<'_>, exe_names: &[&str]) -> Option<PathBuf> {
    let mut shim_dirs = Vec::new();
    if let Some(local) = ctx.local_app_data {
        shim_dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    if let Some(profile) = ctx.user_profile {
        shim_dirs.push(profile.join("scoop").join("shims"));
    }
    shim_dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
    find_in_dirs(&shim_dirs, exe_names)
}

fn find_in_winget_packages(ctx: &SearchContext<'_>, prefix: &str, exe_names: &[&str]) -> Option<PathBuf> {
    let packages_dir = ctx
        .local_app_data?
        .join("Microsoft")
        .join("WinGet")
        .join("Packages");
    let entries = std::fs::read_dir(&packages_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
            continue;
        }
        let pkg_root = entry.path();
        for exe in exe_names {
            let direct = pkg_root.join(exe);
            if direct.is_file() {
                return Some(direct);
            }
        }
        if let Ok(sub_entries) = std::fs::read_dir(&pkg_root) {
            for sub in sub_entries.flatten() {
                let sub_path = sub.path();
                if !sub_path.is_dir() {
                    continue;
                }
                for exe in exe_names {
                    let in_sub = sub_path.join(exe);
                    if in_sub.is_file() {
                        return Some(in_sub);
                    }
                    let in_bin = sub_path.join("bin").join(exe);
                    if in_bin.is_file() {
                        return Some(in_bin);
                    }
                }
            }
        }
    }
    None
}

fn find_in_app_paths_registry(exe_names: &[&str]) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        for exe in exe_names {
            for hive in ["HKLM", "HKCU"] {
                let key = format!(r"{}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", hive, exe);
                if let Some(output) = run_command_with_timeout(
                    Path::new("reg.exe"),
                    &["query", &key, "/ve"],
                    Duration::from_millis(600),
                ) {
                    for line in output.lines() {
                        if let Some(idx) = line.find("REG_SZ").or_else(|| line.find("REG_EXPAND_SZ")) {
                            let rest = line[idx..].splitn(2, char::is_whitespace).nth(1)?.trim();
                            let cleaned = rest.trim_matches('"');
                            let expanded = expand_windows_env_vars(cleaned);
                            let p = PathBuf::from(expanded);
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = exe_names;
    None
}

#[cfg(windows)]
fn expand_windows_env_vars(input: &str) -> String {
    let mut out = input.to_string();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA", "SystemRoot", "WINDIR"] {
        let token = format!("%{}%", var);
        if out.to_ascii_lowercase().contains(&token.to_ascii_lowercase()) {
            if let Ok(val) = env::var(var) {
                // Case-insensitive replacement of %VAR%
                let lower_out = out.to_ascii_lowercase();
                let lower_tok = token.to_ascii_lowercase();
                if let Some(pos) = lower_out.find(&lower_tok) {
                    out.replace_range(pos..pos + token.len(), &val);
                }
            }
        }
    }
    out
}

fn find_tool_executable(
    ctx: &SearchContext<'_>,
    custom_keys: &[&str],
    exe_names: &[&str],
    extra_candidates: &[PathBuf],
    winget_prefix: Option<&str>,
) -> Option<PathBuf> {
    if let Some(p) = resolve_custom_path(ctx.custom_paths, custom_keys, exe_names) {
        return Some(p);
    }
    if let Some(p) = find_in_dirs(ctx.path_dirs, exe_names) {
        return Some(p);
    }
    if let Some(p) = find_in_shim_dirs(ctx, exe_names) {
        return Some(p);
    }
    for candidate in extra_candidates {
        if candidate.is_file() {
            return Some(candidate.clone());
        }
    }
    if let Some(prefix) = winget_prefix {
        if let Some(p) = find_in_winget_packages(ctx, prefix, exe_names) {
            return Some(p);
        }
    }
    find_in_app_paths_registry(exe_names)
}

fn run_command_with_timeout(exe: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                let output = child.wait_with_output().ok()?;
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !stdout.is_empty() {
                    return Some(stdout);
                }
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if !stderr.is_empty() {
                    return Some(stderr);
                }
                return None;
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn first_non_empty_line(text: Option<String>) -> Option<String> {
    let raw = text?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let truncated = if trimmed.chars().count() > 140 {
                let s: String = trimmed.chars().take(137).collect();
                format!("{}...", s)
            } else {
                trimmed.to_string()
            };
            return Some(truncated);
        }
    }
    None
}

fn detect_ffmpeg(ctx: &SearchContext<'_>) -> ToolInfo {
    let mut candidates = vec![
        PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"),
        ctx.program_files.join("ffmpeg").join("bin").join("ffmpeg.exe"),
        ctx.program_files_x86.join("ffmpeg").join("bin").join("ffmpeg.exe"),
    ];
    if let Some(local) = ctx.local_app_data {
        candidates.push(local.join("Programs").join("ffmpeg").join("bin").join("ffmpeg.exe"));
    }

    let path = find_tool_executable(
        ctx,
        &["ffmpeg"],
        &["ffmpeg.exe"],
        &candidates,
        Some("Gyan.FFmpeg"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &["-version"], VERSION_TIMEOUT)));

    ToolInfo {
        name: "ffmpeg".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install Gyan.FFmpeg".into()),
    }
}

fn detect_ffprobe(ctx: &SearchContext<'_>) -> ToolInfo {
    let mut candidates = vec![
        PathBuf::from(r"C:\ffmpeg\bin\ffprobe.exe"),
        ctx.program_files.join("ffmpeg").join("bin").join("ffprobe.exe"),
        ctx.program_files_x86.join("ffmpeg").join("bin").join("ffprobe.exe"),
    ];
    if let Some(local) = ctx.local_app_data {
        candidates.push(local.join("Programs").join("ffmpeg").join("bin").join("ffprobe.exe"));
    }
    // If ffmpeg is present in custom_paths or another folder, check sibling ffprobe.exe too
    if let Some(ffmpeg_path) = resolve_custom_path(ctx.custom_paths, &["ffmpeg"], &["ffmpeg.exe"]) {
        if let Some(parent) = ffmpeg_path.parent() {
            candidates.insert(0, parent.join("ffprobe.exe"));
        }
    }

    let path = find_tool_executable(
        ctx,
        &["ffprobe"],
        &["ffprobe.exe"],
        &candidates,
        Some("Gyan.FFmpeg"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &["-version"], VERSION_TIMEOUT)));

    ToolInfo {
        name: "ffprobe".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("Included with FFmpeg (winget install Gyan.FFmpeg)".into()),
    }
}

fn detect_pandoc(ctx: &SearchContext<'_>) -> ToolInfo {
    let mut candidates = vec![
        ctx.program_files.join("Pandoc").join("pandoc.exe"),
        ctx.program_files_x86.join("Pandoc").join("pandoc.exe"),
    ];
    if let Some(local) = ctx.local_app_data {
        candidates.push(local.join("Pandoc").join("pandoc.exe"));
    }

    let path = find_tool_executable(
        ctx,
        &["pandoc"],
        &["pandoc.exe"],
        &candidates,
        Some("JohnMacFarlane.Pandoc"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &["--version"], VERSION_TIMEOUT)));

    ToolInfo {
        name: "pandoc".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install JohnMacFarlane.Pandoc".into()),
    }
}

fn detect_libreoffice(ctx: &SearchContext<'_>) -> ToolInfo {
    let candidates = vec![
        ctx.program_files.join("LibreOffice").join("program").join("soffice.exe"),
        ctx.program_files_x86.join("LibreOffice").join("program").join("soffice.exe"),
    ];

    let path = find_tool_executable(
        ctx,
        &["libreoffice", "soffice"],
        &["soffice.exe"],
        &candidates,
        Some("TheDocumentFoundation.LibreOffice"),
    );

    let version = path.as_deref().and_then(|p| {
        // Prefer soffice.com for console stdout on Windows, or version.ini to avoid GUI launch overhead.
        if let Some(parent) = p.parent() {
            let com = parent.join("soffice.com");
            if com.is_file() {
                if let Some(v) = first_non_empty_line(run_command_with_timeout(&com, &["--version"], VERSION_TIMEOUT)) {
                    return Some(v);
                }
            }
            let version_ini = parent.join("version.ini");
            if let Ok(content) = std::fs::read_to_string(version_ini) {
                for line in content.lines() {
                    if let Some(val) = line.strip_prefix("ProductBuildid=").or_else(|| line.strip_prefix("buildid=")) {
                        return Some(format!("LibreOffice ({})", val.trim()));
                    }
                }
            }
        }
        first_non_empty_line(run_command_with_timeout(p, &["--version"], VERSION_TIMEOUT))
    });

    ToolInfo {
        name: "libreoffice".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install TheDocumentFoundation.LibreOffice".into()),
    }
}

fn detect_calibre(ctx: &SearchContext<'_>) -> ToolInfo {
    let candidates = vec![
        ctx.program_files.join("Calibre2").join("ebook-convert.exe"),
        ctx.program_files.join("Calibre").join("ebook-convert.exe"),
        ctx.program_files_x86.join("Calibre2").join("ebook-convert.exe"),
        ctx.program_files_x86.join("Calibre").join("ebook-convert.exe"),
    ];

    let path = find_tool_executable(
        ctx,
        &["calibre", "ebook-convert", "ebook_convert"],
        &["ebook-convert.exe"],
        &candidates,
        Some("calibre.calibre"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &["--version"], VERSION_TIMEOUT)));

    ToolInfo {
        name: "ebook-convert".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install calibre.calibre".into()),
    }
}

fn collect_ghostscript_candidates(ctx: &SearchContext<'_>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for base in [ctx.program_files, ctx.program_files_x86] {
        let gs_root = base.join("gs");
        if let Ok(entries) = std::fs::read_dir(&gs_root) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            // Prefer newest version directory first (reverse lexical order).
            dirs.sort();
            dirs.reverse();
            for d in dirs {
                candidates.push(d.join("bin").join("gswin64c.exe"));
                candidates.push(d.join("bin").join("gswin32c.exe"));
            }
        }
    }
    candidates
}

fn detect_ghostscript(ctx: &SearchContext<'_>) -> ToolInfo {
    let candidates = collect_ghostscript_candidates(ctx);
    let path = find_tool_executable(
        ctx,
        &["ghostscript", "gswin64c", "gswin32c"],
        &["gswin64c.exe", "gswin32c.exe"],
        &candidates,
        Some("ArtifexSoftware.GhostScript"),
    );
    let version = path.as_deref().and_then(|p| {
        first_non_empty_line(run_command_with_timeout(p, &["--version"], VERSION_TIMEOUT))
            .map(|v| format!("Ghostscript {}", v))
    });

    ToolInfo {
        name: "gswin64c".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install ArtifexSoftware.GhostScript".into()),
    }
}

fn detect_seven_zip(ctx: &SearchContext<'_>) -> ToolInfo {
    let candidates = vec![
        ctx.program_files.join("7-Zip").join("7z.exe"),
        ctx.program_files_x86.join("7-Zip").join("7z.exe"),
        ctx.program_files.join("7-Zip-Zstandard").join("7z.exe"),
    ];

    let path = find_tool_executable(
        ctx,
        &["seven_zip", "sevenZip", "7z"],
        &["7z.exe"],
        &candidates,
        Some("7zip.7zip"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &[], VERSION_TIMEOUT)));

    ToolInfo {
        name: "7z".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install 7zip.7zip".into()),
    }
}

fn detect_msedge(ctx: &SearchContext<'_>) -> ToolInfo {
    let mut candidates = vec![
        ctx.program_files_x86
            .join("Microsoft")
            .join("Edge")
            .join("Application")
            .join("msedge.exe"),
        ctx.program_files
            .join("Microsoft")
            .join("Edge")
            .join("Application")
            .join("msedge.exe"),
    ];
    if let Some(local) = ctx.local_app_data {
        candidates.push(
            local
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe"),
        );
    }

    let path = find_tool_executable(
        ctx,
        &["msedge", "edge"],
        &["msedge.exe"],
        &candidates,
        None,
    );

    // Inspect the version-numbered directory next to msedge.exe (avoids launching a browser window).
    let version = path.as_deref().and_then(|p| {
        let app_dir = p.parent()?;
        let entries = std::fs::read_dir(app_dir).ok()?;
        let mut versions: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let first = name.chars().next()?;
                if first.is_ascii_digit() && name.contains('.') {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        versions.sort();
        versions.pop().map(|v| format!("Microsoft Edge {}", v))
    });

    ToolInfo {
        name: "msedge".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("Microsoft Edge (built into Windows 10/11)".into()),
    }
}

fn detect_unrar(ctx: &SearchContext<'_>) -> ToolInfo {
    let candidates = vec![
        ctx.program_files.join("WinRAR").join("UnRAR.exe"),
        ctx.program_files_x86.join("WinRAR").join("UnRAR.exe"),
        ctx.program_files.join("WinRAR").join("Rar.exe"),
    ];

    let path = find_tool_executable(
        ctx,
        &["unrar"],
        &["UnRAR.exe", "unrar.exe"],
        &candidates,
        Some("RARLab.WinRAR"),
    );
    let version = path
        .as_deref()
        .and_then(|p| first_non_empty_line(run_command_with_timeout(p, &[], VERSION_TIMEOUT)));

    ToolInfo {
        name: "unrar".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("winget install RARLab.WinRAR".into()),
    }
}

fn detect_ms_office(ctx: &SearchContext<'_>) -> ToolInfo {
    let mut candidates = Vec::new();
    for base in [ctx.program_files, ctx.program_files_x86] {
        for office_ver in ["Office16", "Office15", "Office14"] {
            for exe in ["WINWORD.EXE", "EXCEL.EXE", "POWERPNT.EXE"] {
                candidates.push(base.join("Microsoft Office").join("root").join(office_ver).join(exe));
                candidates.push(base.join("Microsoft Office").join(office_ver).join(exe));
            }
        }
    }

    let path = find_tool_executable(
        ctx,
        &["ms_office", "msOffice", "winword", "office"],
        &["WINWORD.EXE", "EXCEL.EXE", "POWERPNT.EXE"],
        &candidates,
        None,
    );

    let version = path.as_deref().map(|p| {
        let s = p.to_string_lossy();
        if s.contains("Office16") {
            "Microsoft Office 16 (2016/2019/2021/365)".to_string()
        } else if s.contains("Office15") {
            "Microsoft Office 15 (2013)".to_string()
        } else if s.contains("Office14") {
            "Microsoft Office 14 (2010)".to_string()
        } else {
            "Microsoft Office".to_string()
        }
    });

    ToolInfo {
        name: "ms_office".into(),
        installed: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        version,
        install_hint: Some("Microsoft Office (Word/Excel/PowerPoint)".into()),
    }
}

fn detect_winrt_pdf() -> ToolInfo {
    #[cfg(windows)]
    {
        ToolInfo {
            name: "winrt_pdf".into(),
            installed: true,
            path: Some("Windows.Data.Pdf (Built-in WinRT)".into()),
            version: Some("Windows 10/11 Built-in".into()),
            install_hint: Some("Built-in Windows 10/11 Windows.Data.Pdf API".into()),
        }
    }
    #[cfg(not(windows))]
    {
        ToolInfo {
            name: "winrt_pdf".into(),
            installed: false,
            path: None,
            version: None,
            install_hint: Some("Requires Windows 10/11".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_tools_populates_all_fields_and_winrt_pdf() {
        let custom = HashMap::new();
        let detected = detect_tools(&custom);

        assert_eq!(detected.ffmpeg.name, "ffmpeg");
        assert_eq!(detected.ffprobe.name, "ffprobe");
        assert_eq!(detected.pandoc.name, "pandoc");
        assert_eq!(detected.libreoffice.name, "libreoffice");
        assert_eq!(detected.calibre.name, "ebook-convert");
        assert_eq!(detected.ghostscript.name, "gswin64c");
        assert_eq!(detected.seven_zip.name, "7z");
        assert_eq!(detected.msedge.name, "msedge");
        assert_eq!(detected.unrar.name, "unrar");
        assert_eq!(detected.ms_office.name, "ms_office");
        assert_eq!(detected.winrt_pdf.name, "winrt_pdf");

        for tool in detected.as_list() {
            assert!(
                tool.install_hint.as_deref().is_some_and(|h| !h.is_empty()),
                "missing install_hint for {}",
                tool.name
            );
        }

        if cfg!(windows) {
            assert!(detected.winrt_pdf.installed);
            assert!(detected.winrt_pdf.path.is_some());
        }
    }

    #[test]
    fn detect_tools_respects_custom_path_for_executable() {
        let temp_dir = std::env::temp_dir().join(format!(
            "orbit_tools_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let fake_exe = temp_dir.join("pandoc.exe");
        // Point to an existing file without valid PE header so spawn fails gracefully without panic.
        std::fs::write(&fake_exe, b"not-an-exe").expect("write dummy tool file");

        let mut custom = HashMap::new();
        custom.insert(
            "pandoc".to_string(),
            fake_exe.to_string_lossy().into_owned(),
        );

        let detected = detect_tools(&custom);
        assert!(detected.pandoc.installed);
        assert_eq!(
            detected.pandoc.path.as_deref(),
            Some(fake_exe.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_file(&fake_exe);
        let _ = std::fs::remove_dir(&temp_dir);
    }

    #[test]
    fn detect_tools_respects_custom_directory_path() {
        let temp_dir = std::env::temp_dir().join(format!(
            "orbit_tools_dir_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);
        let fake_7z = temp_dir.join("7z.exe");
        std::fs::write(&fake_7z, b"dummy").expect("write dummy 7z");

        let mut custom = HashMap::new();
        custom.insert("7z".to_string(), temp_dir.to_string_lossy().into_owned());

        let detected = detect_tools(&custom);
        assert!(detected.seven_zip.installed);
        assert_eq!(
            detected.seven_zip.path.as_deref(),
            Some(fake_7z.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_file(&fake_7z);
        let _ = std::fs::remove_dir(&temp_dir);
    }
}
