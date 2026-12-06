# Changelog

All notable changes to **OrbitConvert** are documented in this file.

## [Unreleased]

### Added
- **Auto System Language & Full EN/TR i18n (`src/utils/i18n.ts`)** — Defaults to `"auto"` (detects Windows UI / browser locale automatically) with manual switching between **English** and **Türkçe** across Settings, Radial Menu slices/hints, Progress Capsule, and System Tray menu.
- **Customizable Trigger Shortcuts (`TriggerBinding`)** — Configurable in Settings with live hook updates: `Ctrl+Shift+LeftClick`, `Ctrl+Alt+LeftClick`, `Alt+Shift+LeftClick`, `Ctrl+MiddleClick`, `Shift+MiddleClick`, and `MiddleClick`.
- **Ultra-Translucent `Liquid Glass` & `Frosted Light` Themes** — High-transparency frosted glass surfaces (`36px` blur, specular sheen, crisp white rim) paired with native Windows 11 DWM Acrylic/Mica backdrop (`DwmSetWindowAttribute`) and rounded window corners.
- **Default Windows Autostart** — Registers `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\OrbitConvert` with `--minimized` on first launch (toggleable in Settings).
- **Single-Instance Guard** — Prevents duplicate background processes using a Windows named mutex and focuses the existing Dashboard window on re-launch.
- **Clickable Missing-Tool Install Prompt** — Clicking a locked/unavailable slice opens an install card with the `winget` command and a one-click **"Open Download Page ↗"** button (`open_external_url`).
- **Instant Outside-Click Radial Dismiss** — Combines `WindowEvent::Focused(false)` with global `WH_MOUSE_LL` boundary detection (`WM_LBUTTONDOWN` / `WM_RBUTTONDOWN` / `WM_MBUTTONDOWN`) so clicking anywhere outside the wheel closes it immediately.
- **Bilingual GitHub & X Showcase Pack** — English & Turkish `README.md` / `README.tr.md`, 1080p H.264 demo videos, README GIFs, and 4×2 category collages under `docs/media/`.

## [0.0.1] - 2026-12-06

### Added
- **Core Tauri v2 + Rust + React/TypeScript Architecture** — Three lightweight windows (`radial-overlay`, `progress-capsule`, `settings-dashboard`) orchestrated via System Tray.
- **Win32 Global Mouse Hook & Shell Selection Detection (`src-tauri/src/win_hook/`)** — Intercepts trigger clicks over File Explorer (`CabinetWClass`) and Windows Desktop (`Progman` / `WorkerW` / `SHELLDLL_DefView`) with COM `IShellWindows` + `IUIAutomation` single/multi-file & folder resolution and monitor work-area clamping.
- **2-Tier SVG Radial Menu (`src/components/RadialMenu/`)** — Inner ring (up to 8 slices + overflow grouping) with spring-animated outer sub-arcs, hybrid drag-and-release (`>180ms`) & click-to-select (`<180ms`), and Web Audio tactile cues.
- **8 Modular Converter Engines (`src-tauri/src/converters/`):**
  - `image_conv`: PNG, JPG, WebP, AVIF, ICO, BMP, TIFF, TGA, Compress, Scale, Image → PDF, SVG → PNG/ICO (`resvg` + `tiny-skia`), HEIC/HEIF.
  - `video_conv`: MP4, WebM, MKV, MOV, 2-pass GIF, Codec switching (`H.264`, `H.265/HEVC`, `VP9`, `AV1`), Audio extraction (`MP3`, `WAV`, `FLAC`), Compress (`CRF 28` / `<10MB`) with live FFmpeg `-progress pipe:1` streaming.
  - `audio_conv`: MP3, WAV, FLAC, OGG, M4A, OPUS.
  - `pdf_conv`: PDF → PNG/JPG (WinRT `Windows.Data.Pdf`), Compress (`lopdf` / Ghostscript), Split pages, PDF → TXT/EPUB, Multi-file Merge into PDF.
  - `archive_conv`: Pack files/folders to ZIP / 7Z / TAR.GZ, Zip-slip-protected Extract & Repack (RAR gated on 7-Zip/UnRAR).
  - `data_conv`: JSON ↔ YAML ↔ TOML ↔ CSV, Markdown ↔ HTML, HTML/MD/TXT → PDF (Edge Headless + pure-Rust `printpdf` fallback).
  - `ebook_conv`: Pure-Rust EPUB3 reader & writer (EPUB ↔ PDF/TXT/HTML, TXT/MD → EPUB).
  - `office_conv`: DOCX/XLSX/PPTX → PDF via LibreOffice or MS Office COM + pure-Rust DOCX → TXT extraction.
- **Floating Progress Capsule & Tray Dashboard** — Live percentage ring, size deltas, Reveal in Explorer, Tool Health scanner (`tools.rs`), and Conversion History.
