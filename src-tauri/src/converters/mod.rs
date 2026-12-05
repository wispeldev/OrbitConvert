use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressUpdate, RadialAction,
};

pub mod archive_conv;
pub mod audio_conv;
pub mod data_conv;
pub mod ebook_conv;
pub mod image_conv;
pub mod office_conv;
pub mod pdf_conv;
pub mod video_conv;

#[async_trait]
pub trait Converter: Send + Sync {
    fn id(&self) -> &'static str;
    fn category(&self) -> FileCategory;
    fn supported_inputs(&self) -> &'static [&'static str];
    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction>;

    async fn convert(
        &self,
        inputs: &[PathBuf],
        options: &ConvertOptions,
        tools: &DetectedTools,
        progress: ProgressSender,
    ) -> Result<Vec<PathBuf>, ConvertError>;
}

pub struct ConverterRegistry {
    converters: Vec<Arc<dyn Converter>>,
}

impl Default for ConverterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ConverterRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            converters: Vec::new(),
        };
        registry.register(Arc::new(image_conv::ImageConverter));
        registry.register(Arc::new(video_conv::VideoConverter));
        registry.register(Arc::new(audio_conv::AudioConverter));
        registry.register(Arc::new(pdf_conv::PdfConverter));
        registry.register(Arc::new(archive_conv::ArchiveConverter));
        registry.register(Arc::new(data_conv::DataConverter));
        registry.register(Arc::new(ebook_conv::EbookConverter));
        registry.register(Arc::new(office_conv::OfficeConverter));
        registry
    }

    pub fn register(&mut self, converter: Arc<dyn Converter>) {
        self.converters.push(converter);
    }

    pub fn all(&self) -> &[Arc<dyn Converter>] {
        &self.converters
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Converter>> {
        self.converters.iter().find(|c| c.id() == id).cloned()
    }

    pub fn find_for_extension(&self, ext: &str) -> Vec<Arc<dyn Converter>> {
        let normalized = ext.trim_start_matches('.').to_ascii_lowercase();
        self.converters
            .iter()
            .filter(|c| {
                c.supported_inputs()
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&normalized))
            })
            .cloned()
            .collect()
    }

    pub fn actions_for_paths(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let mut actions = Vec::new();
        let mut archive_included = false;
        for converter in &self.converters {
            let matches_any = paths.iter().any(|p| {
                if p.is_dir() {
                    return converter
                        .supported_inputs()
                        .iter()
                        .any(|s| *s == "*dir");
                }
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|ext| {
                        converter
                            .supported_inputs()
                            .iter()
                            .any(|s| s.eq_ignore_ascii_case(ext))
                    })
                    .unwrap_or(false)
            });
            if matches_any {
                if converter.id() == "archive" {
                    archive_included = true;
                }
                actions.extend(converter.actions_for(paths, tools));
            }
        }

        if !paths.is_empty()
            && !archive_included
            && (actions.is_empty()
                || actions.len() <= 5
                || paths.len() > 1
                || FileCategory::classify_paths(paths) == FileCategory::Mixed)
        {
            if let Some(archive_conv) = self.get("archive") {
                actions.extend(archive_conv.actions_for(paths, tools));
            }
        }

        actions
    }
}

/// Computes the byte size of a file or directory (recursively, skipping symlinks and capping traversal).
pub fn dir_or_file_size(path: &Path) -> u64 {
    dir_or_file_size_inner(path, 0, &mut 0)
}

fn dir_or_file_size_inner(path: &Path, depth: usize, visited: &mut usize) -> u64 {
    if depth > 16 || *visited > 20_000 {
        return 0;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        *visited += 1;
        return meta.len();
    }
    if meta.is_dir() {
        *visited += 1;
        let Ok(entries) = std::fs::read_dir(path) else {
            return 0;
        };
        let mut total = 0u64;
        for entry in entries.flatten() {
            if *visited > 20_000 {
                break;
            }
            total = total.saturating_add(dir_or_file_size_inner(
                &entry.path(),
                depth + 1,
                visited,
            ));
        }
        return total;
    }
    0
}

pub fn emit_progress(progress: &ProgressSender, update: ProgressUpdate) {
    let _ = progress.send(update);
}

/// Resolves the output path for a converted file according to `OutputBehavior`:
/// - `AutoDedup`: generates `name (1).ext`, `name (2).ext`, etc. if target exists
/// - `Overwrite`: returns target path directly
/// - `TrashExisting`: moves any existing target file to the OS recycle bin via `trash`
pub fn resolve_output_path(
    input: &Path,
    new_ext: &str,
    options: &ConvertOptions,
    default_behavior: OutputBehavior,
) -> Result<PathBuf, ConvertError> {
    let clean_ext = new_ext.trim_start_matches('.');
    let parent_dir = match &options.output_dir {
        Some(dir) => {
            std::fs::create_dir_all(dir)?;
            dir.as_path()
        }
        None => input
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
    };

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| ConvertError::InvalidInput("Input path has no valid file stem".into()))?;

    let candidate = if clean_ext.is_empty() {
        parent_dir.join(stem)
    } else {
        parent_dir.join(format!("{stem}.{clean_ext}"))
    };

    if !candidate.exists() {
        return Ok(candidate);
    }

    let behavior = options.output_behavior.unwrap_or(default_behavior);
    match behavior {
        OutputBehavior::Overwrite => Ok(candidate),
        OutputBehavior::TrashExisting => {
            if candidate != input {
                trash::delete(&candidate)
                    .map_err(|e| ConvertError::Io(format!("Failed to trash existing file: {e}")))?;
                Ok(candidate)
            } else {
                dedup_path(parent_dir, stem, clean_ext)
            }
        }
        OutputBehavior::AutoDedup => dedup_path(parent_dir, stem, clean_ext),
    }
}

fn dedup_path(parent_dir: &Path, stem: &str, clean_ext: &str) -> Result<PathBuf, ConvertError> {
    for idx in 1..=9999u32 {
        let next = if clean_ext.is_empty() {
            parent_dir.join(format!("{stem} ({idx})"))
        } else {
            parent_dir.join(format!("{stem} ({idx}).{clean_ext}"))
        };
        if !next.exists() {
            return Ok(next);
        }
    }
    Err(ConvertError::Io(
        "Exhausted deduplication attempts for output path".into(),
    ))
}
