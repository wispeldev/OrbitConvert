use async_trait::async_trait;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction, SubAction,
};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct VideoConverter;

fn path_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.trim_start_matches('.').to_ascii_lowercase())
        .unwrap_or_default()
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

pub(crate) fn make_progress(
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

fn ffmpeg_sub(
    id: &str,
    label: &str,
    target_ext: Option<&str>,
    options: Option<serde_json::Value>,
    tools: &DetectedTools,
) -> SubAction {
    SubAction {
        id: id.to_string(),
        label: label.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        options,
        requires_tool: Some("ffmpeg".to_string()),
        available: tools.ffmpeg.installed,
        hint: if tools.ffmpeg.installed {
            None
        } else {
            tools.ffmpeg.install_hint.clone()
        },
    }
}

fn ffmpeg_action(
    id: &str,
    label: &str,
    icon: &str,
    target_ext: Option<&str>,
    is_primary: bool,
    tools: &DetectedTools,
    sub_actions: Vec<SubAction>,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        category: FileCategory::Video,
        converter_id: "video".to_string(),
        is_primary,
        requires_tool: Some("ffmpeg".to_string()),
        available: tools.ffmpeg.installed,
        hint: if tools.ffmpeg.installed {
            None
        } else {
            tools.ffmpeg.install_hint.clone()
        },
        sub_actions,
    }
}

#[async_trait]
impl Converter for VideoConverter {
    fn id(&self) -> &'static str {
        "video"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Video
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &["mp4", "mkv", "mov", "avi", "webm", "flv", "wmv", "m4v", "ts"]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let single_ext = if paths.len() == 1 {
            Some(path_ext(&paths[0]))
        } else {
            None
        };

        let mut actions = Vec::new();

        for (id, label, icon, ext) in [
            ("to_mp4", "MP4", "film", "mp4"),
            ("to_webm", "WebM", "film", "webm"),
            ("to_mkv", "MKV", "film", "mkv"),
            ("to_mov", "MOV", "film", "mov"),
            ("to_gif", "GIF", "sparkles", "gif"),
        ] {
            if single_ext.as_deref() == Some(ext) {
                continue;
            }
            actions.push(ffmpeg_action(
                id,
                label,
                icon,
                Some(ext),
                true,
                tools,
                Vec::new(),
            ));
        }

        actions.push(ffmpeg_action(
            "change_codec",
            "Codec Değiştir",
            "cpu",
            None,
            false,
            tools,
            vec![
                ffmpeg_sub(
                    "codec_h264",
                    "H.264 (libx264)",
                    Some("mp4"),
                    Some(json!({ "codec": "h264" })),
                    tools,
                ),
                ffmpeg_sub(
                    "codec_h265",
                    "H.265 / HEVC (libx265)",
                    Some("mp4"),
                    Some(json!({ "codec": "h265" })),
                    tools,
                ),
                ffmpeg_sub(
                    "codec_vp9",
                    "VP9 (libvpx-vp9)",
                    Some("webm"),
                    Some(json!({ "codec": "vp9" })),
                    tools,
                ),
                ffmpeg_sub(
                    "codec_av1",
                    "AV1 (libsvtav1)",
                    Some("mp4"),
                    Some(json!({ "codec": "av1" })),
                    tools,
                ),
            ],
        ));

        actions.push(ffmpeg_action(
            "extract_audio",
            "Sesi Ayır",
            "music",
            None,
            false,
            tools,
            vec![
                ffmpeg_sub("extract_mp3", "MP3", Some("mp3"), None, tools),
                ffmpeg_sub("extract_wav", "WAV", Some("wav"), None, tools),
                ffmpeg_sub("extract_flac", "FLAC", Some("flac"), None, tools),
            ],
        ));

        actions.push(ffmpeg_action(
            "compress_video",
            "Sıkıştır",
            "minimize-2",
            Some("mp4"),
            true,
            tools,
            vec![
                ffmpeg_sub(
                    "compress_crf28",
                    "Standart (CRF 28)",
                    Some("mp4"),
                    Some(json!({ "preset": "crf28" })),
                    tools,
                ),
                ffmpeg_sub(
                    "compress_10mb",
                    "Küçük Boyut (<10MB)",
                    Some("mp4"),
                    Some(json!({ "preset": "under10mb" })),
                    tools,
                ),
            ],
        ));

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
            return Err(ConvertError::InvalidInput(
                "No input video files provided".into(),
            ));
        }
        if !tools.ffmpeg.installed {
            return Err(ConvertError::MissingTool(
                tools
                    .ffmpeg
                    .install_hint
                    .clone()
                    .unwrap_or_else(|| "ffmpeg is not installed".into()),
            ));
        }

        let ffmpeg_bin = tools
            .ffmpeg
            .path
            .clone()
            .unwrap_or_else(|| "ffmpeg".to_string());
        let ffprobe_bin = if tools.ffprobe.installed {
            tools
                .ffprobe
                .path
                .clone()
                .unwrap_or_else(|| "ffprobe".to_string())
        } else {
            derive_ffprobe_path(&ffmpeg_bin)
        };

        let job_id = uuid::Uuid::new_v4().to_string();
        let total_files = inputs.len();
        let started = Instant::now();
        let action_label = resolve_action_label(options);
        let mut outputs = Vec::with_capacity(total_files);

        for (idx, input) in inputs.iter().enumerate() {
            if !input.exists() {
                return Err(ConvertError::InvalidInput(format!(
                    "Input video does not exist: {}",
                    input.display()
                )));
            }

            let in_size = file_size(input);
            let file_base_pct = (idx as f32 / total_files as f32) * 100.0;
            let file_span_pct = 100.0 / total_files as f32;

            emit_progress(
                &progress,
                make_progress(
                    &job_id,
                    idx,
                    total_files,
                    input,
                    None,
                    &action_label,
                    in_size,
                    0,
                    file_base_pct,
                    ProgressStatus::Running,
                    Some("Video analiz ediliyor...".into()),
                    started.elapsed().as_millis() as u64,
                ),
            );

            let duration_us = probe_duration_us(input, &ffprobe_bin, &ffmpeg_bin).await;
            let out_ext = resolve_target_ext(&path_ext(input), options)?;
            let out_path =
                resolve_output_path(input, &out_ext, options, OutputBehavior::AutoDedup)?;

            let res = convert_single_video(
                input,
                &out_path,
                &out_ext,
                options,
                &ffmpeg_bin,
                duration_us,
                &job_id,
                idx,
                total_files,
                &action_label,
                in_size,
                file_base_pct,
                file_span_pct,
                started,
                &progress,
            )
            .await;

            match res {
                Ok(()) => {
                    let out_size = file_size(&out_path);
                    let done_pct = ((idx + 1) as f32 / total_files as f32) * 100.0;
                    emit_progress(
                        &progress,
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
                    let _ = std::fs::remove_file(&out_path);
                    emit_progress(
                        &progress,
                        make_progress(
                            &job_id,
                            idx,
                            total_files,
                            input,
                            None,
                            &action_label,
                            in_size,
                            0,
                            file_base_pct,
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
}

pub(crate) fn derive_ffprobe_path(ffmpeg_bin: &str) -> String {
    let p = Path::new(ffmpeg_bin);
    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        let probe = parent.join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        if probe.exists() {
            return probe.to_string_lossy().to_string();
        }
    }
    "ffprobe".to_string()
}

fn resolve_action_label(options: &ConvertOptions) -> String {
    match options.action_id.as_str() {
        "codec_h264" => "Codec: H.264".into(),
        "codec_h265" => "Codec: H.265".into(),
        "codec_vp9" => "Codec: VP9".into(),
        "codec_av1" => "Codec: AV1".into(),
        "compress_crf28" | "compress_video" => "Sıkıştır (CRF 28)".into(),
        "compress_10mb" => "Küçük Boyut (<10MB)".into(),
        "extract_mp3" => "Sesi Ayır → MP3".into(),
        "extract_wav" => "Sesi Ayır → WAV".into(),
        "extract_flac" => "Sesi Ayır → FLAC".into(),
        _ => {
            if let Some(ext) = &options.target_ext {
                format!("→ {}", ext.to_ascii_uppercase())
            } else {
                options.action_id.clone()
            }
        }
    }
}

fn resolve_target_ext(input_ext: &str, options: &ConvertOptions) -> Result<String, ConvertError> {
    if let Some(ext) = &options.target_ext {
        return Ok(ext.trim_start_matches('.').to_ascii_lowercase());
    }
    let ext = match options.action_id.as_str() {
        "to_mp4" | "codec_h264" | "codec_h265" | "codec_av1" | "compress_video"
        | "compress_crf28" | "compress_10mb" => "mp4",
        "to_webm" | "codec_vp9" => "webm",
        "to_mkv" => "mkv",
        "to_mov" => "mov",
        "to_gif" => "gif",
        "extract_mp3" => "mp3",
        "extract_wav" => "wav",
        "extract_flac" => "flac",
        "change_codec" => {
            if input_ext == "webm" {
                "webm"
            } else {
                "mp4"
            }
        }
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unknown video action '{}'",
                other
            )));
        }
    };
    Ok(ext.to_string())
}

pub(crate) async fn probe_duration_us(input: &Path, ffprobe_bin: &str, ffmpeg_bin: &str) -> Option<u64> {
    let mut probe_cmd = Command::new(ffprobe_bin);
    probe_cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    probe_cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(output) = probe_cmd.output().await {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Ok(secs) = text.trim().parse::<f64>() {
                if secs > 0.0 {
                    return Some((secs * 1_000_000.0) as u64);
                }
            }
        }
    }

    // Fallback: parse `Duration: HH:MM:SS.xx` from `ffmpeg -i <input>`
    let mut ff_cmd = Command::new(ffmpeg_bin);
    ff_cmd
        .arg("-i")
        .arg(input)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    ff_cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(output) = ff_cmd.output().await {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if let Some(us) = parse_ffmpeg_duration_us(&stderr) {
            return Some(us);
        }
    }
    None
}

fn parse_ffmpeg_duration_us(stderr: &str) -> Option<u64> {
    let idx = stderr.find("Duration:")?;
    let rest = stderr[idx + "Duration:".len()..].trim_start();
    let token = rest.split(',').next()?.trim();
    parse_hms_to_us(token)
}

fn parse_hms_to_us(hms: &str) -> Option<u64> {
    let mut parts = hms.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    let total_secs = h * 3600.0 + m * 60.0 + s;
    if total_secs > 0.0 {
        Some((total_secs * 1_000_000.0) as u64)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
async fn convert_single_video(
    input: &Path,
    out_path: &Path,
    out_ext: &str,
    options: &ConvertOptions,
    ffmpeg_bin: &str,
    duration_us: Option<u64>,
    job_id: &str,
    file_index: usize,
    total_files: usize,
    action_label: &str,
    in_size: u64,
    base_pct: f32,
    span_pct: f32,
    started: Instant,
    progress: &ProgressSender,
) -> Result<(), ConvertError> {
    if out_ext == "gif" || options.action_id == "to_gif" {
        return convert_video_to_gif(
            input,
            out_path,
            ffmpeg_bin,
            duration_us,
            job_id,
            file_index,
            total_files,
            action_label,
            in_size,
            base_pct,
            span_pct,
            started,
            progress,
        )
        .await;
    }

    if options.action_id == "compress_10mb" {
        return convert_under_10mb(
            input,
            out_path,
            ffmpeg_bin,
            duration_us,
            job_id,
            file_index,
            total_files,
            action_label,
            in_size,
            base_pct,
            span_pct,
            started,
            progress,
        )
        .await;
    }

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
    ];

    match options.action_id.as_str() {
        "to_mp4" => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "23".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
                "-movflags".into(),
                "+faststart".into(),
            ]);
        }
        "to_webm" | "codec_vp9" => {
            args.extend([
                "-c:v".into(),
                "libvpx-vp9".into(),
                "-crf".into(),
                "30".into(),
                "-b:v".into(),
                "0".into(),
                "-row-mt".into(),
                "1".into(),
                "-c:a".into(),
                "libopus".into(),
                "-b:a".into(),
                "128k".into(),
            ]);
        }
        "to_mkv" => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "22".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
            ]);
        }
        "to_mov" => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "22".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
            ]);
        }
        "codec_h264" => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "22".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "192k".into(),
            ]);
        }
        "codec_h265" => {
            args.extend([
                "-c:v".into(),
                "libx265".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "26".into(),
                "-tag:v".into(),
                "hvc1".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "160k".into(),
            ]);
        }
        "codec_av1" => {
            args.extend([
                "-c:v".into(),
                "libsvtav1".into(),
                "-preset".into(),
                "6".into(),
                "-crf".into(),
                "30".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "160k".into(),
            ]);
        }
        "compress_video" | "compress_crf28" => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "28".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "128k".into(),
                "-movflags".into(),
                "+faststart".into(),
            ]);
        }
        "extract_mp3" => {
            args.extend([
                "-vn".into(),
                "-c:a".into(),
                "libmp3lame".into(),
                "-b:a".into(),
                "320k".into(),
            ]);
        }
        "extract_wav" => {
            args.extend(["-vn".into(), "-c:a".into(), "pcm_s16le".into()]);
        }
        "extract_flac" => {
            args.extend(["-vn".into(), "-c:a".into(), "flac".into()]);
        }
        _ => {
            // Generic format conversion by target_ext
            args.extend(["-c:v".into(), "libx264".into(), "-c:a".into(), "aac".into()]);
        }
    }

    args.push(out_path.to_string_lossy().to_string());

    run_ffmpeg_with_progress(
        ffmpeg_bin,
        &args,
        duration_us,
        job_id,
        file_index,
        total_files,
        input,
        out_path,
        action_label,
        in_size,
        base_pct,
        span_pct,
        started,
        progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn convert_video_to_gif(
    input: &Path,
    out_path: &Path,
    ffmpeg_bin: &str,
    duration_us: Option<u64>,
    job_id: &str,
    file_index: usize,
    total_files: usize,
    action_label: &str,
    in_size: u64,
    base_pct: f32,
    span_pct: f32,
    started: Instant,
    progress: &ProgressSender,
) -> Result<(), ConvertError> {
    let palette_path = std::env::temp_dir().join(format!(
        "orbit_palette_{}.png",
        uuid::Uuid::new_v4()
    ));

    let pass1_args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vf".to_string(),
        "fps=15,scale='min(640,iw)':-1:flags=lanczos,palettegen=stats_mode=diff".to_string(),
        palette_path.to_string_lossy().to_string(),
    ];

    let pass1_res = run_ffmpeg_with_progress(
        ffmpeg_bin,
        &pass1_args,
        duration_us,
        job_id,
        file_index,
        total_files,
        input,
        out_path,
        action_label,
        in_size,
        base_pct,
        span_pct * 0.4,
        started,
        progress,
    )
    .await;

    if let Err(e) = pass1_res {
        let _ = std::fs::remove_file(&palette_path);
        return Err(e);
    }

    let pass2_args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-i".to_string(),
        palette_path.to_string_lossy().to_string(),
        "-lavfi".to_string(),
        "fps=15,scale='min(640,iw)':-1:flags=lanczos [x]; [x][1:v] paletteuse=dither=bayer:bayer_scale=5".to_string(),
        out_path.to_string_lossy().to_string(),
    ];

    let pass2_res = run_ffmpeg_with_progress(
        ffmpeg_bin,
        &pass2_args,
        duration_us,
        job_id,
        file_index,
        total_files,
        input,
        out_path,
        action_label,
        in_size,
        base_pct + span_pct * 0.4,
        span_pct * 0.6,
        started,
        progress,
    )
    .await;

    let _ = std::fs::remove_file(&palette_path);
    pass2_res
}

#[allow(clippy::too_many_arguments)]
async fn convert_under_10mb(
    input: &Path,
    out_path: &Path,
    ffmpeg_bin: &str,
    duration_us: Option<u64>,
    job_id: &str,
    file_index: usize,
    total_files: usize,
    action_label: &str,
    in_size: u64,
    base_pct: f32,
    span_pct: f32,
    started: Instant,
    progress: &ProgressSender,
) -> Result<(), ConvertError> {
    let duration_secs = duration_us
        .map(|us| (us as f64) / 1_000_000.0)
        .filter(|&s| s > 0.1);

    let Some(secs) = duration_secs else {
        let fallback_args = vec![
            "-y".into(),
            "-i".into(),
            input.to_string_lossy().to_string(),
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "medium".into(),
            "-crf".into(),
            "32".into(),
            "-maxrate".into(),
            "800k".into(),
            "-bufsize".into(),
            "1600k".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "96k".into(),
            out_path.to_string_lossy().to_string(),
        ];
        return run_ffmpeg_with_progress(
            ffmpeg_bin,
            &fallback_args,
            duration_us,
            job_id,
            file_index,
            total_files,
            input,
            out_path,
            action_label,
            in_size,
            base_pct,
            span_pct,
            started,
            progress,
        )
        .await;
    };

    // Target 9.2 MiB so muxed MP4 stays safely below 10 MB
    let target_bits = 9.2 * 1024.0 * 1024.0 * 8.0;
    let total_kbps = (target_bits / secs / 1000.0).max(160.0);
    let audio_kbps = if total_kbps > 320.0 { 96.0 } else { 64.0 };
    let video_kbps = (total_kbps - audio_kbps).max(100.0).round() as u32;
    let audio_kbps_int = audio_kbps.round() as u32;

    let pass_prefix = std::env::temp_dir().join(format!("orbit_2pass_{}", uuid::Uuid::new_v4()));
    let pass_prefix_str = pass_prefix.to_string_lossy().to_string();
    let null_sink = if cfg!(windows) { "NUL" } else { "/dev/null" };

    let pass1_args = vec![
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-c:v".into(),
        "libx264".into(),
        "-b:v".into(),
        format!("{video_kbps}k"),
        "-pass".into(),
        "1".into(),
        "-passlogfile".into(),
        pass_prefix_str.clone(),
        "-an".into(),
        "-f".into(),
        "mp4".into(),
        null_sink.into(),
    ];

    let pass1_res = run_ffmpeg_with_progress(
        ffmpeg_bin,
        &pass1_args,
        duration_us,
        job_id,
        file_index,
        total_files,
        input,
        out_path,
        action_label,
        in_size,
        base_pct,
        span_pct * 0.45,
        started,
        progress,
    )
    .await;

    if let Err(e) = pass1_res {
        cleanup_passlogs(&pass_prefix_str);
        return Err(e);
    }

    let pass2_args = vec![
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().to_string(),
        "-c:v".into(),
        "libx264".into(),
        "-b:v".into(),
        format!("{video_kbps}k"),
        "-pass".into(),
        "2".into(),
        "-passlogfile".into(),
        pass_prefix_str.clone(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        format!("{audio_kbps_int}k"),
        "-movflags".into(),
        "+faststart".into(),
        out_path.to_string_lossy().to_string(),
    ];

    let pass2_res = run_ffmpeg_with_progress(
        ffmpeg_bin,
        &pass2_args,
        duration_us,
        job_id,
        file_index,
        total_files,
        input,
        out_path,
        action_label,
        in_size,
        base_pct + span_pct * 0.45,
        span_pct * 0.55,
        started,
        progress,
    )
    .await;

    cleanup_passlogs(&pass_prefix_str);
    pass2_res
}

fn cleanup_passlogs(prefix: &str) {
    let _ = std::fs::remove_file(format!("{prefix}-0.log"));
    let _ = std::fs::remove_file(format!("{prefix}-0.log.mbtree"));
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_ffmpeg_with_progress(
    ffmpeg_bin: &str,
    args: &[String],
    duration_us: Option<u64>,
    job_id: &str,
    file_index: usize,
    total_files: usize,
    input: &Path,
    out_path: &Path,
    action_label: &str,
    in_size: u64,
    base_pct: f32,
    span_pct: f32,
    started: Instant,
    progress: &ProgressSender,
) -> Result<(), ConvertError> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| {
        ConvertError::ConversionFailed(format!("Failed to launch ffmpeg ({ffmpeg_bin}): {e}"))
    })?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ConvertError::Internal("Missing ffmpeg stdout".into()))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| ConvertError::Internal("Missing ffmpeg stderr".into()))?;

    let stderr_handle = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).to_string()
    });

    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("out_time_us=") {
            if let Ok(us) = val.parse::<u64>() {
                if let Some(total) = duration_us.filter(|&d| d > 0) {
                    let frac = (us as f32 / total as f32).clamp(0.0, 0.99);
                    let pct = (base_pct + frac * span_pct).min(99.5);
                    emit_progress(
                        progress,
                        make_progress(
                            job_id,
                            file_index,
                            total_files,
                            input,
                            Some(out_path),
                            action_label,
                            in_size,
                            0,
                            pct,
                            ProgressStatus::Running,
                            None,
                            started.elapsed().as_millis() as u64,
                        ),
                    );
                }
            }
        } else if let Some(val) = trimmed.strip_prefix("out_time=") {
            if let Some(us) = parse_hms_to_us(val) {
                if let Some(total) = duration_us.filter(|&d| d > 0) {
                    let frac = (us as f32 / total as f32).clamp(0.0, 0.99);
                    let pct = (base_pct + frac * span_pct).min(99.5);
                    emit_progress(
                        progress,
                        make_progress(
                            job_id,
                            file_index,
                            total_files,
                            input,
                            Some(out_path),
                            action_label,
                            in_size,
                            0,
                            pct,
                            ProgressStatus::Running,
                            None,
                            started.elapsed().as_millis() as u64,
                        ),
                    );
                }
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| ConvertError::ConversionFailed(format!("FFmpeg wait error: {e}")))?;
    let stderr_msg = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        return Err(ConvertError::ConversionFailed(format!(
            "FFmpeg exited with {}: {}",
            status,
            stderr_msg.trim()
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ToolInfo;
    use tokio::sync::mpsc;

    fn find_ffmpeg() -> Option<(String, Option<String>)> {
        let mut candidates = vec!["ffmpeg".to_string()];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(format!(
                "{local}\\Microsoft\\WinGet\\Links\\ffmpeg.exe"
            ));
        }
        for bin in candidates {
            let mut cmd = std::process::Command::new(&bin);
            cmd.arg("-version");
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let probe = derive_ffprobe_path(&bin);
                    let probe_ok = std::process::Command::new(&probe)
                        .arg("-version")
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false);
                    return Some((bin, if probe_ok { Some(probe) } else { None }));
                }
            }
        }
        None
    }

    fn tools_with_ffmpeg(ffmpeg_bin: String, ffprobe_bin: Option<String>) -> DetectedTools {
        DetectedTools {
            ffmpeg: ToolInfo {
                name: "ffmpeg".into(),
                installed: true,
                path: Some(ffmpeg_bin),
                version: None,
                install_hint: None,
            },
            ffprobe: ToolInfo {
                name: "ffprobe".into(),
                installed: ffprobe_bin.is_some(),
                path: ffprobe_bin,
                version: None,
                install_hint: None,
            },
            ..Default::default()
        }
    }

    fn create_sample_mp4(ffmpeg_bin: &str, path: &Path) {
        let mut cmd = std::process::Command::new(ffmpeg_bin);
        cmd.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1.2:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1.2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(path);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "Failed to generate sample MP4: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn actions_reflect_missing_ffmpeg_and_exclude_source_ext() {
        let conv = VideoConverter;
        let missing = DetectedTools::default();
        let actions = conv.actions_for(&[PathBuf::from("clip.mp4")], &missing);
        assert!(!actions.iter().any(|a| a.id == "to_mp4"));
        assert!(actions.iter().all(|a| !a.available));
        assert!(actions.iter().all(|a| a.requires_tool.as_deref() == Some("ffmpeg")));

        let ready = tools_with_ffmpeg("ffmpeg".into(), None);
        let ready_actions = conv.actions_for(&[PathBuf::from("clip.mp4")], &ready);
        assert!(ready_actions.iter().all(|a| a.available));
        let codec_grp = ready_actions.iter().find(|a| a.id == "change_codec").unwrap();
        assert_eq!(codec_grp.sub_actions.len(), 4);
    }

    #[tokio::test]
    async fn video_to_gif_mkv_extract_mp3_and_progress() {
        let Some((ffmpeg_bin, ffprobe_bin)) = find_ffmpeg() else {
            eprintln!("Skipping video_conv integration test: ffmpeg not installed");
            return;
        };

        let dir = std::env::temp_dir().join(format!("orbit_conv_vid_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("clip.mp4");
        create_sample_mp4(&ffmpeg_bin, &src);

        let tools = tools_with_ffmpeg(ffmpeg_bin, ffprobe_bin);
        let conv = VideoConverter;

        // 1) MP4 -> GIF (2-pass palettegen/paletteuse)
        let (tx, mut rx) = mpsc::unbounded_channel();
        let gif_out = conv
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "to_gif".into(),
                    target_ext: Some("gif".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let gif_bytes = std::fs::read(&gif_out[0]).unwrap();
        assert!(gif_bytes.starts_with(b"GIF89a") || gif_bytes.starts_with(b"GIF87a"));

        let mut saw_completed = false;
        while let Ok(ev) = rx.try_recv() {
            if ev.status == ProgressStatus::Completed {
                saw_completed = true;
            }
        }
        assert!(saw_completed);

        // 2) MP4 -> MKV (Matroska EBML magic 0x1A 0x45 0xDF 0xA3)
        let (tx, _rx) = mpsc::unbounded_channel();
        let mkv_out = conv
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "to_mkv".into(),
                    target_ext: Some("mkv".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let mkv_bytes = std::fs::read(&mkv_out[0]).unwrap();
        assert!(mkv_bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));

        // 3) Extract audio -> MP3
        let (tx, _rx) = mpsc::unbounded_channel();
        let mp3_out = conv
            .convert(
                &[src.clone()],
                &ConvertOptions {
                    action_id: "extract_mp3".into(),
                    target_ext: Some("mp3".into()),
                    output_dir: Some(dir.clone()),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let mp3_bytes = std::fs::read(&mp3_out[0]).unwrap();
        assert!(
            mp3_bytes.starts_with(b"ID3")
                || (mp3_bytes.len() > 2 && mp3_bytes[0] == 0xFF && (mp3_bytes[1] & 0xE0) == 0xE0)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
