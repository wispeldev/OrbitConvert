<p align="right">
  <strong>🇺🇸 English</strong> &nbsp;|&nbsp; <a href="README.tr.md">🇹🇷 Türkçe</a>
</p>

# OrbitConvert

<p>
  <img src="https://img.shields.io/badge/version-v0.0.1-38BDF8?style=flat-square" alt="Version v0.0.1" />
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-1.100%2B-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri-v2-FFC131?style=flat-square&logo=tauri&logoColor=black" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/TypeScript-5.x-3178C6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript" />
  <img src="https://img.shields.io/badge/FFmpeg-Powered-007808?style=flat-square&logo=ffmpeg&logoColor=white" alt="FFmpeg" />
  <img src="https://img.shields.io/badge/license-MIT-10B981?style=flat-square" alt="MIT License" />
</p>

> **CTRL + SHIFT + Left Click** any file or folder on Windows Desktop or File Explorer to summon an **Obsidian Glass 2-tier radial conversion wheel** right around your cursor.

<p align="center">
  <img src="docs/media/en/orbitconvert-demo-en.gif" alt="OrbitConvert Radial Menu Demo" width="900" />
</p>

## Highlights

- **Zero-Friction Win32 Global Hook (`WH_MOUSE_LL`)** — Intercepts your configurable shortcut (`Ctrl + Shift + Left Click` by default, or `Ctrl+Alt+Click` / `Middle Click`) over File Explorer (`CabinetWClass`) and the Windows Desktop (`Progman` / `WorkerW` / `SHELLDLL_DefView`), resolving single files, folders, and active multi-selections via Windows Shell COM + UI Automation. Clicking anywhere outside the radial wheel dismisses it immediately.
- **2-Tier Liquid Glass Radial Menu** — Ultra-translucent frosted glass inner ring + dynamic outer sub-arcs (`Change Codec`, `Extract Audio`, `To Image`, `Size / Quality`) with native Windows 11 DWM Acrylic backdrop and 6 built-in themes (`Liquid Glass`, `Frosted Light`, `Obsidian Glass`, `Cyberpunk Neon`, `Minimalist Monochrome`, `Warm Acrylic`).
- **Auto System Language (`EN` / `TR`)** — Automatically matches your Windows UI language or switches anytime from Settings.
- **Hybrid Interaction** — Hold & drag onto any slice and release (`>180ms`) for gaming-wheel speed, or short-click (`<180ms`) to keep the wheel open and browse sub-arcs comfortably.
- **Modular 8-Engine Converter Architecture** — Clean `Converter` async trait & `ConverterRegistry`. Built with Pure Rust + Windows Native APIs (WinRT `Windows.Data.Pdf`, WIC, Edge Headless) and optional FFmpeg/Office/7-Zip acceleration.
- **Smart Missing-Tool Detection** — Automatically scans installed CLI/desktop tools at startup and hides or dims unavailable actions with helpful tooltips.
- **Floating Progress Capsule & Tray Dashboard** — Live circular progress ring bottom-right with one-click *Reveal in Explorer*, conversion history, single-instance guard, and autostart toggle.

---

## Every File Type, Contextualized

<p align="center">
  <img src="docs/media/en/showcase-grid-en.png" alt="OrbitConvert Radial Menus Across All File Categories" width="960" />
</p>

| Category | Supported Inputs | Conversions & Tools | Engine |
|---|---|---|---|
| **Image** | `png`, `jpg`, `webp`, `avif`, `ico`, `bmp`, `tiff`, `tga`, `svg`, `heic` | Format cross-convert, Compress presets, Scale (50%/75%/1080p), Image → PDF, SVG → PNG/ICO | Pure Rust (`image`, `resvg`, `tiny-skia`, `ico`, `printpdf`) + WIC / FFmpeg |
| **Video & Codec** | `mp4`, `mkv`, `mov`, `avi`, `webm`, `flv`, `wmv`, `m4v`, `ts` | Format convert, **2-Pass High-Quality GIF**, **Codec Switch** (`H.264`, `H.265/HEVC`, `VP9`, `AV1`), **Extract Audio** (`MP3`, `WAV`, `FLAC`), Compress (`CRF 28` / `<10MB`) | FFmpeg (`-progress pipe:1`) |
| **Audio** | `mp3`, `wav`, `flac`, `ogg`, `opus`, `aac`, `m4a`, `wma`, `aiff` | Cross-convert (`MP3 320k/192k/128k`, `WAV`, `FLAC`, `OGG`, `M4A`, `OPUS`) | FFmpeg |
| **PDF Tools** | `pdf` + multi-image/PDF selection | **PDF → PNG/JPG**, Compress (`lopdf` / Ghostscript), Split Pages, PDF → TXT/EPUB, **Merge Multi-Images/PDFs → Single PDF** | WinRT `Windows.Data.Pdf` + `lopdf` + `printpdf` |
| **Archive & Folder** | `*dir`, `zip`, `tar`, `gz`, `tgz`, `7z`, `rar` | Pack files/folders to `ZIP` / `7Z` / `TAR.GZ`, Zip-slip-safe Extract, Repack (`RAR` gated on `7z`/`UnRAR`) | Pure Rust (`zip`, `tar`, `flate2`, `sevenz-rust`) |
| **Data & Markup** | `json`, `yaml`, `toml`, `csv`, `md`, `html`, `txt` | `JSON ↔ YAML ↔ TOML ↔ CSV`, Markdown ↔ HTML, HTML/MD/TXT → PDF | Pure Rust (`serde_*`, `csv`, `pulldown-cmark`, `htmd`) + Edge Headless |
| **E-Book** | `epub`, `txt`, `md` | `EPUB → PDF / TXT / HTML`, `TXT / MD → EPUB3` | Pure Rust EPUB3 Reader/Builder |
| **Office** | `docx`, `doc`, `xlsx`, `xls`, `pptx`, `ppt`, `odt`, `ods`, `odp` | Office → PDF (`LibreOffice` or `MS Office COM`), `DOCX → TXT` | Pure Rust XML + LibreOffice / MS Office COM |

---

## Architecture

```text
src-tauri/src/
├── win_hook/        # WH_MOUSE_LL global hook, outside-click dismiss, monitor clamping, Shell COM + UIA detection
├── converters/      # Modular Converter trait + 8 independent format modules
├── tools.rs         # Automatic external tool & WinRT capability scanner
├── config.rs        # JSON config, conversion history, Windows autostart registry sync
└── lib.rs           # Tauri v2 tray, single-instance guard, multi-window orchestration, async Tokio queue

src/
├── components/RadialMenu/       # 560x560 2-tier SVG wheel + spring physics + hybrid drag-release
├── components/ProgressCapsule/  # 380x130 bottom-right live conversion card
└── components/Dashboard/        # Settings, tool health monitor, conversion history
```

---

## Build & Run (Windows)

### Prerequisites
- [Rust](https://rustup.rs/) (MSVC toolchain) & [Node.js](https://nodejs.org/) 20+
- Optional: `ffmpeg` on `PATH` for video/audio conversions; `LibreOffice` or MS Office for Office → PDF; `7-Zip` / `UnRAR` for `.rar` extraction.

### Development & Release

```powershell
# Install frontend dependencies
npm install

# Run in development mode
npm run tauri dev

# Run backend unit & integration tests (28 tests)
cargo test --manifest-path src-tauri/Cargo.toml

# Build production Windows executable
npx tauri build --no-bundle
```

> **Optional Live Desktop Recording:** Run `.\showcase\record_live_desktop.ps1` from PowerShell on your Windows desktop to capture a raw `gdigrab` screen recording of `orbit-convert.exe` in action.

---

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for release notes and recent updates.

---

## License

MIT
