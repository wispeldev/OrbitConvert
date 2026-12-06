use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileCategory {
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Data,
    Ebook,
    Office,
    Folder,
    Mixed,
    Unknown,
}

impl FileCategory {
    pub fn from_extension(ext: &str) -> Self {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "ico" | "avif"
            | "svg" | "heic" | "heif" | "tga" | "dds" => Self::Image,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "flv" | "wmv" | "m4v" | "ts" => Self::Video,
            "mp3" | "wav" | "flac" | "ogg" | "opus" | "aac" | "m4a" | "wma" | "aiff" => Self::Audio,
            "pdf" | "md" | "markdown" | "html" | "htm" | "txt" | "rtf" => Self::Document,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => Self::Archive,
            "json" | "yaml" | "yml" | "toml" | "csv" | "tsv" | "xml" | "ini" => Self::Data,
            "epub" | "mobi" | "azw3" | "fb2" | "cbz" | "cbr" => Self::Ebook,
            "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "odt" | "ods" | "odp" => {
                Self::Office
            }
            _ => Self::Unknown,
        }
    }

    pub fn classify_paths(paths: &[PathBuf]) -> Self {
        let mut detected: Option<Self> = None;
        for path in paths {
            let cat = Self::from_path(path);
            match detected {
                None => detected = Some(cat),
                Some(prev) if prev == cat => {}
                Some(_) => return Self::Mixed,
            }
        }
        detected.unwrap_or(Self::Unknown)
    }

    pub fn from_path(path: &Path) -> Self {
        if path.is_dir() {
            return Self::Folder;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        Self::from_extension(ext)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ThemeId {
    #[default]
    LiquidGlass,
    LiquidGlassLight,
    ObsidianGlass,
    CyberpunkNeon,
    MinimalistMonochrome,
    WarmAcrylic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum OutputBehavior {
    #[default]
    AutoDedup,
    Overwrite,
    TrashExisting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MissingToolBehavior {
    Hide,
    #[default]
    DisableWithHint,
    PromptInstall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubAction {
    pub id: String,
    pub label: String,
    pub target_ext: Option<String>,
    pub options: Option<serde_json::Value>,
    pub requires_tool: Option<String>,
    pub available: bool,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialAction {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub target_ext: Option<String>,
    pub category: FileCategory,
    pub converter_id: String,
    pub is_primary: bool,
    pub requires_tool: Option<String>,
    pub available: bool,
    pub hint: Option<String>,
    pub sub_actions: Vec<SubAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadialMenuPayload {
    pub files: Vec<String>,
    pub display_name: String,
    pub total_size_bytes: u64,
    pub category: FileCategory,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub window_x: i32,
    pub window_y: i32,
    pub actions: Vec<RadialAction>,
    pub theme: ThemeId,
    pub missing_tool_behavior: MissingToolBehavior,
    pub sound_enabled: bool,
    pub language: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertOptions {
    pub action_id: String,
    pub target_ext: Option<String>,
    pub quality: Option<u8>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub scale: Option<f32>,
    pub preset: Option<String>,
    pub output_dir: Option<PathBuf>,
    pub output_behavior: Option<OutputBehavior>,
    pub delete_source: Option<bool>,
    pub extra: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Error, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "camelCase")]
pub enum ConvertError {
    #[error("Unsupported format: {0}")]
    UnsupportedFormat(String),
    #[error("Missing external tool: {0}")]
    MissingTool(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("I/O error: {0}")]
    Io(String),
    #[error("Conversion failed: {0}")]
    ConversionFailed(String),
    #[error("Conversion cancelled: {0}")]
    Cancelled(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<std::io::Error> for ConvertError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressUpdate {
    pub job_id: String,
    pub file_index: usize,
    pub total_files: usize,
    pub source_path: String,
    pub output_path: Option<String>,
    pub action_label: String,
    pub input_size_bytes: u64,
    pub output_size_bytes: u64,
    pub percent: f32,
    pub status: ProgressStatus,
    pub message: Option<String>,
    pub elapsed_ms: u64,
}

pub type ProgressSender = UnboundedSender<ProgressUpdate>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install_hint: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedTools {
    pub ffmpeg: ToolInfo,
    pub ffprobe: ToolInfo,
    pub pandoc: ToolInfo,
    pub libreoffice: ToolInfo,
    pub calibre: ToolInfo,
    pub ghostscript: ToolInfo,
    pub seven_zip: ToolInfo,
    pub msedge: ToolInfo,
    pub unrar: ToolInfo,
    pub ms_office: ToolInfo,
    pub winrt_pdf: ToolInfo,
}

impl DetectedTools {
    pub fn as_list(&self) -> Vec<&ToolInfo> {
        vec![
            &self.ffmpeg,
            &self.ffprobe,
            &self.pandoc,
            &self.libreoffice,
            &self.calibre,
            &self.ghostscript,
            &self.seven_zip,
            &self.msedge,
            &self.unrar,
            &self.ms_office,
            &self.winrt_pdf,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub source_paths: Vec<String>,
    pub output_paths: Vec<String>,
    pub action_id: String,
    pub converter_id: String,
    pub category: FileCategory,
    pub input_size_bytes: u64,
    pub output_size_bytes: u64,
    pub success: bool,
    pub duration_ms: u64,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub theme: ThemeId,
    pub output_behavior: OutputBehavior,
    pub delete_source_after_success: bool,
    pub missing_tool_behavior: MissingToolBehavior,
    pub trigger_hotkey: String,
    pub enable_explorer_hook: bool,
    pub enable_middle_click_hook: bool,
    pub sound_enabled: bool,
    pub autostart: bool,
    pub max_history_entries: usize,
    pub custom_tool_paths: HashMap<String, String>,
    pub default_quality: u8,
    pub language: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeId::LiquidGlass,
            output_behavior: OutputBehavior::AutoDedup,
            delete_source_after_success: false,
            missing_tool_behavior: MissingToolBehavior::DisableWithHint,
            trigger_hotkey: "Ctrl+Shift+LeftClick".to_string(),
            enable_explorer_hook: true,
            enable_middle_click_hook: true,
            sound_enabled: true,
            autostart: true,
            max_history_entries: 200,
            custom_tool_paths: HashMap::new(),
            default_quality: 85,
            language: "auto".to_string(),
        }
    }
}
