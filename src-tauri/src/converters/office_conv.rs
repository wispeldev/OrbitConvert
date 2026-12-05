use async_trait::async_trait;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;
use zip::ZipArchive;

use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction,
};

pub struct OfficeConverter;

const OFFICE_EXTS: &[&str] = &[
    "docx", "doc", "xlsx", "xls", "pptx", "ppt", "odt", "ods", "odp",
];
const WORD_EXTS: &[&str] = &["docx", "doc", "odt"];

#[async_trait]
impl Converter for OfficeConverter {
    fn id(&self) -> &'static str {
        "office"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Office
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        OFFICE_EXTS
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let mut actions = Vec::new();
        let office_paths: Vec<&PathBuf> = paths
            .iter()
            .filter(|p| !p.is_dir() && is_office_file(p))
            .collect();

        if office_paths.is_empty() {
            return actions;
        }

        let has_backend = tools.libreoffice.installed || tools.ms_office.installed;
        let pdf_hint = if tools.libreoffice.installed {
            Some("LibreOffice Headless".to_string())
        } else if tools.ms_office.installed {
            Some("Microsoft Office COM".to_string())
        } else {
            Some("LibreOffice veya Microsoft Office kurulu değil".to_string())
        };

        actions.push(RadialAction {
            id: "office_to_pdf".to_string(),
            label: "PDF'e Çevir".to_string(),
            icon: "file-text".to_string(),
            target_ext: Some("pdf".to_string()),
            category: FileCategory::Office,
            converter_id: "office".to_string(),
            is_primary: true,
            requires_tool: if has_backend {
                None
            } else {
                Some("LibreOffice / MS Office".to_string())
            },
            available: has_backend,
            hint: pdf_hint,
            sub_actions: Vec::new(),
        });

        let has_word = office_paths.iter().any(|p| is_word_file(p));
        if has_word {
            let all_docx = office_paths.iter().all(|p| ext_eq(p, "docx"));
            let txt_available = all_docx || has_backend;
            actions.push(RadialAction {
                id: "office_to_txt".to_string(),
                label: "Metne Çevir (TXT)".to_string(),
                icon: "align-left".to_string(),
                target_ext: Some("txt".to_string()),
                category: FileCategory::Office,
                converter_id: "office".to_string(),
                is_primary: false,
                requires_tool: if txt_available {
                    None
                } else {
                    Some("LibreOffice / MS Office".to_string())
                },
                available: txt_available,
                hint: if txt_available {
                    None
                } else {
                    Some("LibreOffice veya Microsoft Office kurulu değil".to_string())
                },
                sub_actions: Vec::new(),
            });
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
            return Err(ConvertError::InvalidInput("Girdi dosyası belirtilmedi".into()));
        }

        let job_id = uuid::Uuid::new_v4().to_string();
        let total = inputs.len();
        let started = Instant::now();
        let action_label = match options.action_id.as_str() {
            "office_to_pdf" => "PDF'e Çevir",
            "office_to_txt" => "Metne Çevir (TXT)",
            _ => "Ofis Dönüşümü",
        }
        .to_string();

        let mut outputs = Vec::with_capacity(total);
        for (idx, input) in inputs.iter().enumerate() {
            if !input.exists() || input.is_dir() {
                return Err(ConvertError::InvalidInput(format!(
                    "Geçersiz ofis dosyası: {}",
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
                    message: Some("Belge dönüştürülüyor...".into()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                },
            );

            let input_clone = input.clone();
            let opts_clone = options.clone();
            let tools_clone = tools.clone();
            let out_path = tokio::task::spawn_blocking(move || {
                convert_single(&input_clone, &opts_clone, &tools_clone)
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
}

fn ext_eq(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

fn is_office_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| OFFICE_EXTS.iter().any(|k| k.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

fn is_word_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| WORD_EXTS.iter().any(|k| k.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

fn convert_single(
    input: &Path,
    options: &ConvertOptions,
    tools: &DetectedTools,
) -> Result<PathBuf, ConvertError> {
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match options.action_id.as_str() {
        "office_to_pdf" => {
            let out_path =
                resolve_output_path(input, "pdf", options, OutputBehavior::AutoDedup)?;

            if tools.libreoffice.installed {
                if let Some(lo_path) = &tools.libreoffice.path {
                    return convert_via_libreoffice(lo_path, input, "pdf", &out_path);
                }
            }
            if tools.ms_office.installed {
                return convert_via_ms_office_com(input, &ext, "pdf", &out_path);
            }

            Err(ConvertError::MissingTool(
                "LibreOffice veya Microsoft Office kurulu değil".into(),
            ))
        }
        "office_to_txt" => {
            let out_path =
                resolve_output_path(input, "txt", options, OutputBehavior::AutoDedup)?;

            if ext == "docx" {
                if let Ok(text) = extract_docx_text(input) {
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&out_path, text)?;
                    return Ok(out_path);
                }
            }

            if tools.libreoffice.installed {
                if let Some(lo_path) = &tools.libreoffice.path {
                    return convert_via_libreoffice(lo_path, input, "txt", &out_path);
                }
            }
            if tools.ms_office.installed && WORD_EXTS.contains(&ext.as_str()) {
                return convert_via_ms_office_com(input, &ext, "txt", &out_path);
            }

            Err(ConvertError::MissingTool(
                "LibreOffice veya Microsoft Office kurulu değil".into(),
            ))
        }
        other => Err(ConvertError::UnsupportedFormat(format!(
            "Bilinmeyen ofis dönüşüm aksiyonu: {other}"
        ))),
    }
}

/// Pure-Rust `.docx` text extractor reading `word/document.xml` paragraphs.
fn extract_docx_text(path: &Path) -> Result<String, ConvertError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz DOCX arşivi: {e}")))?;

    let mut doc_xml = String::new();
    {
        let mut entry = archive
            .by_name("word/document.xml")
            .map_err(|e| ConvertError::InvalidInput(format!("word/document.xml bulunamadı: {e}")))?;
        entry.read_to_string(&mut doc_xml)?;
    }

    let xml = roxmltree::Document::parse(&doc_xml)
        .map_err(|e| ConvertError::InvalidInput(format!("DOCX XML hatası: {e}")))?;

    let mut paragraphs = Vec::new();
    for node in xml.descendants() {
        if node.tag_name().name() == "p" {
            let mut para = String::new();
            for child in node.descendants() {
                match child.tag_name().name() {
                    "t" => {
                        if let Some(t) = child.text() {
                            para.push_str(t);
                        }
                    }
                    "tab" => para.push('\t'),
                    "br" => para.push('\n'),
                    _ => {}
                }
            }
            paragraphs.push(para);
        }
    }

    Ok(paragraphs.join("\n"))
}

fn convert_via_libreoffice(
    lo_path: &str,
    input: &Path,
    target_ext: &str,
    final_out_path: &Path,
) -> Result<PathBuf, ConvertError> {
    let temp_dir =
        std::env::temp_dir().join(format!("orbitconvert_lo_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir)?;

    let mut cmd = std::process::Command::new(lo_path);
    cmd.args([
        "--headless",
        "--norestore",
        "--convert-to",
        target_ext,
        "--outdir",
    ]);
    cmd.arg(&temp_dir);
    cmd.arg(input);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let status = cmd
        .status()
        .map_err(|e| ConvertError::ConversionFailed(format!("LibreOffice başlatılamadı: {e}")))?;

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let expected = temp_dir.join(format!("{stem}.{target_ext}"));

    if status.success() && expected.exists() {
        if let Some(parent) = final_out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::rename(&expected, final_out_path).is_err() {
            std::fs::copy(&expected, final_out_path)?;
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
        Ok(final_out_path.to_path_buf())
    } else {
        let _ = std::fs::remove_dir_all(&temp_dir);
        Err(ConvertError::ConversionFailed(
            "LibreOffice belge dönüşümü başarısız".into(),
        ))
    }
}

fn convert_via_ms_office_com(
    input: &Path,
    ext: &str,
    target_ext: &str,
    out_path: &Path,
) -> Result<PathBuf, ConvertError> {
    let abs_in = std::fs::canonicalize(input).unwrap_or_else(|_| input.to_path_buf());
    let abs_out = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        std::env::current_dir()?.join(out_path)
    };
    if let Some(parent) = abs_out.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let script = match (ext, target_ext) {
        ("docx" | "doc" | "odt", "pdf") => {
            r#"
$word = New-Object -ComObject Word.Application
$word.Visible = $false
$word.DisplayAlerts = 0
try {
    $doc = $word.Documents.Open($env:ORBIT_IN_PATH, $false, $true)
    $doc.ExportAsFixedFormat($env:ORBIT_OUT_PATH, 17)
    $doc.Close($false)
} finally {
    $word.Quit()
}
"#
        }
        ("docx" | "doc" | "odt", "txt") => {
            r#"
$word = New-Object -ComObject Word.Application
$word.Visible = $false
$word.DisplayAlerts = 0
try {
    $doc = $word.Documents.Open($env:ORBIT_IN_PATH, $false, $true)
    $doc.SaveAs2($env:ORBIT_OUT_PATH, 2)
    $doc.Close($false)
} finally {
    $word.Quit()
}
"#
        }
        ("xlsx" | "xls" | "ods", "pdf") => {
            r#"
$excel = New-Object -ComObject Excel.Application
$excel.Visible = $false
$excel.DisplayAlerts = $false
try {
    $wb = $excel.Workbooks.Open($env:ORBIT_IN_PATH, 0, $true)
    $wb.ExportAsFixedFormat(0, $env:ORBIT_OUT_PATH)
    $wb.Close($false)
} finally {
    $excel.Quit()
}
"#
        }
        ("pptx" | "ppt" | "odp", "pdf") => {
            r#"
$ppt = New-Object -ComObject PowerPoint.Application
try {
    $pres = $ppt.Presentations.Open($env:ORBIT_IN_PATH, $true, $false, $false)
    $pres.SaveAs($env:ORBIT_OUT_PATH, 32)
    $pres.Close()
} finally {
    $ppt.Quit()
}
"#
        }
        _ => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "MS Office COM '{ext}' -> '{target_ext}' desteklemiyor"
            )))
        }
    };

    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    cmd.env("ORBIT_IN_PATH", &abs_in);
    cmd.env("ORBIT_OUT_PATH", &abs_out);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let output = cmd
        .output()
        .map_err(|e| ConvertError::ConversionFailed(format!("PowerShell COM hatası: {e}")))?;

    if output.status.success() && abs_out.exists() {
        Ok(out_path.to_path_buf())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ConvertError::ConversionFailed(format!(
            "Microsoft Office COM dönüşümü başarısız: {}",
            stderr.trim()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbitconvert_office_test_{name}_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn create_minimal_docx(path: &Path) {
        use std::io::Write;
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();

        zip.start_file("[Content_Types].xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#,
        )
        .unwrap();

        zip.start_file("word/document.xml", opts).unwrap();
        zip.write_all(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Birinci paragraf</w:t></w:r></w:p>
    <w:p><w:r><w:t>İkinci paragraf Türkçe</w:t></w:r></w:p>
  </w:body>
</w:document>"#
                .as_bytes(),
        )
        .unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn actions_for_gates_office_to_pdf_when_no_backend_installed() {
        let conv = OfficeConverter;
        let mut tools = DetectedTools::default();
        let docx = vec![PathBuf::from("report.docx")];

        let actions_none = conv.actions_for(&docx, &tools);
        let pdf_act = actions_none
            .iter()
            .find(|a| a.id == "office_to_pdf")
            .unwrap();
        assert!(!pdf_act.available);
        assert_eq!(
            pdf_act.requires_tool.as_deref(),
            Some("LibreOffice / MS Office")
        );
        assert_eq!(
            pdf_act.hint.as_deref(),
            Some("LibreOffice veya Microsoft Office kurulu değil")
        );

        let txt_act = actions_none
            .iter()
            .find(|a| a.id == "office_to_txt")
            .unwrap();
        assert!(txt_act.available);

        tools.libreoffice.installed = true;
        let actions_lo = conv.actions_for(&docx, &tools);
        assert!(
            actions_lo
                .iter()
                .find(|a| a.id == "office_to_pdf")
                .unwrap()
                .available
        );
    }

    #[tokio::test]
    async fn docx_to_txt_and_missing_tool_error_for_pdf() {
        let dir = temp_workspace("docx");
        let docx_path = dir.join("rapor.docx");
        create_minimal_docx(&docx_path);

        let conv = OfficeConverter;
        let tools = DetectedTools::default();
        let (tx, _rx) = unbounded_channel();

        let txt_outs = conv
            .convert(
                &[docx_path.clone()],
                &ConvertOptions {
                    action_id: "office_to_txt".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let txt = std::fs::read_to_string(&txt_outs[0]).unwrap();
        assert!(txt.contains("Birinci paragraf"));
        assert!(txt.contains("İkinci paragraf Türkçe"));

        let err = conv
            .convert(
                &[docx_path],
                &ConvertOptions {
                    action_id: "office_to_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, ConvertError::MissingTool(_)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
