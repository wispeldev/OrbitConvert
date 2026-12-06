<p align="right">
  <a href="README.md">🇺🇸 English</a> &nbsp;|&nbsp; <strong>🇹🇷 Türkçe</strong>
</p>

# OrbitConvert

<p>
  <img src="https://img.shields.io/badge/sürüm-v0.0.1-38BDF8?style=flat-square" alt="Sürüm v0.0.1" />
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Rust-1.100%2B-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri-v2-FFC131?style=flat-square&logo=tauri&logoColor=black" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/TypeScript-5.x-3178C6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript" />
  <img src="https://img.shields.io/badge/FFmpeg-Destekli-007808?style=flat-square&logo=ffmpeg&logoColor=white" alt="FFmpeg" />
  <img src="https://img.shields.io/badge/lisans-MIT-10B981?style=flat-square" alt="MIT Lisansı" />
</p>

> Windows Masaüstü veya Dosya Gezgini'nde herhangi bir dosya ya da klasöre **`CTRL + SHIFT + Sol Tık`** yaparak imlecinizin etrafında **Obsidian Glass 2 katmanlı radyal dönüştürme menüsü** açın.

<p align="center">
  <img src="docs/media/orbitconvert-demo.gif" alt="OrbitConvert Radyal Menü Demosu" width="900" />
</p>

## Öne Çıkan Özellikler

- **Sıfır Sürtünmeli Win32 Global Hook (`WH_MOUSE_LL`)** — Ayarlanabilir kısayolunuzla (varsayılan `Ctrl + Shift + Sol Tık`, veya `Ctrl+Alt+Tık` / `Orta Tık`) Dosya Gezgini (`CabinetWClass`) ve Masaüstü (`Progman` / `WorkerW` / `SHELLDLL_DefView`) üzerinde tekil dosya, klasör ve çoklu seçimleri algılar. Radyal menü dışına tıklandığı anda menüyü anında kapatır.
- **2 Katmanlı Liquid Glass Radyal Menü** — Ultra şeffaf buzlu cam iç halka + dinamik dış alt halkalar (`Codec Değiştir`, `Sesi Ayır`, `Görsele Çevir`, `Boyut / Kalite`), Windows 11 native DWM Acrylic arka plan ve 6 yerleşik tema (`Liquid Glass`, `Frosted Light`, `Obsidian Glass`, `Cyberpunk Neon`, `Minimalist Monochrome`, `Warm Acrylic`).
- **Otomatik Sistem Dili (`TR` / `EN`)** — Windows sistem diline göre otomatik geçer veya Ayarlar'dan tek tıkla değiştirilir.
- **Hibrit Etkileşim** — Oyunlardaki çarklar gibi basılı tutup dilime sürükleyip bırakın (`>180ms`) veya kısa tıklayıp (`<180ms`) alt halkalarda rahatça gezinin.
- **Modüler 8 Dönüştürücü Motoru** — Genişletilebilir `Converter` async trait ve `ConverterRegistry` mimarisi. Saf Rust + Windows Native API'leri (WinRT `Windows.Data.Pdf`, WIC, Edge Headless) ve opsiyonel FFmpeg/Office/7-Zip desteği.
- **Akıllı Araç Algılama** — Sistemde kurulu harici araçları açılışta tarar; kurulu olmayan araçlara bağlı seçenekleri ayara göre pasif (ipuçlu) veya gizli gösterir.
- **Yüzen Mini İlerleme Kapsülü & Sistem Tepsisi Paneli** — Sağ altta dairesel canlı ilerleme halkası, tek tıkla **"Klasörde Göster"**, dönüşüm geçmişi, tek kopya (single-instance) koruması ve Windows başlangıç desteği.

---

## Her Dosya Türüne Özel Bağlamsal Menü

<p align="center">
  <img src="docs/media/showcase-grid.png" alt="OrbitConvert Tüm Dosya Kategorileri Radyal Menüleri" width="960" />
</p>

| Kategori | Desteklenen Girdiler | Dönüşümler & Araçlar | Motor |
|---|---|---|---|
| **Görsel** | `png`, `jpg`, `webp`, `avif`, `ico`, `bmp`, `tiff`, `tga`, `svg`, `heic` | Çapraz format dönüşümü, Sıkıştırma, Ölçekleme (%50/%75/1080p), Görsel → PDF, SVG → PNG/ICO | Saf Rust (`image`, `resvg`, `tiny-skia`, `ico`, `printpdf`) + WIC / FFmpeg |
| **Video & Codec** | `mp4`, `mkv`, `mov`, `avi`, `webm`, `flv`, `wmv`, `m4v`, `ts` | Format dönüşümü, **2-Pass Yüksek Kalite GIF**, **Codec Değiştir** (`H.264`, `H.265/HEVC`, `VP9`, `AV1`), **Sesi Ayır** (`MP3`, `WAV`, `FLAC`), Sıkıştır (`CRF 28` / `<10MB`) | FFmpeg (`-progress pipe:1`) |
| **Ses** | `mp3`, `wav`, `flac`, `ogg`, `opus`, `aac`, `m4a`, `wma`, `aiff` | Çapraz dönüşüm (`MP3 320k/192k/128k`, `WAV`, `FLAC`, `OGG`, `M4A`, `OPUS`) | FFmpeg |
| **PDF Araçları** | `pdf` + çoklu görsel/PDF seçimi | **PDF → PNG/JPG**, Sıkıştır (`lopdf` / Ghostscript), Sayfalara Böl, PDF → TXT/EPUB, **Çoklu Görsel/PDF → Tek PDF Birleştir** | WinRT `Windows.Data.Pdf` + `lopdf` + `printpdf` |
| **Arşiv & Klasör** | `*dir`, `zip`, `tar`, `gz`, `tgz`, `7z`, `rar` | Dosya/klasörden `ZIP` / `7Z` / `TAR.GZ` oluşturma, Zip-slip korumalı Çıkarma, Yeniden Paketleme (`RAR` için `7z`/`UnRAR`) | Saf Rust (`zip`, `tar`, `flate2`, `sevenz-rust`) |
| **Veri & Metin** | `json`, `yaml`, `toml`, `csv`, `md`, `html`, `txt` | `JSON ↔ YAML ↔ TOML ↔ CSV`, Markdown ↔ HTML, HTML/MD/TXT → PDF | Saf Rust (`serde_*`, `csv`, `pulldown-cmark`, `htmd`) + Edge Headless |
| **E-Kitap** | `epub`, `txt`, `md` | `EPUB → PDF / TXT / HTML`, `TXT / MD → EPUB3` | Saf Rust EPUB3 Okuyucu/Yazıcı |
| **Ofis** | `docx`, `doc`, `xlsx`, `xls`, `pptx`, `ppt`, `odt`, `ods`, `odp` | Ofis → PDF (`LibreOffice` veya `MS Office COM`), `DOCX → TXT` | Saf Rust XML + LibreOffice / MS Office COM |

---

## Mimari

```text
src-tauri/src/
├── win_hook/        # WH_MOUSE_LL global hook, dış tıklama kapatma, monitör taşma koruması, Shell COM + UIA
├── converters/      # Modüler Converter trait + 8 bağımsız format dönüştürücü modülü
├── tools.rs         # Otomatik harici araç & WinRT yetenek tarayıcısı
├── config.rs        # JSON ayarlar, dönüşüm geçmişi, Windows autostart kayıt defteri senkronu
└── lib.rs           # Tauri v2 tray, single-instance kilidi, çoklu pencere & Tokio iş kuyruğu

src/
├── components/RadialMenu/       # 560x560 2 katmanlı SVG çark + spring fizik + hibrit drag-release
├── components/ProgressCapsule/  # 380x130 sağ alt canlı ilerleme kartı
└── components/Dashboard/        # Ayarlar, araç sağlığı tarayıcı, dönüşüm geçmişi
```

---

## Kurulum & Çalıştırma (Windows)

### Gereksinimler
- [Rust](https://rustup.rs/) (MSVC toolchain) & [Node.js](https://nodejs.org/) 20+
- Opsiyonel: Video/ses için `PATH` üzerinde `ffmpeg`; Ofis → PDF için `LibreOffice` veya MS Office; `.rar` açmak için `7-Zip` / `UnRAR`.

### Geliştirme & Derleme

```powershell
# Frontend bağımlılıklarını yükle
npm install

# Geliştirme modunda çalıştır
npm run tauri dev

# Backend unit ve entegrasyon testlerini çalıştır (28 test)
cargo test --manifest-path src-tauri/Cargo.toml

# Production Windows çalıştırılabilir dosyasını derle
npx tauri build --no-bundle
```

> **Opsiyonel Canlı Masaüstü Ekran Kaydı:** Kendi masaüstünüzde `orbit-convert.exe` çalışırken ham `gdigrab` ekran kaydı almak için PowerShell'den `.\showcase\record_live_desktop.ps1` betiğini çalıştırabilirsiniz.

---

## Değişiklik Günlüğü (Changelog)

Sürüm notları ve son güncellemeler için [CHANGELOG.md](CHANGELOG.md) dosyasına bakabilirsiniz.

---

## Lisans

MIT
