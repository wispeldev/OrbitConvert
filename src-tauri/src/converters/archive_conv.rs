use async_trait::async_trait;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use sevenz_rust::{SevenZArchiveEntry, SevenZReader, SevenZWriter};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction,
};

pub struct ArchiveConverter;

const ARCHIVE_EXTS: &[&str] = &["zip", "tar", "gz", "tgz", "7z", "rar"];

#[async_trait]
impl Converter for ArchiveConverter {
    fn id(&self) -> &'static str {
        "archive"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Archive
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &["*dir", "zip", "tar", "gz", "tgz", "7z", "rar"]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let mut actions = Vec::new();
        if paths.is_empty() {
            return actions;
        }

        let has_dir = paths.iter().any(|p| p.is_dir());
        let has_archive = paths.iter().any(|p| !p.is_dir() && is_archive_file(p));
        let has_rar = paths.iter().any(|p| !p.is_dir() && ext_eq(p, "rar"));
        let rar_available = tools.seven_zip.installed || tools.unrar.installed;

        if has_dir || !has_archive {
            actions.push(make_action("archive_to_zip", "ZIP Yap", "file-archive", Some("zip"), true, true, None, None));
            actions.push(make_action("archive_to_7z", "7Z Yap", "archive", Some("7z"), true, true, None, None));
            actions.push(make_action("archive_to_targz", "TAR.GZ Yap", "package", Some("tar.gz"), false, true, None, None));
        }

        if has_archive {
            let (avail, req_tool, hint) = if has_rar && !rar_available {
                (
                    false,
                    Some("7z / UnRAR".to_string()),
                    Some("RAR arşivi açmak için 7-Zip veya UnRAR kurulu olmalı".to_string()),
                )
            } else {
                (true, None, None)
            };

            actions.push(make_action(
                "extract_archive",
                "Buraya Çıkar",
                "folder-open",
                None,
                true,
                avail,
                req_tool.clone(),
                hint.clone(),
            ));

            let all_zip = paths.iter().all(|p| !p.is_dir() && ext_eq(p, "zip"));
            let all_7z = paths.iter().all(|p| !p.is_dir() && ext_eq(p, "7z"));

            if !all_zip {
                actions.push(make_action(
                    "repack_zip",
                    "ZIP'e Dönüştür",
                    "file-archive",
                    Some("zip"),
                    false,
                    avail,
                    req_tool.clone(),
                    hint.clone(),
                ));
            }
            if !all_7z {
                actions.push(make_action(
                    "repack_7z",
                    "7Z'ye Dönüştür",
                    "archive",
                    Some("7z"),
                    false,
                    avail,
                    req_tool,
                    hint,
                ));
            }
        }

        actions
    }

    async fn convert(
        &self,
        inputs: &[PathBuf],
        options: &ConvertOptions,
        tools: &DetectedTools,
        progress: ProgressSender,
    ) -> Result<Vec<PathBuf>, ConvertError> {
        if inputs.is_empty() {
            return Err(ConvertError::InvalidInput("Girdi belirtilmedi".into()));
        }

        let job_id = uuid::Uuid::new_v4().to_string();
        let started = Instant::now();
        let action_label = action_display_name(&options.action_id).to_string();

        match options.action_id.as_str() {
            "archive_to_zip" | "archive_to_7z" | "archive_to_targz" => {
                let total_size: u64 = inputs
                    .iter()
                    .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
                    .sum();
                emit_progress(
                    &progress,
                    ProgressUpdate {
                        job_id: job_id.clone(),
                        file_index: 0,
                        total_files: inputs.len(),
                        source_path: inputs[0].to_string_lossy().to_string(),
                        output_path: None,
                        action_label: action_label.clone(),
                        input_size_bytes: total_size,
                        output_size_bytes: 0,
                        percent: 15.0,
                        status: ProgressStatus::Running,
                        message: Some("Arşiv oluşturuluyor...".into()),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    },
                );

                let inputs_vec = inputs.to_vec();
                let opts = options.clone();
                let out_path = tokio::task::spawn_blocking(move || {
                    create_archive_from_inputs(&inputs_vec, &opts)
                })
                .await
                .map_err(|e| ConvertError::Internal(format!("Görev hatası: {e}")))??;

                let out_size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
                emit_progress(
                    &progress,
                    ProgressUpdate {
                        job_id,
                        file_index: inputs.len().saturating_sub(1),
                        total_files: inputs.len(),
                        source_path: inputs[0].to_string_lossy().to_string(),
                        output_path: Some(out_path.to_string_lossy().to_string()),
                        action_label,
                        input_size_bytes: total_size,
                        output_size_bytes: out_size,
                        percent: 100.0,
                        status: ProgressStatus::Completed,
                        message: Some("Arşiv oluşturuldu".into()),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    },
                );
                Ok(vec![out_path])
            }
            "extract_archive" | "repack_zip" | "repack_7z" => {
                let total = inputs.len();
                let mut outputs = Vec::with_capacity(total);
                for (idx, input) in inputs.iter().enumerate() {
                    if !input.exists() || input.is_dir() {
                        return Err(ConvertError::InvalidInput(format!(
                            "Geçersiz arşiv dosyası: {}",
                            input.display()
                        )));
                    }
                    let input_size = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);
                    emit_progress(
                        &progress,
                        ProgressUpdate {
                            job_id: job_id.clone(),
                            file_index: idx,
                            total_files: total,
                            source_path: input.to_string_lossy().to_string(),
                            output_path: None,
                            action_label: action_label.clone(),
                            input_size_bytes: input_size,
                            output_size_bytes: 0,
                            percent: ((idx as f32) / (total as f32)) * 100.0,
                            status: ProgressStatus::Running,
                            message: Some("Arşiv işleniyor...".into()),
                            elapsed_ms: started.elapsed().as_millis() as u64,
                        },
                    );

                    let input_clone = input.clone();
                    let opts_clone = options.clone();
                    let tools_clone = tools.clone();
                    let out_path = tokio::task::spawn_blocking(move || {
                        process_archive_file(&input_clone, &opts_clone, &tools_clone)
                    })
                    .await
                    .map_err(|e| ConvertError::Internal(format!("Görev hatası: {e}")))??;

                    let out_size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
                    outputs.push(out_path.clone());
                    let is_last = idx + 1 == total;
                    emit_progress(
                        &progress,
                        ProgressUpdate {
                            job_id: job_id.clone(),
                            file_index: idx,
                            total_files: total,
                            source_path: input.to_string_lossy().to_string(),
                            output_path: Some(out_path.to_string_lossy().to_string()),
                            action_label: action_label.clone(),
                            input_size_bytes: input_size,
                            output_size_bytes: out_size,
                            percent: (((idx + 1) as f32) / (total as f32)) * 100.0,
                            status: if is_last {
                                ProgressStatus::Completed
                            } else {
                                ProgressStatus::Running
                            },
                            message: Some("Tamamlandı".into()),
                            elapsed_ms: started.elapsed().as_millis() as u64,
                        },
                    );
                }
                Ok(outputs)
            }
            other => Err(ConvertError::UnsupportedFormat(format!(
                "Bilinmeyen arşiv aksiyonu: {other}"
            ))),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_action(
    id: &str,
    label: &str,
    icon: &str,
    target_ext: Option<&str>,
    is_primary: bool,
    available: bool,
    requires_tool: Option<String>,
    hint: Option<String>,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        category: FileCategory::Archive,
        converter_id: "archive".to_string(),
        is_primary,
        requires_tool,
        available,
        hint,
        sub_actions: Vec::new(),
    }
}

fn action_display_name(action_id: &str) -> &str {
    match action_id {
        "archive_to_zip" => "ZIP Yap",
        "archive_to_7z" => "7Z Yap",
        "archive_to_targz" => "TAR.GZ Yap",
        "extract_archive" => "Buraya Çıkar",
        "repack_zip" => "ZIP'e Dönüştür",
        "repack_7z" => "7Z'ye Dönüştür",
        _ => "Arşiv İşlemi",
    }
}

fn ext_eq(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

fn is_archive_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| ARCHIVE_EXTS.iter().any(|k| k.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

fn is_tar_gz_path(path: &Path) -> bool {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    lower.ends_with(".tar.gz") || lower.ends_with(".tgz")
}

fn archive_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") && name.len() > 7 {
        return name[..name.len() - 7].to_string();
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("archive")
        .to_string()
}

fn create_archive_from_inputs(
    inputs: &[PathBuf],
    options: &ConvertOptions,
) -> Result<PathBuf, ConvertError> {
    for p in inputs {
        if !p.exists() {
            return Err(ConvertError::InvalidInput(format!(
                "Yol bulunamadı: {}",
                p.display()
            )));
        }
    }

    let first = &inputs[0];
    let stem = if inputs.len() == 1 {
        first
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| {
                if first.is_dir() {
                    n.to_string()
                } else {
                    first
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(n)
                        .to_string()
                }
            })
            .unwrap_or_else(|| "archive".to_string())
    } else {
        "Archive".to_string()
    };

    let parent = first
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let synthetic = parent.join(format!("{stem}.tmp"));

    let ext = match options.action_id.as_str() {
        "archive_to_zip" => "zip",
        "archive_to_7z" => "7z",
        "archive_to_targz" => "tar.gz",
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Bilinmeyen arşivleme aksiyonu: {other}"
            )))
        }
    };

    let out_path = resolve_output_path(&synthetic, ext, options, OutputBehavior::AutoDedup)?;
    if let Some(p) = out_path.parent() {
        std::fs::create_dir_all(p)?;
    }

    let entries = collect_input_entries(inputs)?;
    pack_entries(&entries, ext, &out_path)?;
    Ok(out_path)
}

struct PackEntry {
    disk_path: PathBuf,
    archive_rel: String,
    is_dir: bool,
}

fn collect_input_entries(inputs: &[PathBuf]) -> Result<Vec<PackEntry>, ConvertError> {
    let mut entries = Vec::new();
    for input in inputs {
        let name = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| ConvertError::InvalidInput("Geçersiz dosya/klasör adı".into()))?;
        collect_recursive(input, name, &mut entries)?;
    }
    Ok(entries)
}

fn collect_dir_contents(dir: &Path) -> Result<Vec<PackEntry>, ConvertError> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        collect_recursive(&path, &name, &mut entries)?;
    }
    Ok(entries)
}

fn collect_recursive(
    path: &Path,
    rel_name: &str,
    out: &mut Vec<PackEntry>,
) -> Result<(), ConvertError> {
    let rel_unix = rel_name.replace('\\', "/");
    if path.is_dir() {
        out.push(PackEntry {
            disk_path: path.to_path_buf(),
            archive_rel: rel_unix.clone(),
            is_dir: true,
        });
        let mut children: Vec<_> = std::fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
        children.sort_by_key(|e| e.file_name());
        for child in children {
            let child_name = child.file_name().to_string_lossy().to_string();
            let child_rel = format!("{rel_unix}/{child_name}");
            collect_recursive(&child.path(), &child_rel, out)?;
        }
    } else if path.is_file() {
        out.push(PackEntry {
            disk_path: path.to_path_buf(),
            archive_rel: rel_unix,
            is_dir: false,
        });
    }
    Ok(())
}

fn pack_entries(entries: &[PackEntry], format_ext: &str, out_path: &Path) -> Result<(), ConvertError> {
    match format_ext {
        "zip" => {
            let file = File::create(out_path)?;
            let mut zip = ZipWriter::new(BufWriter::new(file));
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            for item in entries {
                if item.is_dir {
                    let dir_name = if item.archive_rel.ends_with('/') {
                        item.archive_rel.clone()
                    } else {
                        format!("{}/", item.archive_rel)
                    };
                    zip.add_directory(dir_name, opts)
                        .map_err(|e| ConvertError::ConversionFailed(format!("ZIP dizin hatası: {e}")))?;
                } else {
                    zip.start_file(&item.archive_rel, opts)
                        .map_err(|e| ConvertError::ConversionFailed(format!("ZIP dosya hatası: {e}")))?;
                    let mut src = BufReader::new(File::open(&item.disk_path)?);
                    std::io::copy(&mut src, &mut zip)?;
                }
            }
            zip.finish()
                .map_err(|e| ConvertError::ConversionFailed(format!("ZIP bitirme hatası: {e}")))?;
            Ok(())
        }
        "7z" => {
            let file = File::create(out_path)?;
            let mut sz = SevenZWriter::new(file)
                .map_err(|e| ConvertError::ConversionFailed(format!("7Z başlatma hatası: {e}")))?;
            for item in entries {
                let entry = SevenZArchiveEntry::from_path(&item.disk_path, item.archive_rel.clone());
                if item.is_dir {
                    sz.push_archive_entry::<&[u8]>(entry, None)
                        .map_err(|e| ConvertError::ConversionFailed(format!("7Z dizin hatası: {e}")))?;
                } else {
                    let src = File::open(&item.disk_path)?;
                    sz.push_archive_entry(entry, Some(src))
                        .map_err(|e| ConvertError::ConversionFailed(format!("7Z dosya hatası: {e}")))?;
                }
            }
            sz.finish()
                .map_err(|e| ConvertError::ConversionFailed(format!("7Z bitirme hatası: {e}")))?;
            Ok(())
        }
        "tar.gz" => {
            let file = File::create(out_path)?;
            let gz = GzEncoder::new(BufWriter::new(file), Compression::default());
            let mut tar = tar::Builder::new(gz);
            for item in entries {
                if item.is_dir {
                    tar.append_dir(&item.archive_rel, &item.disk_path)?;
                } else {
                    tar.append_path_with_name(&item.disk_path, &item.archive_rel)?;
                }
            }
            let gz = tar.into_inner()?;
            gz.finish()?;
            Ok(())
        }
        other => Err(ConvertError::UnsupportedFormat(format!(
            "Desteklenmeyen paketleme formatı: {other}"
        ))),
    }
}

fn process_archive_file(
    input: &Path,
    options: &ConvertOptions,
    tools: &DetectedTools,
) -> Result<PathBuf, ConvertError> {
    let stem = archive_stem(input);
    let parent = input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    match options.action_id.as_str() {
        "extract_archive" => {
            let synthetic = parent.join(&stem);
            let dest_dir =
                resolve_output_path(&synthetic, "", options, OutputBehavior::AutoDedup)?;
            std::fs::create_dir_all(&dest_dir)?;
            extract_any_archive(input, &dest_dir, tools)?;
            Ok(dest_dir)
        }
        "repack_zip" | "repack_7z" => {
            let target_ext = if options.action_id == "repack_zip" {
                "zip"
            } else {
                "7z"
            };
            let temp_dir = std::env::temp_dir().join(format!(
                "orbitconvert_repack_{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&temp_dir)?;
            let res = (|| {
                extract_any_archive(input, &temp_dir, tools)?;
                let entries = collect_dir_contents(&temp_dir)?;
                let synthetic = parent.join(format!("{stem}.tmp"));
                let out_path =
                    resolve_output_path(&synthetic, target_ext, options, OutputBehavior::AutoDedup)?;
                pack_entries(&entries, target_ext, &out_path)?;
                Ok(out_path)
            })();
            let _ = std::fs::remove_dir_all(&temp_dir);
            res
        }
        other => Err(ConvertError::UnsupportedFormat(format!(
            "Bilinmeyen arşiv aksiyonu: {other}"
        ))),
    }
}

fn extract_any_archive(
    input: &Path,
    dest_dir: &Path,
    tools: &DetectedTools,
) -> Result<(), ConvertError> {
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ext.as_str() {
        "zip" => extract_zip(input, dest_dir),
        "7z" => extract_7z(input, dest_dir),
        "tar" => extract_tar(BufReader::new(File::open(input)?), dest_dir),
        "tgz" => {
            let gz = GzDecoder::new(BufReader::new(File::open(input)?));
            extract_tar(gz, dest_dir)
        }
        "gz" => {
            if is_tar_gz_path(input) {
                let gz = GzDecoder::new(BufReader::new(File::open(input)?));
                extract_tar(gz, dest_dir)
            } else {
                let mut gz = GzDecoder::new(BufReader::new(File::open(input)?));
                let out_name = input
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("extracted");
                let out_file = safe_join(dest_dir, out_name)?;
                if let Some(p) = out_file.parent() {
                    std::fs::create_dir_all(p)?;
                }
                let mut writer = BufWriter::new(File::create(out_file)?);
                std::io::copy(&mut gz, &mut writer)?;
                Ok(())
            }
        }
        "rar" => extract_rar(input, dest_dir, tools),
        _ => Err(ConvertError::UnsupportedFormat(format!(
            "Desteklenmeyen arşiv formatı: .{ext}"
        ))),
    }
}

fn sanitize_rel_path(raw: &str) -> Result<Option<PathBuf>, ConvertError> {
    let normalized = raw.replace('\\', "/");
    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ConvertError::InvalidInput(format!(
                    "Güvenli olmayan arşiv yolu reddedildi (Zip-Slip): {raw}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(clean))
    }
}

fn safe_join(dest_dir: &Path, raw: &str) -> Result<PathBuf, ConvertError> {
    let rel = sanitize_rel_path(raw)?
        .ok_or_else(|| ConvertError::InvalidInput("Boş arşiv yolu".into()))?;
    let target = dest_dir.join(rel);
    if !target.starts_with(dest_dir) {
        return Err(ConvertError::InvalidInput(format!(
            "Hedef dizin dışına yazma engellendi: {raw}"
        )));
    }
    Ok(target)
}

fn extract_zip(input: &Path, dest_dir: &Path) -> Result<(), ConvertError> {
    let file = File::open(input)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz ZIP arşivi: {e}")))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| ConvertError::Io(format!("ZIP girişi okunamadı: {e}")))?;
        let Some(rel) = sanitize_rel_path(entry.name())? else {
            continue;
        };
        let out_path = dest_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = BufWriter::new(File::create(&out_path)?);
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }
    Ok(())
}

fn extract_tar<R: std::io::Read>(reader: R, dest_dir: &Path) -> Result<(), ConvertError> {
    let mut archive = tar::Archive::new(reader);
    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        let path_str = entry.path()?.to_string_lossy().to_string();
        let Some(rel) = sanitize_rel_path(&path_str)? else {
            continue;
        };
        let out_path = dest_dir.join(rel);
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else if entry_type.is_file() {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out_file = BufWriter::new(File::create(&out_path)?);
            std::io::copy(&mut entry, &mut out_file)?;
        }
    }
    Ok(())
}

fn extract_7z(input: &Path, dest_dir: &Path) -> Result<(), ConvertError> {
    let file = File::open(input)?;
    let len = file.metadata()?.len();
    let mut reader = SevenZReader::new(file, len, sevenz_rust::Password::empty())
        .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz 7Z arşivi: {e}")))?;

    reader
        .for_each_entries(|entry, stream| {
            let rel = match sanitize_rel_path(entry.name()) {
                Ok(Some(r)) => r,
                Ok(None) => return Ok(true),
                Err(e) => return Err(sevenz_rust::Error::other(e.to_string())),
            };
            let out_path = dest_dir.join(rel);
            if entry.is_directory() {
                std::fs::create_dir_all(&out_path).map_err(sevenz_rust::Error::io)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent).map_err(sevenz_rust::Error::io)?;
                }
                let mut out_file = BufWriter::new(File::create(&out_path).map_err(sevenz_rust::Error::io)?);
                std::io::copy(stream, &mut out_file).map_err(sevenz_rust::Error::io)?;
            }
            Ok(true)
        })
        .map_err(|e| ConvertError::ConversionFailed(format!("7Z açma hatası: {e}")))?;

    Ok(())
}

fn extract_rar(input: &Path, dest_dir: &Path, tools: &DetectedTools) -> Result<(), ConvertError> {
    if tools.unrar.installed {
        if let Some(unrar_path) = &tools.unrar.path {
            let mut cmd = std::process::Command::new(unrar_path);
            cmd.args(["x", "-o+", "-y"]);
            cmd.arg(input);
            cmd.arg(format!("{}\\", dest_dir.display()));
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let status = cmd
                .status()
                .map_err(|e| ConvertError::ConversionFailed(format!("UnRAR hatası: {e}")))?;
            if status.success() {
                return Ok(());
            }
        }
    }

    if tools.seven_zip.installed {
        if let Some(sz_path) = &tools.seven_zip.path {
            let mut cmd = std::process::Command::new(sz_path);
            cmd.args(["x", "-y", &format!("-o{}", dest_dir.display())]);
            cmd.arg(input);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let status = cmd
                .status()
                .map_err(|e| ConvertError::ConversionFailed(format!("7z hatası: {e}")))?;
            if status.success() {
                return Ok(());
            }
        }
    }

    Err(ConvertError::MissingTool(
        "RAR arşivi açmak için 7-Zip veya UnRAR gerekli".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbitconvert_archive_test_{name}_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn pack_extract_and_repack_zip_7z_targz() {
        let dir = temp_workspace("pack_extract");
        let src_dir = dir.join("project_files");
        std::fs::create_dir_all(src_dir.join("nested")).unwrap();
        std::fs::write(src_dir.join("readme.txt"), "Merhaba Arşiv").unwrap();
        std::fs::write(src_dir.join("nested").join("data.json"), "{\"ok\":true}").unwrap();

        let conv = ArchiveConverter;
        let tools = DetectedTools::default();
        let (tx, _rx) = unbounded_channel();

        // Directory -> ZIP
        let zip_outs = conv
            .convert(
                &[src_dir.clone()],
                &ConvertOptions {
                    action_id: "archive_to_zip".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(zip_outs[0].exists());
        assert_eq!(zip_outs[0].extension().unwrap(), "zip");

        // Directory -> 7Z
        let sz_outs = conv
            .convert(
                &[src_dir.clone()],
                &ConvertOptions {
                    action_id: "archive_to_7z".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(sz_outs[0].exists());
        assert_eq!(sz_outs[0].extension().unwrap(), "7z");

        // Directory -> TAR.GZ
        let tgz_outs = conv
            .convert(
                &[src_dir],
                &ConvertOptions {
                    action_id: "archive_to_targz".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(tgz_outs[0].exists());
        assert!(tgz_outs[0].to_string_lossy().ends_with(".tar.gz"));

        // Extract TAR.GZ into dedicated output_dir
        let extract_target = dir.join("extracted_tgz");
        let extracted = conv
            .convert(
                &tgz_outs,
                &ConvertOptions {
                    action_id: "extract_archive".into(),
                    output_dir: Some(extract_target),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(extracted[0].join("project_files/readme.txt").exists());
        assert!(extracted[0].join("project_files/nested/data.json").exists());

        // Repack 7Z -> ZIP
        let repacked = conv
            .convert(
                &sz_outs,
                &ConvertOptions {
                    action_id: "repack_zip".into(),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        assert_eq!(repacked[0].extension().unwrap(), "zip");
        let za = ZipArchive::new(File::open(&repacked[0]).unwrap()).unwrap();
        assert!(za.len() >= 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_slip_path_traversal_is_rejected() {
        assert!(sanitize_rel_path("../evil.txt").is_err());
        assert!(sanitize_rel_path("foo/../../evil.txt").is_err());
        assert!(sanitize_rel_path("/etc/passwd").is_err());
        assert_eq!(
            sanitize_rel_path("./safe/sub/file.txt").unwrap(),
            Some(PathBuf::from("safe/sub/file.txt"))
        );
    }

    #[test]
    fn rar_action_is_gated_when_tools_missing() {
        let conv = ArchiveConverter;
        let mut tools = DetectedTools::default();
        let rar = vec![PathBuf::from("bundle.rar")];

        let actions_missing = conv.actions_for(&rar, &tools);
        let extract = actions_missing
            .iter()
            .find(|a| a.id == "extract_archive")
            .unwrap();
        assert!(!extract.available);
        assert_eq!(extract.requires_tool.as_deref(), Some("7z / UnRAR"));

        tools.seven_zip.installed = true;
        let actions_ok = conv.actions_for(&rar, &tools);
        let extract_ok = actions_ok
            .iter()
            .find(|a| a.id == "extract_archive")
            .unwrap();
        assert!(extract_ok.available);
    }
}
