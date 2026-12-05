use async_trait::async_trait;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::converters::video_conv::{
    derive_ffprobe_path, make_progress, probe_duration_us, run_ffmpeg_with_progress,
};
use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, RadialAction, SubAction,
};

pub struct AudioConverter;

fn path_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.trim_start_matches('.').to_ascii_lowercase())
        .unwrap_or_default()
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn audio_action(
    id: &str,
    label: &str,
    icon: &str,
    target_ext: &str,
    tools: &DetectedTools,
    sub_actions: Vec<SubAction>,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: Some(target_ext.to_string()),
        category: FileCategory::Audio,
        converter_id: "audio".to_string(),
        is_primary: true,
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

fn audio_sub(
    id: &str,
    label: &str,
    target_ext: &str,
    options: Option<serde_json::Value>,
    tools: &DetectedTools,
) -> SubAction {
    SubAction {
        id: id.to_string(),
        label: label.to_string(),
        target_ext: Some(target_ext.to_string()),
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

#[async_trait]
impl Converter for AudioConverter {
    fn id(&self) -> &'static str {
        "audio"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Audio
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &["mp3", "wav", "flac", "ogg", "opus", "aac", "m4a", "wma", "aiff"]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
        let single_ext = if paths.len() == 1 {
            Some(path_ext(&paths[0]))
        } else {
            None
        };

        let mut actions = Vec::new();

        if single_ext.as_deref() != Some("mp3") {
            actions.push(audio_action(
                "to_mp3",
                "MP3",
                "music",
                "mp3",
                tools,
                vec![
                    audio_sub(
                        "mp3_320",
                        "MP3 320 kbps",
                        "mp3",
                        Some(json!({ "bitrate": "320k" })),
                        tools,
                    ),
                    audio_sub(
                        "mp3_192",
                        "MP3 192 kbps",
                        "mp3",
                        Some(json!({ "bitrate": "192k" })),
                        tools,
                    ),
                    audio_sub(
                        "mp3_128",
                        "MP3 128 kbps",
                        "mp3",
                        Some(json!({ "bitrate": "128k" })),
                        tools,
                    ),
                ],
            ));
        }

        for (id, label, icon, ext) in [
            ("to_wav", "WAV", "audio-waveform", "wav"),
            ("to_flac", "FLAC", "disc", "flac"),
            ("to_ogg", "OGG", "music", "ogg"),
            ("to_m4a", "M4A", "music", "m4a"),
            ("to_opus", "OPUS", "radio", "opus"),
        ] {
            if single_ext.as_deref() == Some(ext) {
                continue;
            }
            actions.push(audio_action(id, label, icon, ext, tools, Vec::new()));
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
            return Err(ConvertError::InvalidInput(
                "No input audio files provided".into(),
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
        let out_ext = resolve_target_ext(options)?;
        let action_label = format!("→ {}", out_ext.to_ascii_uppercase());
        let mut outputs = Vec::with_capacity(total_files);

        for (idx, input) in inputs.iter().enumerate() {
            if !input.exists() {
                return Err(ConvertError::InvalidInput(format!(
                    "Input audio file does not exist: {}",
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
                    Some("Ses dosyası işleniyor...".into()),
                    started.elapsed().as_millis() as u64,
                ),
            );

            let duration_us = probe_duration_us(input, &ffprobe_bin, &ffmpeg_bin).await;
            let out_path =
                resolve_output_path(input, &out_ext, options, OutputBehavior::AutoDedup)?;

            let args = build_ffmpeg_audio_args(input, &out_path, &out_ext, options)?;
            let res = run_ffmpeg_with_progress(
                &ffmpeg_bin,
                &args,
                duration_us,
                &job_id,
                idx,
                total_files,
                input,
                &out_path,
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

fn resolve_target_ext(options: &ConvertOptions) -> Result<String, ConvertError> {
    if let Some(ext) = &options.target_ext {
        return Ok(ext.trim_start_matches('.').to_ascii_lowercase());
    }
    let ext = match options.action_id.as_str() {
        "to_mp3" | "mp3_320" | "mp3_192" | "mp3_128" => "mp3",
        "to_wav" => "wav",
        "to_flac" => "flac",
        "to_ogg" => "ogg",
        "to_m4a" => "m4a",
        "to_opus" => "opus",
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unknown audio action '{}'",
                other
            )));
        }
    };
    Ok(ext.to_string())
}

fn build_ffmpeg_audio_args(
    input: &Path,
    out_path: &Path,
    out_ext: &str,
    options: &ConvertOptions,
) -> Result<Vec<String>, ConvertError> {
    let mut args = vec![
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vn".to_string(),
    ];

    let mp3_bitrate = options
        .extra
        .as_ref()
        .and_then(|v| v.get("bitrate"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| match options.action_id.as_str() {
            "mp3_192" => "192k".to_string(),
            "mp3_128" => "128k".to_string(),
            _ => "320k".to_string(),
        });

    match out_ext {
        "mp3" => {
            args.extend([
                "-c:a".into(),
                "libmp3lame".into(),
                "-b:a".into(),
                mp3_bitrate,
            ]);
        }
        "wav" => {
            args.extend(["-c:a".into(), "pcm_s16le".into()]);
        }
        "flac" => {
            args.extend(["-c:a".into(), "flac".into()]);
        }
        "ogg" => {
            args.extend(["-c:a".into(), "libvorbis".into(), "-q:a".into(), "6".into()]);
        }
        "m4a" => {
            args.extend([
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                "256k".into(),
                "-movflags".into(),
                "+faststart".into(),
            ]);
        }
        "opus" => {
            args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "160k".into()]);
        }
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Unsupported audio output format: {other}"
            )));
        }
    }

    args.push(out_path.to_string_lossy().to_string());
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ToolInfo;
    use tokio::sync::mpsc;

    #[cfg(target_os = "windows")]
    const TEST_CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn find_ffmpeg() -> Option<(String, Option<String>)> {
        let mut candidates = vec!["ffmpeg".to_string()];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(format!("{local}\\Microsoft\\WinGet\\Links\\ffmpeg.exe"));
        }
        for bin in candidates {
            let mut cmd = std::process::Command::new(&bin);
            cmd.arg("-version");
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(TEST_CREATE_NO_WINDOW);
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

    /// Generates a valid 1-second mono 44.1 kHz 16-bit PCM WAV file in pure Rust
    fn create_sample_wav(path: &Path) {
        let sample_rate: u32 = 44_100;
        let num_samples: u32 = sample_rate;
        let data_bytes: u32 = num_samples * 2;
        let riff_size: u32 = 36 + data_bytes;

        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
        buf.extend_from_slice(&1u16.to_le_bytes()); // Mono
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());

        for i in 0..num_samples {
            let t = i as f32 / sample_rate as f32;
            let sample = (t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0;
            buf.extend_from_slice(&(sample as i16).to_le_bytes());
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn actions_exclude_source_and_gate_on_ffmpeg() {
        let conv = AudioConverter;
        let missing = DetectedTools::default();
        let actions = conv.actions_for(&[PathBuf::from("song.mp3")], &missing);
        assert!(!actions.iter().any(|a| a.id == "to_mp3"));
        assert_eq!(actions.len(), 5);
        assert!(actions.iter().all(|a| !a.available));

        let ready = tools_with_ffmpeg("ffmpeg".into(), None);
        let wav_actions = conv.actions_for(&[PathBuf::from("track.wav")], &ready);
        assert!(!wav_actions.iter().any(|a| a.id == "to_wav"));
        assert!(wav_actions.iter().all(|a| a.available));
        let mp3 = wav_actions.iter().find(|a| a.id == "to_mp3").unwrap();
        assert_eq!(mp3.sub_actions.len(), 3);
    }

    #[tokio::test]
    async fn wav_to_mp3_flac_ogg_m4a_opus() {
        let Some((ffmpeg_bin, ffprobe_bin)) = find_ffmpeg() else {
            eprintln!("Skipping audio_conv integration test: ffmpeg not installed");
            return;
        };

        let dir = std::env::temp_dir().join(format!("orbit_conv_aud_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tone.wav");
        create_sample_wav(&src);

        let tools = tools_with_ffmpeg(ffmpeg_bin, ffprobe_bin);
        let conv = AudioConverter;

        for (action_id, target_ext) in [
            ("to_mp3", "mp3"),
            ("to_flac", "flac"),
            ("to_ogg", "ogg"),
            ("to_m4a", "m4a"),
            ("to_opus", "opus"),
        ] {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let out = conv
                .convert(
                    &[src.clone()],
                    &ConvertOptions {
                        action_id: action_id.into(),
                        target_ext: Some(target_ext.into()),
                        output_dir: Some(dir.clone()),
                        ..Default::default()
                    },
                    &tools,
                    tx,
                )
                .await
                .unwrap();

            let bytes = std::fs::read(&out[0]).unwrap();
            assert!(!bytes.is_empty(), "Empty output for {target_ext}");
            match target_ext {
                "mp3" => assert!(
                    bytes.starts_with(b"ID3")
                        || (bytes.len() > 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
                ),
                "flac" => assert!(bytes.starts_with(b"fLaC")),
                "ogg" | "opus" => assert!(bytes.starts_with(b"OggS")),
                "m4a" => assert_eq!(&bytes[4..8], b"ftyp"),
                _ => {}
            }

            let mut saw_completed = false;
            while let Ok(ev) = rx.try_recv() {
                if ev.status == ProgressStatus::Completed {
                    saw_completed = true;
                }
            }
            assert!(saw_completed, "Missing Completed progress event for {target_ext}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
