use async_trait::async_trait;
use image::codecs::avif::AvifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, GenericImageView, ImageEncoder, ImageFormat, RgbImage, RgbaImage};
use printpdf::{ColorBits, ColorSpace, Image, ImageTransform, ImageXObject, Mm, PdfDocument, Px};
use resvg::tiny_skia;
use resvg::usvg;
use serde_json::json;
use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction, SubAction,
};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct ImageConverter;

fn normalize_ext(ext: &str) -> String {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_string(),
        "tif" => "tiff".to_string(),
        "heif" => "heic".to_string(),
        other => other.to_string(),
    }
}

fn path_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(normalize_ext)
        .unwrap_or_default()
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn make_progress(
    job_id: &str,
    file_index: usize,
    total_files: usize,
    source: &Path,
    output: Option<&Path>,
    action_label: &str,
    input_size_bytes: u64,
    output_size_bytes: u64,
    percent: f32,
    status: ProgressStatus,
    message: Option<String>,
    elapsed_ms: u64,
) -> ProgressUpdate {
    ProgressUpdate {
        job_id: job_id.to_string(),
        file_index,
        total_files,
        source_path: source.to_string_lossy().to_string(),
        output_path: output.map(|p| p.to_string_lossy().to_string()),
        action_label: action_label.to_string(),
        input_size_bytes,
        output_size_bytes,
        percent,
        status,
        message,
        elapsed_ms,
    }
}

#[cfg(target_os = "windows")]
fn has_windows_heif_wic() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        use windows::Win32::Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatHeif, IWICImagingFactory,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };

        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let did_init = hr.is_ok();
            let ok = CoCreateInstance::<_, IWICImagingFactory>(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .and_then(|factory| factory.CreateDecoder(&GUID_ContainerFormatHeif, std::ptr::null()))
            .is_ok();
            if did_init {
                CoUninitialize();
            }
            ok
        }
    })
}

#[cfg(not(target_os = "windows"))]
fn has_windows_heif_wic() -> bool {
    false
}

fn primary_format_action(
    id: &str,
    label: &str,
    icon: &str,
    target_ext: &str,
    requires_tool: Option<String>,
    available: bool,
    hint: Option<String>,
    sub_actions: Vec<SubAction>,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: Some(target_ext.to_string()),
        category: FileCategory::Image,
        converter_id: "image".to_string(),
        is_primary: true,
        requires_tool,
        available,
        hint,
        sub_actions,
    }
}

fn sub_action(
    id: &str,
    label: &str,
    target_ext: Option<&str>,
    options: Option<serde_json::Value>,
    requires_tool: Option<String>,
    available: bool,
    hint: Option<String>,
) -> SubAction {
    SubAction {
        id: id.to_string(),
        label: label.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        options,
        requires_tool,
        available,
        hint,
    }
}

#[async_trait]
impl Converter for ImageConverter {
    fn id(&self) -> &'static str {
        "image"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Image
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &[
            "png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "tif", "ico", "avif", "svg",
            "heic", "heif", "tga",
        ]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let single_ext = if paths.len() == 1 {
            Some(path_ext(&paths[0]))
        } else {
            None
        };

        let is_all_svg = !paths.is_empty() && paths.iter().all(|p| path_ext(p) == "svg");
        let has_heic = paths.iter().any(|p| path_ext(p) == "heic");

        if is_all_svg {
            return vec![
                primary_format_action(
                    "to_png",
                    "PNG",
                    "image",
                    "png",
                    None,
                    true,
                    None,
                    vec![
                        sub_action(
                            "svg_png_1024",
                            "1024px PNG",
                            Some("png"),
                            Some(json!({ "width": 1024, "height": 1024 })),
                            None,
                            true,
                            None,
                        ),
                        sub_action(
                            "svg_png_512",
                            "512px PNG",
                            Some("png"),
                            Some(json!({ "width": 512, "height": 512 })),
                            None,
                            true,
                            None,
                        ),
                        sub_action(
                            "svg_png_256",
                            "256px PNG",
                            Some("png"),
                            Some(json!({ "width": 256, "height": 256 })),
                            None,
                            true,
                            None,
                        ),
                    ],
                ),
                primary_format_action(
                    "to_ico",
                    "ICO",
                    "sparkles",
                    "ico",
                    None,
                    true,
                    Some("16/32/48/256 çoklu boyutlu ikon".into()),
                    Vec::new(),
                ),
                primary_format_action("to_jpg", "JPG", "image", "jpg", None, true, None, Vec::new()),
                primary_format_action("to_webp", "WebP", "image", "webp", None, true, None, Vec::new()),
                primary_format_action("to_avif", "AVIF", "zap", "avif", None, true, None, Vec::new()),
                primary_format_action(
                    "image_to_pdf",
                    "PDF'e Çevir",
                    "file-text",
                    "pdf",
                    None,
                    true,
                    None,
                    Vec::new(),
                ),
                RadialAction {
                    id: "other_formats".to_string(),
                    label: "Diğer Formatlar".to_string(),
                    icon: "layers".to_string(),
                    target_ext: None,
                    category: FileCategory::Image,
                    converter_id: "image".to_string(),
                    is_primary: false,
                    requires_tool: None,
                    available: true,
                    hint: None,
                    sub_actions: vec![
                        sub_action("to_bmp", "BMP", Some("bmp"), None, None, true, None),
                        sub_action("to_tiff", "TIFF", Some("tiff"), None, None, true, None),
                        sub_action("to_tga", "TGA", Some("tga"), None, None, true, None),
                    ],
                },
            ];
        }

        let (req_tool, available, hint) = if has_heic {
            if tools.ffmpeg.installed {
                (Some("ffmpeg".to_string()), true, None)
            } else if has_windows_heif_wic() {
                (
                    None,
                    true,
                    Some("Windows WIC HEIF çözücüsü kullanılacak".to_string()),
                )
            } else {
                (
                    Some("ffmpeg".to_string()),
                    false,
                    tools.ffmpeg.install_hint.clone().or_else(|| {
                        Some("HEIC için FFmpeg veya Windows HEIF Uzantısı gerekir".to_string())
                    }),
                )
            }
        } else {
            (None, true, None)
        };

        let mut actions = Vec::new();
        let primaries = [
            ("to_png", "PNG", "image", "png"),
            ("to_jpg", "JPG", "image", "jpg"),
            ("to_webp", "WebP", "image", "webp"),
            ("to_ico", "ICO", "sparkles", "ico"),
            ("to_avif", "AVIF", "zap", "avif"),
        ];

        for (id, label, icon, ext) in primaries {
            if single_ext.as_deref() == Some(ext) {
                continue;
            }
            actions.push(primary_format_action(
                id,
                label,
                icon,
                ext,
                req_tool.clone(),
                available,
                hint.clone(),
                Vec::new(),
            ));
        }

        if !has_heic {
            actions.push(RadialAction {
                id: "compress".to_string(),
                label: "Sıkıştır".to_string(),
                icon: "minimize-2".to_string(),
                target_ext: None,
                category: FileCategory::Image,
                converter_id: "image".to_string(),
                is_primary: true,
                requires_tool: req_tool.clone(),
                available,
                hint: hint.clone(),
                sub_actions: vec![
                    sub_action(
                        "compress_balanced",
                        "Dengeli (%75)",
                        None,
                        Some(json!({ "quality": 75 })),
                        req_tool.clone(),
                        available,
                        hint.clone(),
                    ),
                    sub_action(
                        "compress_high",
                        "Maksimum (%55)",
                        None,
                        Some(json!({ "quality": 55 })),
                        req_tool.clone(),
                        available,
                        hint.clone(),
                    ),
                ],
            });
        }

        actions.push(primary_format_action(
            "image_to_pdf",
            "PDF'e Çevir",
            "file-text",
            "pdf",
            req_tool.clone(),
            available,
            hint.clone(),
            Vec::new(),
        ));

        let mut other_subs = Vec::new();
        for (id, label, ext) in [
            ("to_bmp", "BMP", "bmp"),
            ("to_tiff", "TIFF", "tiff"),
            ("to_tga", "TGA", "tga"),
            ("to_gif", "GIF", "gif"),
        ] {
            if single_ext.as_deref() != Some(ext) {
                other_subs.push(sub_action(
                    id,
                    label,
                    Some(ext),
                    None,
                    req_tool.clone(),
                    available,
                    hint.clone(),
                ));
            }
        }

        if !other_subs.is_empty() {
            actions.push(RadialAction {
                id: "other_formats".to_string(),
                label: "Diğer Formatlar".to_string(),
                icon: "layers".to_string(),
                target_ext: None,
                category: FileCategory::Image,
                converter_id: "image".to_string(),
                is_primary: false,
                requires_tool: req_tool.clone(),
                available,
                hint: hint.clone(),
                sub_actions: other_subs,
            });
        }

        actions.push(RadialAction {
            id: "resize_scale".to_string(),
            label: "Boyut / Kalite".to_string(),
            icon: "scaling".to_string(),
            target_ext: None,
            category: FileCategory::Image,
            converter_id: "image".to_string(),
            is_primary: false,
            requires_tool: req_tool.clone(),
            available,
            hint: hint.clone(),
            sub_actions: vec![
                sub_action(
                    "resize_50",
                    "Ölçek %50",
                    None,
                    Some(json!({ "scale": 0.5 })),
                    req_tool.clone(),
                    available,
                    hint.clone(),
                ),
                sub_action(
                    "resize_75",
                    "Ölçek %75",
                    None,
                    Some(json!({ "scale": 0.75 })),
                    req_tool.clone(),
                    available,
                    hint.clone(),
                ),
                sub_action(
                    "resize_1080p",
                    "Maks 1080p",
                    None,
                    Some(json!({ "width": 1920, "height": 1080 })),
                    req_tool.clone(),
                    available,
                    hint.clone(),
                ),
                sub_action(
                    "resize_720p",
                    "Maks 720p",
                    None,
                    Some(json!({ "width": 1280, "height": 720 })),
                    req_tool,
                    available,
                    hint,
                ),
            ],
        });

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
            return Err(ConvertError::InvalidInput("No input image files provided".into()));
        }

        let inputs_owned = inputs.to_vec();
        let options_owned = options.clone();
        let tools_owned = tools.clone();

        tokio::task::spawn_blocking(move || {
            convert_batch(&inputs_owned, &options_owned, &tools_owned, &progress)
        })
        .await
        .map_err(|e| ConvertError::Internal(format!("Image task join error: {e}")))?
    }
}

fn convert_batch(
    inputs: &[PathBuf],
    options: &ConvertOptions,
    tools: &DetectedTools,
    progress: &ProgressSender,
) -> Result<Vec<PathBuf>, ConvertError> {
    let job_id = uuid::Uuid::new_v4().to_string();
    let total_files = inputs.len();
    let started = Instant::now();
    let action_label = resolve_action_label(options);
    let mut outputs = Vec::with_capacity(total_files);

    for (idx, input) in inputs.iter().enumerate() {
        let in_size = file_size(input);
        let base_pct = (idx as f32 / total_files as f32) * 100.0;
        emit_progress(
            progress,
            make_progress(
                &job_id,
                idx,
                total_files,
                input,
                None,
                &action_label,
                in_size,
                0,
                base_pct,
                ProgressStatus::Running,
                Some("Görsel işleniyor...".into()),
                started.elapsed().as_millis() as u64,
            ),
        );

        match convert_single(input, options, tools) {
            Ok(out_path) => {
                let out_size = file_size(&out_path);
                let done_pct = ((idx + 1) as f32 / total_files as f32) * 100.0;
                emit_progress(
                    progress,
                    make_progress(
                        &job_id,
                        idx,
                        total_files,
                        input,
                        Some(&out_path),
                        &action_label,
                        in_size,
                        out_size,
                        done_pct,
                        if idx + 1 == total_files {
                            ProgressStatus::Completed
                        } else {
                            ProgressStatus::Running
                        },
                        Some("Tamamlandı".into()),
                        started.elapsed().as_millis() as u64,
                    ),
                );
                outputs.push(out_path);
            }
            Err(err) => {
                emit_progress(
                    progress,
                    make_progress(
                        &job_id,
                        idx,
                        total_files,
                        input,
                        None,
                        &action_label,
                        in_size,
                        0,
                        base_pct,
                        ProgressStatus::Failed,
                        Some(err.to_string()),
                        started.elapsed().as_millis() as u64,
                    ),
                );
                return Err(err);
            }
        }
    }

    Ok(outputs)
}

fn resolve_action_label(options: &ConvertOptions) -> String {
    if let Some(ext) = &options.target_ext {
        return format!("→ {}", ext.to_ascii_uppercase());
    }
    match options.action_id.as_str() {
        "compress" | "compress_balanced" => "Sıkıştır (%75)".into(),
        "compress_high" => "Sıkıştır (%55)".into(),
        "resize_50" => "Ölçek %50".into(),
        "resize_75" => "Ölçek %75".into(),
        "resize_1080p" => "Maks 1080p".into(),
        "resize_720p" => "Maks 720p".into(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, Copy)]
struct ResolvedParams {
    quality: u8,
    scale: Option<f32>,
    max_width: Option<u32>,
    max_height: Option<u32>,
    is_compress: bool,
}

fn resolve_params(options: &ConvertOptions) -> ResolvedParams {
    let extra = options.extra.as_ref();
    let extra_quality = extra
        .and_then(|v| v.get("quality"))
        .and_then(|v| v.as_u64())
        .map(|q| q.clamp(1, 100) as u8);
    let extra_scale = extra
        .and_then(|v| v.get("scale"))
        .and_then(|v| v.as_f64())
        .map(|s| s as f32);
    let extra_w = extra
        .and_then(|v| v.get("width"))
        .and_then(|v| v.as_u64())
        .map(|w| w as u32);
    let extra_h = extra
        .and_then(|v| v.get("height"))
        .and_then(|v| v.as_u64())
        .map(|h| h as u32);

    let mut is_compress = matches!(
        options.action_id.as_str(),
        "compress" | "compress_balanced" | "compress_high"
    );
    let mut quality = options.quality.or(extra_quality).unwrap_or(88);
    let mut scale = options.scale.or(extra_scale);
    let mut max_width = options.width.or(extra_w);
    let mut max_height = options.height.or(extra_h);

    match options.action_id.as_str() {
        "compress" | "compress_balanced" => {
            is_compress = true;
            if options.quality.is_none() && extra_quality.is_none() {
                quality = 75;
            }
        }
        "compress_high" => {
            is_compress = true;
            if options.quality.is_none() && extra_quality.is_none() {
                quality = 55;
            }
        }
        "resize_50" => scale = scale.or(Some(0.5)),
        "resize_75" => scale = scale.or(Some(0.75)),
        "resize_1080p" => {
            max_width = max_width.or(Some(1920));
            max_height = max_height.or(Some(1080));
        }
        "resize_720p" => {
            max_width = max_width.or(Some(1280));
            max_height = max_height.or(Some(720));
        }
        "svg_png_1024" => {
            max_width = max_width.or(Some(1024));
            max_height = max_height.or(Some(1024));
        }
        "svg_png_512" => {
            max_width = max_width.or(Some(512));
            max_height = max_height.or(Some(512));
        }
        "svg_png_256" => {
            max_width = max_width.or(Some(256));
            max_height = max_height.or(Some(256));
        }
        _ => {}
    }

    ResolvedParams {
        quality: quality.clamp(1, 100),
        scale,
        max_width,
        max_height,
        is_compress,
    }
}

fn resolve_target_ext(input_ext: &str, options: &ConvertOptions) -> Result<String, ConvertError> {
    if let Some(ext) = &options.target_ext {
        return Ok(normalize_ext(ext));
    }
    let inferred = match options.action_id.as_str() {
        "to_png" | "svg_png_1024" | "svg_png_512" | "svg_png_256" => "png",
        "to_jpg" | "to_jpeg" => "jpg",
        "to_webp" => "webp",
        "to_ico" => "ico",
        "to_avif" => "avif",
        "to_bmp" => "bmp",
        "to_tiff" | "to_tif" => "tiff",
        "to_tga" => "tga",
        "to_gif" => "gif",
        "image_to_pdf" | "to_pdf" => "pdf",
        "compress" | "compress_balanced" | "compress_high" | "resize_50" | "resize_75"
        | "resize_1080p" | "resize_720p" | "resize_scale" => {
            if matches!(input_ext, "svg" | "heic" | "ico") {
                "png"
            } else {
                input_ext
            }
        }
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unknown image action '{}'",
                other
            )));
        }
    };
    Ok(normalize_ext(inferred))
}

fn convert_single(
    input: &Path,
    options: &ConvertOptions,
    tools: &DetectedTools,
) -> Result<PathBuf, ConvertError> {
    if !input.exists() {
        return Err(ConvertError::InvalidInput(format!(
            "Input file does not exist: {}",
            input.display()
        )));
    }

    let in_ext = path_ext(input);
    let out_ext = resolve_target_ext(&in_ext, options)?;
    let params = resolve_params(options);

    // For resize/compress keeping same format, ensure AutoDedup doesn't clobber source
    let out_path = resolve_output_path(input, &out_ext, options, OutputBehavior::AutoDedup)?;

    if in_ext == "svg" && out_ext == "ico" {
        let svg_bytes = std::fs::read(input)?;
        write_svg_to_ico(&svg_bytes, &out_path)?;
        return Ok(out_path);
    }

    let mut img = if in_ext == "svg" {
        let svg_bytes = std::fs::read(input)?;
        let target_side = params
            .max_width
            .or(params.max_height)
            .unwrap_or(1024);
        render_svg_to_image(&svg_bytes, target_side)?
    } else if in_ext == "heic" {
        decode_heic(input, tools)?
    } else if in_ext == "tga" {
        let bytes = std::fs::read(input)?;
        decode_tga(&bytes)?
    } else if in_ext == "ico" {
        decode_ico(input)?
    } else {
        image::ImageReader::open(input)?
            .with_guessed_format()?
            .decode()
            .map_err(|e| ConvertError::ConversionFailed(format!("Failed to decode image: {e}")))?
    };

    if in_ext != "svg" {
        img = apply_resize(img, params);
    } else if let Some(scale) = params.scale {
        if (scale - 1.0).abs() > f32::EPSILON && scale > 0.0 {
            let (w, h) = img.dimensions();
            let nw = ((w as f32) * scale).round().max(1.0) as u32;
            let nh = ((h as f32) * scale).round().max(1.0) as u32;
            img = img.resize_exact(nw, nh, FilterType::Lanczos3);
        }
    }

    encode_output(&img, &out_ext, &out_path, params)?;
    Ok(out_path)
}

fn apply_resize(img: DynamicImage, params: ResolvedParams) -> DynamicImage {
    let (w, h) = img.dimensions();
    if let Some(scale) = params.scale {
        if scale > 0.0 && (scale - 1.0).abs() > f32::EPSILON {
            let nw = ((w as f32) * scale).round().max(1.0) as u32;
            let nh = ((h as f32) * scale).round().max(1.0) as u32;
            return img.resize_exact(nw, nh, FilterType::Lanczos3);
        }
    }
    if let (Some(mw), Some(mh)) = (params.max_width, params.max_height) {
        if w > mw || h > mh {
            return img.resize(mw, mh, FilterType::Lanczos3);
        }
    } else if let Some(mw) = params.max_width {
        if w > mw {
            return img.resize(mw, u32::MAX, FilterType::Lanczos3);
        }
    } else if let Some(mh) = params.max_height {
        if h > mh {
            return img.resize(u32::MAX, mh, FilterType::Lanczos3);
        }
    }
    img
}

fn render_svg_tree(svg_bytes: &[u8]) -> Result<usvg::Tree, ConvertError> {
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    usvg::Tree::from_data(svg_bytes, &opt)
        .map_err(|e| ConvertError::ConversionFailed(format!("Invalid SVG: {e}")))
}

fn pixmap_to_dynamic_image(pixmap: tiny_skia::Pixmap) -> Result<DynamicImage, ConvertError> {
    let w = pixmap.width();
    let h = pixmap.height();
    let mut raw = pixmap.take();
    // Unpremultiply alpha from tiny-skia premultiplied RGBA
    for chunk in raw.chunks_exact_mut(4) {
        let a = chunk[3] as u32;
        if a > 0 && a < 255 {
            chunk[0] = ((chunk[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            chunk[1] = ((chunk[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            chunk[2] = ((chunk[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    let rgba = RgbaImage::from_raw(w, h, raw)
        .ok_or_else(|| ConvertError::Internal("Failed to construct RGBA buffer from SVG".into()))?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

fn render_svg_to_image(svg_bytes: &[u8], max_side: u32) -> Result<DynamicImage, ConvertError> {
    let tree = render_svg_tree(svg_bytes)?;
    let size = tree.size();
    let src_w = size.width().max(1.0);
    let src_h = size.height().max(1.0);
    let scale = (max_side as f32) / src_w.max(src_h);
    let out_w = (src_w * scale).round().max(1.0) as u32;
    let out_h = (src_h * scale).round().max(1.0) as u32;

    let mut pixmap = tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or_else(|| ConvertError::Internal("Failed to allocate tiny-skia Pixmap".into()))?;
    let transform = tiny_skia::Transform::from_scale(out_w as f32 / src_w, out_h as f32 / src_h);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap_to_dynamic_image(pixmap)
}

fn write_svg_to_ico(svg_bytes: &[u8], out_path: &Path) -> Result<(), ConvertError> {
    let tree = render_svg_tree(svg_bytes)?;
    let size = tree.size();
    let src_w = size.width().max(1.0);
    let src_h = size.height().max(1.0);

    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for dim in [16u32, 32, 48, 256] {
        let mut pixmap = tiny_skia::Pixmap::new(dim, dim)
            .ok_or_else(|| ConvertError::Internal("Failed to allocate ICO pixmap".into()))?;
        let scale = (dim as f32) / src_w.max(src_h);
        let draw_w = src_w * scale;
        let draw_h = src_h * scale;
        let tx = (dim as f32 - draw_w) * 0.5;
        let ty = (dim as f32 - draw_h) * 0.5;
        let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        let img = pixmap_to_dynamic_image(pixmap)?;
        let rgba = img.to_rgba8();
        let icon_img = ico::IconImage::from_rgba_data(dim, dim, rgba.into_raw());
        let entry = ico::IconDirEntry::encode(&icon_img)
            .map_err(|e| ConvertError::ConversionFailed(format!("ICO encode error: {e}")))?;
        icon_dir.add_entry(entry);
    }

    let file = File::create(out_path)?;
    icon_dir
        .write(BufWriter::new(file))
        .map_err(|e| ConvertError::ConversionFailed(format!("ICO write error: {e}")))?;
    Ok(())
}

fn decode_ico(input: &Path) -> Result<DynamicImage, ConvertError> {
    let file = File::open(input)?;
    let icon_dir = ico::IconDir::read(BufReader::new(file))
        .map_err(|e| ConvertError::ConversionFailed(format!("ICO decode error: {e}")))?;
    let best = icon_dir
        .entries()
        .iter()
        .max_by_key(|e| (e.width(), e.height(), e.bits_per_pixel()))
        .ok_or_else(|| ConvertError::InvalidInput("Empty ICO file".into()))?;
    let decoded = best
        .decode()
        .map_err(|e| ConvertError::ConversionFailed(format!("ICO entry decode error: {e}")))?;
    let w = decoded.width();
    let h = decoded.height();
    let rgba = RgbaImage::from_raw(w, h, decoded.rgba_data().to_vec())
        .ok_or_else(|| ConvertError::Internal("Invalid ICO RGBA buffer".into()))?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

fn decode_heic(input: &Path, tools: &DetectedTools) -> Result<DynamicImage, ConvertError> {
    let ffmpeg_exe = if tools.ffmpeg.installed {
        tools.ffmpeg.path.clone().unwrap_or_else(|| "ffmpeg".into())
    } else {
        "ffmpeg".into()
    };

    let mut cmd = Command::new(&ffmpeg_exe);
    cmd.args([
        "-v",
        "error",
        "-y",
        "-i",
        &input.to_string_lossy(),
        "-frames:v",
        "1",
        "-f",
        "image2pipe",
        "-vcodec",
        "png",
        "-",
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(output) = cmd.output() {
        if output.status.success() && !output.stdout.is_empty() {
            return image::load_from_memory_with_format(&output.stdout, ImageFormat::Png)
                .map_err(|e| {
                    ConvertError::ConversionFailed(format!(
                        "Failed to parse FFmpeg PNG output for HEIC: {e}"
                    ))
                });
        }
    }

    #[cfg(target_os = "windows")]
    if let Ok(img) = decode_heic_via_wic(input) {
        return Ok(img);
    }

    Err(ConvertError::MissingTool(
        "HEIC/HEIF çözmek için FFmpeg veya Windows HEIF Uzantısı gerekiyor".into(),
    ))
}

#[cfg(target_os = "windows")]
fn decode_heic_via_wic(input: &Path) -> Result<DynamicImage, ConvertError> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Shell::SHCreateMemStream;

    let bytes = std::fs::read(input)?;
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_init = hr.is_ok();

        let res = (|| -> Result<DynamicImage, ConvertError> {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ConvertError::ConversionFailed(format!("WIC factory: {e}")))?;
            let stream = SHCreateMemStream(Some(&bytes)).ok_or_else(|| {
                ConvertError::Io("WIC memory stream allocation failed".into())
            })?;

            let decoder = factory
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC decoder: {e}")))?;
            let frame = decoder
                .GetFrame(0)
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC frame: {e}")))?;

            let mut w = 0u32;
            let mut h = 0u32;
            frame
                .GetSize(&mut w, &mut h)
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC size: {e}")))?;

            let converter = factory
                .CreateFormatConverter()
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC converter: {e}")))?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC format init: {e}")))?;

            let stride = w * 4;
            let mut buf = vec![0u8; (stride * h) as usize];
            converter
                .CopyPixels(std::ptr::null(), stride, &mut buf)
                .map_err(|e| ConvertError::ConversionFailed(format!("WIC CopyPixels: {e}")))?;

            let rgba = RgbaImage::from_raw(w, h, buf)
                .ok_or_else(|| ConvertError::Internal("WIC RGBA buffer invalid".into()))?;
            Ok(DynamicImage::ImageRgba8(rgba))
        })();

        if did_init {
            CoUninitialize();
        }
        res
    }
}

fn flatten_onto_white(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as f32 / 255.0;
        let inv = 1.0 - a;
        let r = (px[0] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let g = (px[1] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        let b = (px[2] as f32 * a + 255.0 * inv).round().clamp(0.0, 255.0) as u8;
        rgb.put_pixel(x, y, image::Rgb([r, g, b]));
    }
    rgb
}

fn encode_output(
    img: &DynamicImage,
    out_ext: &str,
    out_path: &Path,
    params: ResolvedParams,
) -> Result<(), ConvertError> {
    match out_ext {
        "png" => {
            let file = File::create(out_path)?;
            let writer = BufWriter::new(file);
            let compression = if params.is_compress {
                CompressionType::Best
            } else {
                CompressionType::Default
            };
            let encoder =
                PngEncoder::new_with_quality(writer, compression, PngFilterType::Adaptive);
            let rgba = img.to_rgba8();
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| ConvertError::ConversionFailed(format!("PNG encode error: {e}")))?;
        }
        "jpg" | "jpeg" => {
            let rgb = flatten_onto_white(img);
            let file = File::create(out_path)?;
            let mut writer = BufWriter::new(file);
            let encoder = JpegEncoder::new_with_quality(&mut writer, params.quality);
            encoder
                .write_image(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .map_err(|e| ConvertError::ConversionFailed(format!("JPEG encode error: {e}")))?;
            writer.flush()?;
        }
        "webp" => {
            let rgba = img.to_rgba8();
            let file = File::create(out_path)?;
            let writer = BufWriter::new(file);
            let encoder = WebPEncoder::new_lossless(writer);
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| ConvertError::ConversionFailed(format!("WebP encode error: {e}")))?;
        }
        "avif" => {
            let rgba = img.to_rgba8();
            let file = File::create(out_path)?;
            let writer = BufWriter::new(file);
            let encoder = AvifEncoder::new_with_speed_quality(writer, 6, params.quality);
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| ConvertError::ConversionFailed(format!("AVIF encode error: {e}")))?;
        }
        "ico" => {
            let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
            for dim in [16u32, 32, 48, 256] {
                let resized = img.resize_exact(dim, dim, FilterType::Lanczos3).to_rgba8();
                let icon_img = ico::IconImage::from_rgba_data(dim, dim, resized.into_raw());
                let entry = ico::IconDirEntry::encode(&icon_img)
                    .map_err(|e| ConvertError::ConversionFailed(format!("ICO encode error: {e}")))?;
                icon_dir.add_entry(entry);
            }
            let file = File::create(out_path)?;
            icon_dir
                .write(BufWriter::new(file))
                .map_err(|e| ConvertError::ConversionFailed(format!("ICO write error: {e}")))?;
        }
        "bmp" => {
            img.save_with_format(out_path, ImageFormat::Bmp)
                .map_err(|e| ConvertError::ConversionFailed(format!("BMP encode error: {e}")))?;
        }
        "tiff" | "tif" => {
            img.save_with_format(out_path, ImageFormat::Tiff)
                .map_err(|e| ConvertError::ConversionFailed(format!("TIFF encode error: {e}")))?;
        }
        "gif" => {
            img.save_with_format(out_path, ImageFormat::Gif)
                .map_err(|e| ConvertError::ConversionFailed(format!("GIF encode error: {e}")))?;
        }
        "tga" => {
            let file = File::create(out_path)?;
            let mut writer = BufWriter::new(file);
            encode_tga(img, &mut writer)?;
            writer.flush()?;
        }
        "pdf" => {
            write_image_to_pdf(img, out_path)?;
        }
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unsupported output image format: {other}"
            )));
        }
    }
    Ok(())
}

fn write_image_to_pdf(img: &DynamicImage, out_path: &Path) -> Result<(), ConvertError> {
    let rgb = flatten_onto_white(img);
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return Err(ConvertError::InvalidInput("Image has zero dimensions".into()));
    }

    // Fit onto A4 portrait or landscape based on image aspect ratio, with 10mm margin
    let (page_w_mm, page_h_mm) = if w >= h {
        (297.0_f32, 210.0_f32)
    } else {
        (210.0_f32, 297.0_f32)
    };
    let margin = 10.0_f32;
    let avail_w = page_w_mm - 2.0 * margin;
    let avail_h = page_h_mm - 2.0 * margin;

    // Reference DPI = 300 -> base mm at scale=1.0 is px * 25.4 / 300.0
    let dpi = 300.0_f32;
    let base_w_mm = (w as f32) * 25.4 / dpi;
    let base_h_mm = (h as f32) * 25.4 / dpi;
    let scale = (avail_w / base_w_mm).min(avail_h / base_h_mm);
    let drawn_w_mm = base_w_mm * scale;
    let drawn_h_mm = base_h_mm * scale;
    let tx = (page_w_mm - drawn_w_mm) * 0.5;
    let ty = (page_h_mm - drawn_h_mm) * 0.5;

    let title = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("OrbitConvert Image");

    let (doc, page1, layer1) = PdfDocument::new(title, Mm(page_w_mm), Mm(page_h_mm), "Image");
    let current_layer = doc.get_page(page1).get_layer(layer1);

    let xobj = ImageXObject {
        width: Px(w as usize),
        height: Px(h as usize),
        color_space: ColorSpace::Rgb,
        bits_per_component: ColorBits::Bit8,
        interpolate: true,
        image_data: rgb.into_raw(),
        image_filter: None,
        smask: None,
        clipping_bbox: None,
    };

    let pdf_img = Image::from(xobj);
    pdf_img.add_to_layer(
        current_layer,
        ImageTransform {
            translate_x: Some(Mm(tx)),
            translate_y: Some(Mm(ty)),
            rotate: None,
            scale_x: Some(scale),
            scale_y: Some(scale),
            dpi: Some(dpi),
        },
    );

    let file = File::create(out_path)?;
    doc.save(&mut BufWriter::new(file))
        .map_err(|e| ConvertError::ConversionFailed(format!("PDF save error: {e}")))?;
    Ok(())
}

/// Pure-Rust TGA (Truevision Type 2 uncompressed 32-bit BGRA, top-left origin) encoder
fn encode_tga<W: Write>(img: &DynamicImage, writer: &mut W) -> Result<(), ConvertError> {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err(ConvertError::InvalidInput(
            "Image exceeds TGA 65535x65535 dimension limit".into(),
        ));
    }

    let mut header = [0u8; 18];
    header[2] = 2; // Uncompressed true-color
    header[12..14].copy_from_slice(&(w as u16).to_le_bytes());
    header[14..16].copy_from_slice(&(h as u16).to_le_bytes());
    header[16] = 32; // 32-bit BGRA
    header[17] = 0x28; // top-left origin + 8 alpha bits
    writer.write_all(&header)?;

    let mut row = Vec::with_capacity((w * 4) as usize);
    for y in 0..h {
        row.clear();
        for x in 0..w {
            let p = rgba.get_pixel(x, y);
            row.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        writer.write_all(&row)?;
    }
    Ok(())
}

/// Pure-Rust TGA decoder supporting uncompressed (Type 2) and RLE (Type 10) 24/32-bit images
fn decode_tga(bytes: &[u8]) -> Result<DynamicImage, ConvertError> {
    if bytes.len() < 18 {
        return Err(ConvertError::InvalidInput("Truncated TGA header".into()));
    }
    let id_len = bytes[0] as usize;
    let color_map_type = bytes[1];
    let image_type = bytes[2];
    if color_map_type != 0 {
        return Err(ConvertError::UnsupportedFormat(
            "Color-mapped TGA files are not supported".into(),
        ));
    }
    if image_type != 2 && image_type != 10 {
        return Err(ConvertError::UnsupportedFormat(format!(
            "Unsupported TGA image type: {image_type}"
        )));
    }

    let w = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let h = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
    let bpp = bytes[16];
    let descriptor = bytes[17];
    let top_to_bottom = (descriptor & 0x20) != 0;

    let bytes_per_pixel = match bpp {
        24 => 3usize,
        32 => 4usize,
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unsupported TGA bit depth: {other}"
            )));
        }
    };

    let data_offset = 18 + id_len;
    if data_offset > bytes.len() {
        return Err(ConvertError::InvalidInput("Invalid TGA ID length".into()));
    }

    let pixel_count = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| ConvertError::InvalidInput("TGA dimensions overflow".into()))?;
    let mut rgba_pixels = vec![0u8; pixel_count * 4];
    let mut cursor = Cursor::new(&bytes[data_offset..]);

    let read_pixel = |cur: &mut Cursor<&[u8]>, bpp_bytes: usize| -> Result<[u8; 4], ConvertError> {
        let mut buf = [0u8; 4];
        cur.read_exact(&mut buf[..bpp_bytes])
            .map_err(|_| ConvertError::InvalidInput("Unexpected EOF in TGA pixel data".into()))?;
        Ok([
            buf[2],
            buf[1],
            buf[0],
            if bpp_bytes == 4 { buf[3] } else { 255 },
        ])
    };

    let mut idx = 0usize;
    if image_type == 2 {
        while idx < pixel_count {
            let px = read_pixel(&mut cursor, bytes_per_pixel)?;
            rgba_pixels[idx * 4..idx * 4 + 4].copy_from_slice(&px);
            idx += 1;
        }
    } else {
        while idx < pixel_count {
            let mut packet_hdr = [0u8; 1];
            cursor
                .read_exact(&mut packet_hdr)
                .map_err(|_| ConvertError::InvalidInput("Unexpected EOF in RLE TGA".into()))?;
            let count = ((packet_hdr[0] & 0x7F) as usize) + 1;
            if (packet_hdr[0] & 0x80) != 0 {
                let px = read_pixel(&mut cursor, bytes_per_pixel)?;
                for _ in 0..count {
                    if idx >= pixel_count {
                        break;
                    }
                    rgba_pixels[idx * 4..idx * 4 + 4].copy_from_slice(&px);
                    idx += 1;
                }
            } else {
                for _ in 0..count {
                    if idx >= pixel_count {
                        break;
                    }
                    let px = read_pixel(&mut cursor, bytes_per_pixel)?;
                    rgba_pixels[idx * 4..idx * 4 + 4].copy_from_slice(&px);
                    idx += 1;
                }
            }
        }
    }

    if !top_to_bottom && h > 1 {
        let row_bytes = (w as usize) * 4;
        for y in 0..(h as usize / 2) {
            let top_start = y * row_bytes;
            let bot_start = ((h as usize - 1) - y) * row_bytes;
            let (head, tail) = rgba_pixels.split_at_mut(bot_start);
            head[top_start..top_start + row_bytes].swap_with_slice(&mut tail[..row_bytes]);
        }
    }

    let img = RgbaImage::from_raw(w, h, rgba_pixels)
        .ok_or_else(|| ConvertError::Internal("Failed to build RGBA image from TGA".into()))?;
    Ok(DynamicImage::ImageRgba8(img))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbit_conv_img_{}_{}",
            name,
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn create_sample_png(path: &Path, w: u32, h: u32) {
        let mut img = RgbaImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([
                ((x * 3) % 255) as u8,
                ((y * 5) % 255) as u8,
                180,
                220,
            ]);
        }
        img.save_with_format(path, ImageFormat::Png).unwrap();
    }

    fn create_sample_svg(path: &Path) {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
  <rect x="8" y="8" width="112" height="112" rx="20" fill="#38BDF8"/>
  <circle cx="64" cy="64" r="32" fill="#0F172A"/>
</svg>"##;
        std::fs::write(path, svg).unwrap();
    }

    #[test]
    fn actions_exclude_source_ext_and_detect_svg() {
        let conv = ImageConverter;
        let tools = DetectedTools::default();

        let png_actions = conv.actions_for(&[PathBuf::from("photo.png")], &tools);
        assert!(!png_actions.iter().any(|a| a.id == "to_png"));
        assert!(png_actions.iter().any(|a| a.id == "to_jpg"));
        assert!(png_actions.iter().any(|a| a.id == "image_to_pdf"));
        assert!(png_actions.iter().any(|a| a.id == "resize_scale"));

        let svg_actions = conv.actions_for(&[PathBuf::from("logo.svg")], &tools);
        assert!(svg_actions.iter().any(|a| a.id == "to_png"));
        assert!(svg_actions.iter().any(|a| a.id == "to_ico"));
        let png_slice = svg_actions.iter().find(|a| a.id == "to_png").unwrap();
        assert!(png_slice.sub_actions.iter().any(|s| s.id == "svg_png_512"));
    }

    #[tokio::test]
    async fn png_to_jpg_webp_ico_avif_tga_and_pdf() {
        let dir = temp_dir("raster");
        let src = dir.join("sample.png");
        create_sample_png(&src, 64, 48);

        let conv = ImageConverter;
        let tools = DetectedTools::default();

        for (action_id, target_ext, magic) in [
            ("to_jpg", "jpg", &[0xFFu8, 0xD8, 0xFF][..]),
            ("to_webp", "webp", b"RIFF"),
            ("to_ico", "ico", &[0x00u8, 0x00, 0x01, 0x00]),
            ("to_bmp", "bmp", b"BM"),
            ("image_to_pdf", "pdf", b"%PDF-"),
        ] {
            let (tx, _rx) = mpsc::unbounded_channel();
            let opts = ConvertOptions {
                action_id: action_id.into(),
                target_ext: Some(target_ext.into()),
                output_dir: Some(dir.clone()),
                ..Default::default()
            };
            let out = conv
                .convert(&[src.clone()], &opts, &tools, tx)
                .await
                .unwrap();
            assert_eq!(out.len(), 1);
            let bytes = std::fs::read(&out[0]).unwrap();
            assert!(
                bytes.starts_with(magic),
                "Expected magic {:?} for {}",
                magic,
                target_ext
            );
        }

        // AVIF check ('ftyp' at byte 4)
        let (tx, _rx) = mpsc::unbounded_channel();
        let avif_out = conv
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "to_avif".into(),
                    target_ext: Some("avif".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let avif_bytes = std::fs::read(&avif_out[0]).unwrap();
        assert_eq!(&avif_bytes[4..8], b"ftyp");

        // TGA round-trip (PNG -> TGA -> PNG)
        let (tx, _rx) = mpsc::unbounded_channel();
        let tga_out = conv
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "to_tga".into(),
                    target_ext: Some("tga".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let (tx, _rx) = mpsc::unbounded_channel();
        let roundtrip_dir = dir.join("rt");
        let png_rt = conv
            .convert(
                &[tga_out[0].clone()],
                &ConvertOptions {
                    action_id: "to_png".into(),
                    target_ext: Some("png".into()),
                    output_dir: Some(roundtrip_dir),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let decoded = image::open(&png_rt[0]).unwrap();
        assert_eq!(decoded.dimensions(), (64, 48));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn png_resize_50_percent() {
        let dir = temp_dir("resize");
        let src = dir.join("big.png");
        create_sample_png(&src, 120, 80);

        let (tx, mut rx) = mpsc::unbounded_channel();
        let out = ImageConverter
            .convert(
                &[src],
                &ConvertOptions {
                    action_id: "resize_50".into(),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &DetectedTools::default(),
                tx,
            )
            .await
            .unwrap();

        let resized = image::open(&out[0]).unwrap();
        assert_eq!(resized.dimensions(), (60, 40));

        let mut saw_completed = false;
        while let Ok(ev) = rx.try_recv() {
            if ev.status == ProgressStatus::Completed {
                saw_completed = true;
            }
        }
        assert!(saw_completed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn svg_to_png_512_and_multisize_ico() {
        let dir = temp_dir("svg");
        let src = dir.join("icon.svg");
        create_sample_svg(&src);

        let (tx, _rx) = mpsc::unbounded_channel();
        let png_out = ImageConverter
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "svg_png_512".into(),
                    target_ext: Some("png".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &DetectedTools::default(),
                tx,
            )
            .await
            .unwrap();
        let img = image::open(&png_out[0]).unwrap();
        assert_eq!(img.dimensions(), (512, 512));

        let (tx, _rx) = mpsc::unbounded_channel();
        let ico_out = ImageConverter
            .convert(
                &[src],
                &ConvertOptions {
                    action_id: "to_ico".into(),
                    target_ext: Some("ico".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &DetectedTools::default(),
                tx,
            )
            .await
            .unwrap();
        let ico_dir = ico::IconDir::read(BufReader::new(File::open(&ico_out[0]).unwrap())).unwrap();
        let sizes: Vec<u32> = ico_dir.entries().iter().map(|e| e.width()).collect();
        assert_eq!(sizes, vec![16, 32, 48, 256]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
