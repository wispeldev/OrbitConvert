use async_trait::async_trait;
use image::GenericImageView;
use lopdf::{Document, Object, ObjectId};
use std::collections::BTreeMap;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::converters::ebook_conv::write_epub3_from_chapters;
use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction, SubAction,
};

pub struct PdfConverter;

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tiff"];

#[async_trait]
impl Converter for PdfConverter {
    fn id(&self) -> &'static str {
        "pdf"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Document
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &["pdf", "png", "jpg", "jpeg", "webp", "bmp", "tiff"]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let mut actions = Vec::new();
        if paths.is_empty() {
            return actions;
        }

        let has_pdf = paths.iter().any(|p| !p.is_dir() && ext_eq(p, "pdf"));
        let all_pdf_or_img = paths
            .iter()
            .all(|p| !p.is_dir() && (ext_eq(p, "pdf") || is_supported_image(p)));

        if has_pdf {
            let winrt_ok = cfg!(windows);
            actions.push(RadialAction {
                id: "pdf_to_image".to_string(),
                label: "Görsele Çevir".to_string(),
                icon: "image".to_string(),
                target_ext: Some("png".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: true,
                requires_tool: if winrt_ok {
                    None
                } else {
                    Some("Windows.Data.Pdf".to_string())
                },
                available: winrt_ok,
                hint: if winrt_ok {
                    Some("Windows WinRT PDF render".to_string())
                } else {
                    Some("Yalnızca Windows'ta desteklenir".to_string())
                },
                sub_actions: vec![
                    SubAction {
                        id: "pdf_to_png".to_string(),
                        label: "PDF → PNG".to_string(),
                        target_ext: Some("png".to_string()),
                        options: None,
                        requires_tool: None,
                        available: winrt_ok,
                        hint: None,
                    },
                    SubAction {
                        id: "pdf_to_jpg".to_string(),
                        label: "PDF → JPG".to_string(),
                        target_ext: Some("jpg".to_string()),
                        options: None,
                        requires_tool: None,
                        available: winrt_ok,
                        hint: None,
                    },
                ],
            });

            actions.push(RadialAction {
                id: "compress_pdf".to_string(),
                label: "PDF Sıkıştır".to_string(),
                icon: "minimize-2".to_string(),
                target_ext: Some("pdf".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: true,
                requires_tool: None,
                available: true,
                hint: Some(if tools.ghostscript.installed {
                    "Ghostscript + yapısal sıkıştırma".to_string()
                } else {
                    "Saf Rust yapısal sıkıştırma".to_string()
                }),
                sub_actions: Vec::new(),
            });

            actions.push(RadialAction {
                id: "split_pdf".to_string(),
                label: "Sayfalara Böl".to_string(),
                icon: "scissors".to_string(),
                target_ext: Some("pdf".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: false,
                requires_tool: None,
                available: true,
                hint: None,
                sub_actions: Vec::new(),
            });

            actions.push(RadialAction {
                id: "pdf_to_txt".to_string(),
                label: "Metne Çevir (TXT)".to_string(),
                icon: "file-text".to_string(),
                target_ext: Some("txt".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: false,
                requires_tool: None,
                available: true,
                hint: None,
                sub_actions: Vec::new(),
            });

            actions.push(RadialAction {
                id: "pdf_to_epub".to_string(),
                label: "EPUB'a Çevir".to_string(),
                icon: "book-open".to_string(),
                target_ext: Some("epub".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: false,
                requires_tool: None,
                available: true,
                hint: None,
                sub_actions: Vec::new(),
            });
        }

        if paths.len() > 1 && all_pdf_or_img {
            actions.push(RadialAction {
                id: "merge_pdf".to_string(),
                label: "Tek PDF'te Birleştir".to_string(),
                icon: "layers".to_string(),
                target_ext: Some("pdf".to_string()),
                category: FileCategory::Document,
                converter_id: "pdf".to_string(),
                is_primary: !has_pdf,
                requires_tool: None,
                available: true,
                hint: None,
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
        let started = Instant::now();
        let action_label = action_display_name(&options.action_id).to_string();

        if options.action_id == "merge_pdf" {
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
                    percent: 10.0,
                    status: ProgressStatus::Running,
                    message: Some("PDF dosyaları birleştiriliyor...".into()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                },
            );

            let inputs_vec = inputs.to_vec();
            let opts = options.clone();
            let out_path =
                tokio::task::spawn_blocking(move || merge_inputs_to_pdf(&inputs_vec, &opts))
                    .await
                    .map_err(|e| ConvertError::Internal(format!("Görev hatası: {e}")))??;

            let output_size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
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
                    output_size_bytes: output_size,
                    percent: 100.0,
                    status: ProgressStatus::Completed,
                    message: Some("Birleştirme tamamlandı".into()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                },
            );
            return Ok(vec![out_path]);
        }

        let total = inputs.len();
        let mut all_outputs = Vec::new();

        for (idx, input) in inputs.iter().enumerate() {
            if !input.exists() || input.is_dir() {
                return Err(ConvertError::InvalidInput(format!(
                    "Geçersiz dosya: {}",
                    input.display()
                )));
            }
            if !ext_eq(input, "pdf") {
                return Err(ConvertError::UnsupportedFormat(format!(
                    "Bu işlem için .pdf dosyası gerekli: {}",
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
                    message: Some("PDF işleniyor...".into()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                },
            );

            let input_clone = input.clone();
            let opts_clone = options.clone();
            let tools_clone = tools.clone();
            let produced = tokio::task::spawn_blocking(move || {
                process_single_pdf(&input_clone, &opts_clone, &tools_clone)
            })
            .await
            .map_err(|e| ConvertError::Internal(format!("Görev hatası: {e}")))??;

            let output_size: u64 = produced
                .iter()
                .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
                .sum();
            let first_out = produced.first().map(|p| p.to_string_lossy().to_string());
            all_outputs.extend(produced);

            let is_last = idx + 1 == total;
            emit_progress(
                &progress,
                ProgressUpdate {
                    job_id: job_id.clone(),
                    file_index: idx,
                    total_files: total,
                    source_path: input.to_string_lossy().to_string(),
                    output_path: first_out,
                    action_label: action_label.clone(),
                    input_size_bytes: input_size,
                    output_size_bytes: output_size,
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

        Ok(all_outputs)
    }
}

fn ext_eq(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.iter().any(|k| k.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

fn action_display_name(action_id: &str) -> &str {
    match action_id {
        "pdf_to_image" | "pdf_to_png" => "PDF → PNG",
        "pdf_to_jpg" => "PDF → JPG",
        "compress_pdf" => "PDF Sıkıştır",
        "split_pdf" => "Sayfalara Böl",
        "pdf_to_txt" => "Metne Çevir (TXT)",
        "pdf_to_epub" => "EPUB'a Çevir",
        "merge_pdf" => "Tek PDF'te Birleştir",
        _ => "PDF Dönüşümü",
    }
}

fn process_single_pdf(
    input: &Path,
    options: &ConvertOptions,
    tools: &DetectedTools,
) -> Result<Vec<PathBuf>, ConvertError> {
    match options.action_id.as_str() {
        "pdf_to_png" => render_pdf_to_images(input, "png", options),
        "pdf_to_jpg" => render_pdf_to_images(input, "jpg", options),
        "pdf_to_image" => {
            let ext = options
                .target_ext
                .as_deref()
                .map(|s| s.trim_start_matches('.').to_ascii_lowercase())
                .filter(|s| s == "jpg" || s == "jpeg" || s == "png")
                .unwrap_or_else(|| "png".to_string());
            let norm = if ext == "jpeg" { "jpg" } else { ext.as_str() };
            render_pdf_to_images(input, norm, options)
        }
        "compress_pdf" => compress_pdf_file(input, options, tools).map(|p| vec![p]),
        "split_pdf" => split_pdf_pages(input, options),
        "pdf_to_txt" => extract_pdf_to_txt(input, options).map(|p| vec![p]),
        "pdf_to_epub" => convert_pdf_to_epub(input, options).map(|p| vec![p]),
        other => Err(ConvertError::UnsupportedFormat(format!(
            "Bilinmeyen PDF aksiyonu: {other}"
        ))),
    }
}

fn render_pdf_to_images(
    input: &Path,
    target_ext: &str,
    options: &ConvertOptions,
) -> Result<Vec<PathBuf>, ConvertError> {
    #[cfg(windows)]
    {
        let pdf_bytes = std::fs::read(input)?;
        let scale = options.scale.unwrap_or(2.0).clamp(0.5, 4.0);
        let is_jpeg = target_ext.eq_ignore_ascii_case("jpg")
            || target_ext.eq_ignore_ascii_case("jpeg");

        // Run WinRT on a dedicated MTA thread so COM initialization never conflicts with caller thread.
        let handle = std::thread::spawn(move || winrt_render_pdf_bytes(&pdf_bytes, is_jpeg, scale));
        let rendered_pages = handle
            .join()
            .map_err(|_| ConvertError::Internal("WinRT PDF render thread panikledi".into()))??;

        let stem = input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("page");
        let parent = input
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));

        let mut outputs = Vec::with_capacity(rendered_pages.len());
        let multi = rendered_pages.len() > 1;
        for (idx, bytes) in rendered_pages.into_iter().enumerate() {
            let synthetic = if multi {
                parent.join(format!("{stem}_page_{}.tmp", idx + 1))
            } else {
                input.to_path_buf()
            };
            let out_path =
                resolve_output_path(&synthetic, target_ext, options, OutputBehavior::AutoDedup)?;
            std::fs::write(&out_path, bytes)?;
            outputs.push(out_path);
        }
        Ok(outputs)
    }

    #[cfg(not(windows))]
    {
        let _ = (input, target_ext, options);
        Err(ConvertError::MissingTool(
            "PDF → Görsel dönüşümü Windows.Data.Pdf gerektirir".into(),
        ))
    }
}

#[cfg(windows)]
fn winrt_render_pdf_bytes(
    pdf_bytes: &[u8],
    is_jpeg: bool,
    scale: f32,
) -> Result<Vec<Vec<u8>>, ConvertError> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // S_OK (0) or S_FALSE (1) means we own a CoInitialize ref; RPC_E_CHANGED_MODE (0x80010106) means already initialized.
    let should_uninit = hr.is_ok();
    let _guard = ComGuard(should_uninit);

    let map_win = |e: windows::core::Error| {
        ConvertError::ConversionFailed(format!("WinRT PDF hatası: {e}"))
    };

    let input_stream = InMemoryRandomAccessStream::new().map_err(map_win)?;
    {
        let writer = DataWriter::CreateDataWriter(&input_stream).map_err(map_win)?;
        writer.WriteBytes(pdf_bytes).map_err(map_win)?;
        writer
            .StoreAsync()
            .map_err(map_win)?
            .get()
            .map_err(map_win)?;
        writer
            .FlushAsync()
            .map_err(map_win)?
            .get()
            .map_err(map_win)?;
        writer.DetachStream().map_err(map_win)?;
    }
    input_stream.Seek(0).map_err(map_win)?;

    let doc = PdfDocument::LoadFromStreamAsync(&input_stream)
        .map_err(map_win)?
        .get()
        .map_err(map_win)?;

    let page_count = doc.PageCount().map_err(map_win)?;
    if page_count == 0 {
        return Err(ConvertError::InvalidInput("PDF sayfa içermiyor".into()));
    }

    let encoder_id = if is_jpeg {
        BitmapEncoder::JpegEncoderId().map_err(map_win)?
    } else {
        BitmapEncoder::PngEncoderId().map_err(map_win)?
    };

    let mut pages_out = Vec::with_capacity(page_count as usize);
    for idx in 0..page_count {
        let page = doc.GetPage(idx).map_err(map_win)?;
        let size = page.Size().map_err(map_win)?;
        let render_opts = PdfPageRenderOptions::new().map_err(map_win)?;
        render_opts
            .SetBitmapEncoderId(encoder_id)
            .map_err(map_win)?;
        let target_w = ((size.Width * scale).round() as u32).max(1);
        let target_h = ((size.Height * scale).round() as u32).max(1);
        render_opts
            .SetDestinationWidth(target_w)
            .map_err(map_win)?;
        render_opts
            .SetDestinationHeight(target_h)
            .map_err(map_win)?;

        let out_stream = InMemoryRandomAccessStream::new().map_err(map_win)?;
        page.RenderWithOptionsToStreamAsync(&out_stream, &render_opts)
            .map_err(map_win)?
            .get()
            .map_err(map_win)?;

        let byte_len = out_stream.Size().map_err(map_win)? as usize;
        out_stream.Seek(0).map_err(map_win)?;
        let reader = DataReader::CreateDataReader(&out_stream).map_err(map_win)?;
        reader
            .LoadAsync(byte_len as u32)
            .map_err(map_win)?
            .get()
            .map_err(map_win)?;
        let mut buf = vec![0u8; byte_len];
        reader.ReadBytes(&mut buf).map_err(map_win)?;
        pages_out.push(buf);
    }

    Ok(pages_out)
}

fn compress_pdf_file(
    input: &Path,
    options: &ConvertOptions,
    tools: &DetectedTools,
) -> Result<PathBuf, ConvertError> {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let parent = input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let synthetic = parent.join(format!("{stem}_compressed.pdf"));
    let out_path = resolve_output_path(&synthetic, "pdf", options, OutputBehavior::AutoDedup)?;

    if tools.ghostscript.installed {
        if let Some(gs_path) = &tools.ghostscript.path {
            if try_ghostscript_compress(gs_path, input, &out_path, options.quality).is_ok() {
                return Ok(out_path);
            }
        }
    }

    let mut doc = Document::load(input)
        .map_err(|e| ConvertError::InvalidInput(format!("PDF yüklenemedi: {e}")))?;
    doc.prune_objects();
    doc.renumber_objects();
    doc.compress();
    doc.save(&out_path)
        .map_err(|e| ConvertError::ConversionFailed(format!("Sıkıştırılmış PDF kaydedilemedi: {e}")))?;

    Ok(out_path)
}

fn try_ghostscript_compress(
    gs_path: &str,
    input: &Path,
    out_path: &Path,
    quality: Option<u8>,
) -> Result<(), ConvertError> {
    let preset = match quality.unwrap_or(75) {
        0..=50 => "/screen",
        51..=80 => "/ebook",
        _ => "/printer",
    };

    let mut cmd = std::process::Command::new(gs_path);
    cmd.args([
        "-sDEVICE=pdfwrite",
        "-dCompatibilityLevel=1.4",
        &format!("-dPDFSETTINGS={preset}"),
        "-dNOPAUSE",
        "-dQUIET",
        "-dBATCH",
        &format!("-sOutputFile={}", out_path.display()),
    ]);
    cmd.arg(input);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let status = cmd
        .status()
        .map_err(|e| ConvertError::ConversionFailed(format!("Ghostscript başlatılamadı: {e}")))?;
    if status.success() && out_path.exists() {
        Ok(())
    } else {
        Err(ConvertError::ConversionFailed(
            "Ghostscript PDF sıkıştırma başarısız".into(),
        ))
    }
}

fn split_pdf_pages(input: &Path, options: &ConvertOptions) -> Result<Vec<PathBuf>, ConvertError> {
    let doc = Document::load(input)
        .map_err(|e| ConvertError::InvalidInput(format!("PDF yüklenemedi: {e}")))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(ConvertError::InvalidInput("PDF sayfa içermiyor".into()));
    }

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let parent = input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let all_page_nums: Vec<u32> = pages.keys().copied().collect();
    let mut outputs = Vec::with_capacity(all_page_nums.len());

    for page_num in &all_page_nums {
        let mut page_doc = doc.clone();
        let to_delete: Vec<u32> = all_page_nums
            .iter()
            .copied()
            .filter(|n| n != page_num)
            .collect();
        if !to_delete.is_empty() {
            page_doc.delete_pages(&to_delete);
        }
        page_doc.prune_objects();
        page_doc.renumber_objects();
        page_doc.compress();

        let synthetic = parent.join(format!("{stem}_page_{page_num}.pdf"));
        let out_path =
            resolve_output_path(&synthetic, "pdf", options, OutputBehavior::AutoDedup)?;
        page_doc.save(&out_path).map_err(|e| {
            ConvertError::ConversionFailed(format!("Sayfa {page_num} kaydedilemedi: {e}"))
        })?;
        outputs.push(out_path);
    }

    Ok(outputs)
}

fn extract_pdf_pages_text(input: &Path) -> Result<(String, Vec<String>), ConvertError> {
    let doc = Document::load(input)
        .map_err(|e| ConvertError::InvalidInput(format!("PDF yüklenemedi: {e}")))?;
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err(ConvertError::InvalidInput("PDF sayfa içermiyor".into()));
    }

    let mut page_texts = Vec::with_capacity(pages.len());
    for page_num in pages.keys() {
        let text = doc.extract_text(&[*page_num]).unwrap_or_default();
        page_texts.push(text.trim().to_string());
    }

    let title = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Document")
        .to_string();
    Ok((title, page_texts))
}

fn extract_pdf_to_txt(input: &Path, options: &ConvertOptions) -> Result<PathBuf, ConvertError> {
    let (_title, page_texts) = extract_pdf_pages_text(input)?;
    let out_path = resolve_output_path(input, "txt", options, OutputBehavior::AutoDedup)?;
    let joined = page_texts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    std::fs::write(&out_path, joined)?;
    Ok(out_path)
}

fn convert_pdf_to_epub(input: &Path, options: &ConvertOptions) -> Result<PathBuf, ConvertError> {
    let (title, page_texts) = extract_pdf_pages_text(input)?;
    let chapters: Vec<(String, String)> = page_texts
        .into_iter()
        .enumerate()
        .map(|(idx, text)| (format!("Sayfa {}", idx + 1), text))
        .collect();
    let out_path = resolve_output_path(input, "epub", options, OutputBehavior::AutoDedup)?;
    write_epub3_from_chapters(&title, &chapters, &out_path)?;
    Ok(out_path)
}

fn merge_inputs_to_pdf(inputs: &[PathBuf], options: &ConvertOptions) -> Result<PathBuf, ConvertError> {
    let mut docs = Vec::with_capacity(inputs.len());
    for path in inputs {
        if !path.exists() || path.is_dir() {
            return Err(ConvertError::InvalidInput(format!(
                "Geçersiz dosya: {}",
                path.display()
            )));
        }
        if ext_eq(path, "pdf") {
            let doc = Document::load(path)
                .map_err(|e| ConvertError::InvalidInput(format!("PDF yüklenemedi: {e}")))?;
            docs.push(doc);
        } else if is_supported_image(path) {
            docs.push(image_to_lopdf_document(path)?);
        } else {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Birleştirme için desteklenmeyen dosya: {}",
                path.display()
            )));
        }
    }

    let mut merged = merge_lopdf_documents(docs)?;
    merged.compress();

    let first = &inputs[0];
    let stem = first
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("merged");
    let parent = first
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let synthetic = parent.join(format!("{stem}_merged.pdf"));
    let out_path = resolve_output_path(&synthetic, "pdf", options, OutputBehavior::AutoDedup)?;
    merged
        .save(&out_path)
        .map_err(|e| ConvertError::ConversionFailed(format!("Birleştirilmiş PDF kaydedilemedi: {e}")))?;

    Ok(out_path)
}

fn image_to_lopdf_document(path: &Path) -> Result<Document, ConvertError> {
    use printpdf::{ColorBits, ColorSpace, Image, ImageTransform, ImageXObject, Mm, PdfDocument, Px};

    let dyn_img = image::open(path)
        .map_err(|e| ConvertError::InvalidInput(format!("Görsel okunamadı: {e}")))?;
    let (w, h) = dyn_img.dimensions();
    if w == 0 || h == 0 {
        return Err(ConvertError::InvalidInput("Boş görsel".into()));
    }

    // Composite alpha onto white background for clean PDF rendering.
    let rgba = dyn_img.to_rgba8();
    let mut rgb_raw = Vec::with_capacity((w * h * 3) as usize);
    for px in rgba.pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        rgb_raw.push((px[0] as f32 * a + 255.0 * inv).round() as u8);
        rgb_raw.push((px[1] as f32 * a + 255.0 * inv).round() as u8);
        rgb_raw.push((px[2] as f32 * a + 255.0 * inv).round() as u8);
    }

    let dpi = 150.0_f32;
    let width_mm = (w as f32 / dpi) * 25.4;
    let height_mm = (h as f32 / dpi) * 25.4;

    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Image");
    let (doc, page1, layer1) = PdfDocument::new(title, Mm(width_mm), Mm(height_mm), "Layer 1");
    let layer = doc.get_page(page1).get_layer(layer1);

    let xobj = ImageXObject {
        width: Px(w as usize),
        height: Px(h as usize),
        color_space: ColorSpace::Rgb,
        bits_per_component: ColorBits::Bit8,
        interpolate: true,
        image_data: rgb_raw,
        image_filter: None,
        smask: None,
        clipping_bbox: None,
    };

    Image::from(xobj).add_to_layer(
        layer,
        ImageTransform {
            dpi: Some(dpi),
            ..Default::default()
        },
    );

    let mut bytes = Vec::new();
    {
        let mut writer = BufWriter::new(&mut bytes);
        doc.save(&mut writer)
            .map_err(|e| ConvertError::ConversionFailed(format!("Görsel PDF oluşturma hatası: {e}")))?;
    }

    Document::load_mem(&bytes)
        .map_err(|e| ConvertError::ConversionFailed(format!("Bellek PDF ayrıştırma hatası: {e}")))
}

fn merge_lopdf_documents(docs: Vec<Document>) -> Result<Document, ConvertError> {
    if docs.is_empty() {
        return Err(ConvertError::InvalidInput("Birleştirilecek PDF yok".into()));
    }

    let mut max_id = 1u32;
    let mut ordered_pages: Vec<(ObjectId, Object)> = Vec::new();
    let mut all_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut document = Document::with_version("1.5");

    for mut doc in docs {
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        let pages_map = doc.get_pages();
        for (_page_num, page_id) in pages_map {
            let mut page_obj = doc
                .get_object(page_id)
                .map_err(|e| ConvertError::ConversionFailed(format!("Sayfa okunamadı: {e}")))?
                .to_owned();

            // Resolve inherited MediaBox / CropBox / Resources / Rotate from ancestor Pages nodes
            if let Ok(page_dict) = page_obj.as_dict_mut() {
                for key in [b"MediaBox".as_slice(), b"CropBox", b"Resources", b"Rotate"] {
                    if !page_dict.has(key) {
                        if let Some(inherited) = find_inherited_attr(&doc, page_id, key) {
                            page_dict.set(key, inherited);
                        }
                    }
                }
            }
            ordered_pages.push((page_id, page_obj));
        }
        all_objects.extend(doc.objects);
    }

    if ordered_pages.is_empty() {
        return Err(ConvertError::InvalidInput("PDF'lerde sayfa bulunamadı".into()));
    }

    let mut catalog_id: Option<(ObjectId, Object)> = None;
    let mut pages_id: Option<(ObjectId, Object)> = None;

    for (object_id, object) in &all_objects {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                if catalog_id.is_none() {
                    catalog_id = Some((*object_id, object.clone()));
                }
            }
            b"Pages" => {
                if pages_id.is_none() {
                    pages_id = Some((*object_id, object.clone()));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                document.objects.insert(*object_id, object.clone());
            }
        }
    }

    let (pages_obj_id, pages_obj) = pages_id.ok_or_else(|| {
        ConvertError::InvalidInput("PDF Pages kök nesnesi bulunamadı".into())
    })?;
    let (catalog_obj_id, catalog_obj) = catalog_id.ok_or_else(|| {
        ConvertError::InvalidInput("PDF Catalog kök nesnesi bulunamadı".into())
    })?;

    let mut kids = Vec::with_capacity(ordered_pages.len());
    for (page_id, object) in ordered_pages {
        if let Ok(mut dict) = object.as_dict().cloned() {
            dict.set("Parent", pages_obj_id);
            document.objects.insert(page_id, Object::Dictionary(dict));
            kids.push(Object::Reference(page_id));
        }
    }

    let mut pages_dict = pages_obj
        .as_dict()
        .cloned()
        .map_err(|_| ConvertError::InvalidInput("Geçersiz Pages sözlüğü".into()))?;
    pages_dict.set("Count", kids.len() as u32);
    pages_dict.set("Kids", kids);
    document
        .objects
        .insert(pages_obj_id, Object::Dictionary(pages_dict));

    let mut catalog_dict = catalog_obj
        .as_dict()
        .cloned()
        .map_err(|_| ConvertError::InvalidInput("Geçersiz Catalog sözlüğü".into()))?;
    catalog_dict.set("Pages", pages_obj_id);
    catalog_dict.remove(b"Outlines");
    document
        .objects
        .insert(catalog_obj_id, Object::Dictionary(catalog_dict));

    document.trailer.set("Root", catalog_obj_id);
    document.max_id = document.objects.keys().map(|(id, _)| *id).max().unwrap_or(0);
    document.renumber_objects();

    Ok(document)
}

fn find_inherited_attr(doc: &Document, start_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current_id = start_id;
    for _ in 0..16 {
        let dict = doc.get_dictionary(current_id).ok()?;
        let parent_ref = dict.get(b"Parent").ok()?.as_reference().ok()?;
        let parent_dict = doc.get_dictionary(parent_ref).ok()?;
        if let Ok(val) = parent_dict.get(key) {
            return Some(val.clone());
        }
        current_id = parent_ref;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::converters::data_conv::render_text_to_pdf;
    use tokio::sync::mpsc::unbounded_channel;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbitconvert_pdf_test_{name}_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn create_sample_pdf(path: &Path, text: &str) {
        render_text_to_pdf("Sample", text, path).unwrap();
    }

    fn create_two_page_pdf(path: &Path) {
        use printpdf::{BuiltinFont, Mm, PdfDocument};
        let (doc, p1, l1) = PdfDocument::new("TwoPages", Mm(210.0), Mm(297.0), "L1");
        let font = doc.add_builtin_font(BuiltinFont::Helvetica).unwrap();
        doc.get_page(p1)
            .get_layer(l1)
            .use_text("Page One Content", 14.0, Mm(20.0), Mm(260.0), &font);
        let (p2, l2) = doc.add_page(Mm(210.0), Mm(297.0), "L1");
        doc.get_page(p2)
            .get_layer(l2)
            .use_text("Page Two Content", 14.0, Mm(20.0), Mm(260.0), &font);
        let f = std::fs::File::create(path).unwrap();
        doc.save(&mut BufWriter::new(f)).unwrap();
    }

    #[tokio::test]
    async fn split_compress_extract_epub_and_merge_pdfs_and_images() {
        let dir = temp_workspace("all");
        let two_page = dir.join("sample.pdf");
        create_two_page_pdf(&two_page);

        let conv = PdfConverter;
        let tools = DetectedTools::default();
        let (tx, _rx) = unbounded_channel();

        // Split
        let split_outs = conv
            .convert(
                &[two_page.clone()],
                &ConvertOptions {
                    action_id: "split_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(split_outs.len(), 2);
        for p in &split_outs {
            let loaded = Document::load(p).unwrap();
            assert_eq!(loaded.get_pages().len(), 1);
        }

        // Compress
        let comp_outs = conv
            .convert(
                &[two_page.clone()],
                &ConvertOptions {
                    action_id: "compress_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(comp_outs[0].exists());
        assert_eq!(Document::load(&comp_outs[0]).unwrap().get_pages().len(), 2);

        // Extract TXT
        let txt_outs = conv
            .convert(
                &[two_page.clone()],
                &ConvertOptions {
                    action_id: "pdf_to_txt".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let txt = std::fs::read_to_string(&txt_outs[0]).unwrap();
        assert!(txt.contains("Page One Content"));
        assert!(txt.contains("Page Two Content"));

        // PDF -> EPUB
        let epub_outs = conv
            .convert(
                &[two_page.clone()],
                &ConvertOptions {
                    action_id: "pdf_to_epub".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(epub_outs[0].extension().unwrap(), "epub");
        assert!(std::fs::metadata(&epub_outs[0]).unwrap().len() > 200);

        // Merge PDF + PNG image into 1 PDF
        let png_path = dir.join("tile.png");
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 140, 220, 255]));
        img.save(&png_path).unwrap();

        let single_pdf = dir.join("extra.pdf");
        create_sample_pdf(&single_pdf, "Extra page");

        let merged_outs = conv
            .convert(
                &[two_page.clone(), png_path, single_pdf],
                &ConvertOptions {
                    action_id: "merge_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let merged_doc = Document::load(&merged_outs[0]).unwrap();
        assert_eq!(merged_doc.get_pages().len(), 4);

        // WinRT PDF -> PNG (Windows)
        #[cfg(windows)]
        {
            let png_outs = conv
                .convert(
                    &[two_page],
                    &ConvertOptions {
                        action_id: "pdf_to_png".into(),
                        ..Default::default()
                    },
                    &tools,
                    tx,
                )
                .await
                .unwrap();
            assert_eq!(png_outs.len(), 2);
            for p in &png_outs {
                let bytes = std::fs::read(p).unwrap();
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn actions_for_filters_single_image_vs_multi_selection() {
        let conv = PdfConverter;
        let tools = DetectedTools::default();

        let single_png = vec![PathBuf::from("photo.png")];
        assert!(conv.actions_for(&single_png, &tools).is_empty());

        let two_pngs = vec![PathBuf::from("a.png"), PathBuf::from("b.png")];
        let actions = conv.actions_for(&two_pngs, &tools);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].id, "merge_pdf");
    }
}
