import argparse
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from playwright.sync_api import Page, sync_playwright

ROOT = Path(r"c:\Users\Korhan\Desktop\AG Korhan\Converter")

CARDS = [
    ("image", "radial-image.png"),
    ("video", "radial-video-codec.png"),
    ("pdf", "radial-pdf.png"),
    ("audio", "radial-audio.png"),
    ("data", "radial-data.png"),
    ("folder", "radial-folder.png"),
    ("archive", "radial-archive.png"),
    ("ebook", "radial-ebook.png"),
    ("office", "radial-office-hint.png"),
]


def wait_for_server(url: str, timeout: float = 30.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(url, timeout=1.5) as resp:
                if resp.status < 500:
                    return
        except Exception:
            time.sleep(0.35)
    raise RuntimeError(f"Vite server did not respond at {url} within {timeout}s")


def ease_in_out(t: float) -> float:
    return t * t * (3.0 - 2.0 * t)


class PipeRecorder:
    def __init__(self, page: Page, mp4_out: Path, fps: int = 30) -> None:
        self.page = page
        self.fps = fps
        self.proc = subprocess.Popen(
            [
                "ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
                "-f", "image2pipe", "-vcodec", "png", "-framerate", str(fps),
                "-i", "-",
                "-c:v", "libx264", "-preset", "slow", "-crf", "17",
                "-pix_fmt", "yuv420p", "-movflags", "+faststart",
                str(mp4_out),
            ],
            stdin=subprocess.PIPE,
        )
        assert self.proc.stdin is not None

    def snap(self, repeat: int = 1) -> None:
        raw = self.page.screenshot(type="png")
        for _ in range(repeat):
            self.proc.stdin.write(raw)

    def wait_animated(self, ms: int) -> None:
        step_ms = 67
        ticks = max(1, ms // step_ms)
        for _ in range(ticks):
            self.page.wait_for_timeout(step_ms)
            self.snap(2)

    def wait_static(self, ms: int) -> None:
        frames = max(1, round((ms / 1000.0) * self.fps))
        self.page.wait_for_timeout(min(ms, 80))
        self.snap(frames)

    def glide(self, start: tuple[float, float], end: tuple[float, float], steps: int = 16) -> tuple[float, float]:
        sx, sy = start
        ex, ey = end
        for i in range(1, steps + 1):
            t = ease_in_out(i / steps)
            x = sx + (ex - sx) * t
            y = sy + (ey - sy) * t
            self.page.evaluate(f"window.__showcase?.setCursor({x:.1f}, {y:.1f}, false)")
            self.page.wait_for_timeout(16)
            self.snap(1)
        return (ex, ey)

    def close(self) -> None:
        if self.proc.stdin:
            self.proc.stdin.close()
        ret = self.proc.wait()
        if ret != 0:
            raise RuntimeError(f"ffmpeg exited with {ret}")


def get_row_target(page: Page, file_id: str) -> tuple[float, float]:
    box = page.locator(f'[data-file-id="{file_id}"]').bounding_box()
    assert box is not None, f"Row not found: {file_id}"
    return (box["x"] + 210.0, box["y"] + box["height"] * 0.5)


def get_slice_point(page: Page, label_substr: str, is_sub: bool = False) -> tuple[float, float]:
    selector = ".radial-sub-label" if is_sub else ".radial-slice-label"
    coords = page.evaluate(
        """([sel, needle]) => {
            const els = Array.from(document.querySelectorAll(sel));
            const match = els.find(el => (el.textContent || '').toLowerCase().includes(needle.toLowerCase()));
            if (!match) return null;
            const r = match.getBoundingClientRect();
            return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
        }""",
        [selector, label_substr],
    )
    if coords:
        return (float(coords["x"]), float(coords["y"]))
    box = page.locator(".demo-radial-anchor").bounding_box()
    assert box is not None
    return (box["x"] + 280.0, box["y"] + 170.0)


def build_showcase_grid(media_dir: Path, lang: str) -> None:
    grid_cards = [
        "radial-image.png",
        "radial-video-codec.png",
        "radial-pdf.png",
        "radial-audio.png",
        "radial-data.png",
        "radial-folder.png",
        "radial-archive.png",
        "radial-ebook.png",
    ]
    cols, rows = 4, 2
    card_w, card_h = 640, 640
    gap = 24
    pad_x = 36
    header_h = 116
    pad_bottom = 36

    canvas_w = pad_x * 2 + cols * card_w + (cols - 1) * gap
    canvas_h = header_h + rows * card_h + (rows - 1) * gap + pad_bottom

    canvas = Image.new("RGB", (canvas_w, canvas_h), (8, 11, 18))
    draw = ImageDraw.Draw(canvas)

    try:
        title_font = ImageFont.truetype(r"C:\Windows\Fonts\segoeuib.ttf", 40)
        sub_font = ImageFont.truetype(r"C:\Windows\Fonts\segoeui.ttf", 22)
    except Exception:
        title_font = ImageFont.load_default()
        sub_font = ImageFont.load_default()

    if lang == "tr":
        title = "OrbitConvert — Her Dosya Türüne Özel 2 Katmanlı Radyal Menü"
        subtitle = "Masaüstü veya Dosya Gezgini'nde CTRL + SHIFT + Sol Tık  •  Obsidian Glass  •  8 Modüler Dönüştürücü"
        out_name = "showcase-grid.png"
    else:
        title = "OrbitConvert — 2-Tier Contextual Radial Menus for Every File Type"
        subtitle = "CTRL + SHIFT + Left Click on Desktop or File Explorer  •  Obsidian Glass  •  8 Modular Converters"
        out_name = "showcase-grid-en.png"

    draw.text((pad_x, 26), title, font=title_font, fill=(248, 250, 252))
    draw.text((pad_x, 76), subtitle, font=sub_font, fill=(148, 163, 184))

    for idx, fname in enumerate(grid_cards):
        col = idx % cols
        row = idx // cols
        x = pad_x + col * (card_w + gap)
        y = header_h + row * (card_h + gap)
        im = Image.open(media_dir / fname).convert("RGB").resize((card_w, card_h), Image.Resampling.LANCZOS)
        canvas.paste(im, (x, y))
        draw.rectangle([x, y, x + card_w - 1, y + card_h - 1], outline=(42, 52, 74), width=2)

    out_path = media_dir / out_name
    canvas.save(out_path, optimize=True)
    print(f"Saved collage: {out_path}")


def launch_browser(pw):
    for kwargs in [
        {"channel": "chrome", "headless": True},
        {"channel": "msedge", "headless": True},
        {"headless": True},
    ]:
        try:
            return pw.chromium.launch(**kwargs)
        except Exception as e:
            print(f"Browser launch attempt {kwargs} failed: {e}")
    raise RuntimeError("Could not launch Chromium/Chrome/Edge via Playwright")


def choreograph_demo(page: Page, rec: PipeRecorder, lang: str) -> None:
    is_tr = lang == "tr"
    key_label = "CTRL + SHIFT + Sol Tık" if is_tr else "CTRL + SHIFT + Left Click"

    page.wait_for_selector('[data-file-id="image"]')
    page.wait_for_timeout(450)
    cur = (960.0, 540.0)
    page.evaluate(f"window.__showcase.setCursor({cur[0]}, {cur[1]}, false)")
    rec.wait_static(500)

    # 1. Image -> WebP
    c1_t = "OrbitConvert • Görsel Dönüştürme" if is_tr else "OrbitConvert • Instant Image Conversion"
    c1_s = f"banner_art.png → {key_label} → WebP"
    page.evaluate(f"window.__showcase.setCaption({repr(c1_t)}, {repr(c1_s)})")
    row_pt = get_row_target(page, "image")
    cur = rec.glide(cur, row_pt, steps=18)
    page.evaluate(f"window.__showcase.setKeyHint(true, {repr(key_label)})")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(180)
    page.evaluate("window.__showcase.openFile('image')")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
    rec.wait_animated(350)
    rec.wait_static(500)
    page.evaluate("window.__showcase.setKeyHint(false)")

    webp_pt = get_slice_point(page, "WebP", is_sub=False)
    cur = rec.glide(cur, webp_pt, steps=15)
    page.evaluate("window.__showcase.hoverInner('to_webp')")
    rec.wait_static(600)
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(160)
    page.evaluate("window.__showcase.dismiss()")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")

    for pct in [18, 46, 79, 100]:
        status = "completed" if pct == 100 else "running"
        page.evaluate(
            f"""window.__showcase.setProgress({{
                jobId: 'job-1', fileIndex: 0, totalFiles: 1,
                sourcePath: 'C:\\\\OrbitConvert\\\\showcase\\\\files\\\\banner_art.png',
                outputPath: {repr('C:\\OrbitConvert\\showcase\\files\\banner_art.webp') if pct == 100 else 'null'},
                actionLabel: 'WebP', inputSizeBytes: 1488900,
                outputSizeBytes: {312400 if pct == 100 else 0},
                percent: {pct}, status: '{status}', message: null, elapsedMs: 340
            }})"""
        )
        rec.wait_animated(220)
    webp_type = "WebP Görsel" if is_tr else "WebP Image"
    page.evaluate(
        f"""window.__showcase.addConvertedFile({{
            id: 'image_webp', fileName: 'banner_art.webp', typeLabel: {repr(webp_type)},
            sizeLabel: '305 KB', sizeBytes: 312400, category: 'image',
            badgeTitle: '', badgeSubtitle: '', payload: {{}}
        }})"""
    )
    rec.wait_animated(280)
    rec.wait_static(650)

    # 2. Video -> Codec sub-arc peek -> GIF
    c2_t = "OrbitConvert • 2 Katmanlı Video & Codec Menüsü" if is_tr else "OrbitConvert • 2-Tier Video & Codec Wheel"
    c2_s = "Codec Değiştir (H.264 / HEVC / VP9 / AV1) veya 2-Pass GIF" if is_tr else "Switch Codec (H.264 / HEVC / VP9 / AV1) or 2-Pass GIF"
    page.evaluate(f"window.__showcase.setCaption({repr(c2_t)}, {repr(c2_s)})")
    page.evaluate("window.__showcase.setProgress(null)")
    row_pt = get_row_target(page, "video")
    cur = rec.glide(cur, row_pt, steps=16)
    page.evaluate(f"window.__showcase.setKeyHint(true, {repr(key_label)})")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(160)
    page.evaluate("window.__showcase.openFile('video')")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
    rec.wait_animated(350)
    rec.wait_static(450)
    page.evaluate("window.__showcase.setKeyHint(false)")

    codec_pt = get_slice_point(page, "Codec", is_sub=False)
    cur = rec.glide(cur, codec_pt, steps=14)
    page.evaluate("window.__showcase.hoverInner('change_codec')")
    rec.wait_animated(350)
    rec.wait_static(400)

    hevc_pt = get_slice_point(page, "H.265", is_sub=True)
    cur = rec.glide(cur, hevc_pt, steps=14)
    page.evaluate("window.__showcase.hoverSub('change_codec', 'codec_h265')")
    rec.wait_static(750)

    gif_pt = get_slice_point(page, "GIF", is_sub=False)
    cur = rec.glide(cur, gif_pt, steps=15)
    page.evaluate("window.__showcase.hoverInner('to_gif')")
    rec.wait_static(500)
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(150)
    page.evaluate("window.__showcase.dismiss()")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")

    for pct in [15, 38, 64, 88, 100]:
        status = "completed" if pct == 100 else "running"
        page.evaluate(
            f"""window.__showcase.setProgress({{
                jobId: 'job-2', fileIndex: 0, totalFiles: 1,
                sourcePath: 'C:\\\\OrbitConvert\\\\showcase\\\\files\\\\demo_clip.mp4',
                outputPath: {repr('C:\\OrbitConvert\\showcase\\files\\demo_clip.gif') if pct == 100 else 'null'},
                actionLabel: 'GIF (2-Pass)', inputSizeBytes: 5085600,
                outputSizeBytes: {1840000 if pct == 100 else 0},
                percent: {pct}, status: '{status}', message: null, elapsedMs: 1120
            }})"""
        )
        rec.wait_animated(220)
    gif_type = "GIF Animasyon" if is_tr else "GIF Animation"
    page.evaluate(
        f"""window.__showcase.addConvertedFile({{
            id: 'video_gif', fileName: 'demo_clip.gif', typeLabel: {repr(gif_type)},
            sizeLabel: '1.75 MB', sizeBytes: 1840000, category: 'image',
            badgeTitle: '', badgeSubtitle: '', payload: {{}}
        }})"""
    )
    rec.wait_animated(280)
    rec.wait_static(600)

    # 3. PDF -> To Image sub-arc -> PNG
    c3_t = "OrbitConvert • WinRT Native PDF Motoru" if is_tr else "OrbitConvert • WinRT Native PDF Engine"
    c3_s = "Sıfır harici araçla PDF → PNG / JPG, Böl, Sıkıştır" if is_tr else "Zero external tools: PDF → PNG / JPG, Split, Compress"
    page.evaluate(f"window.__showcase.setCaption({repr(c3_t)}, {repr(c3_s)})")
    page.evaluate("window.__showcase.setProgress(null)")
    row_pt = get_row_target(page, "pdf")
    cur = rec.glide(cur, row_pt, steps=16)
    page.evaluate(f"window.__showcase.setKeyHint(true, {repr(key_label)})")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(150)
    page.evaluate("window.__showcase.openFile('pdf')")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
    rec.wait_animated(320)
    rec.wait_static(400)
    page.evaluate("window.__showcase.setKeyHint(false)")

    pdf_needle = "Görsele" if is_tr else "To Image"
    pdf_img_pt = get_slice_point(page, pdf_needle, is_sub=False)
    cur = rec.glide(cur, pdf_img_pt, steps=14)
    page.evaluate("window.__showcase.hoverInner('pdf_to_images')")
    rec.wait_animated(320)
    png_sub_pt = get_slice_point(page, "PDF → PNG", is_sub=True)
    cur = rec.glide(cur, png_sub_pt, steps=14)
    page.evaluate("window.__showcase.hoverSub('pdf_to_images', 'pdf_to_png')")
    rec.wait_static(650)
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
    rec.wait_animated(140)
    page.evaluate("window.__showcase.dismiss()")
    page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
    page.evaluate(
        """window.__showcase.setProgress({
            jobId: 'job-3', fileIndex: 0, totalFiles: 1,
            sourcePath: 'C:\\\\OrbitConvert\\\\showcase\\\\files\\\\annual_report.pdf',
            outputPath: 'C:\\\\OrbitConvert\\\\showcase\\\\files\\\\annual_report_page_1.png',
            actionLabel: 'PDF → PNG', inputSizeBytes: 2285890,
            outputSizeBytes: 642000, percent: 100, status: 'completed',
            message: null, elapsedMs: 290
        })"""
    )
    png_type = "PNG Görsel" if is_tr else "PNG Image"
    page.evaluate(
        f"""window.__showcase.addConvertedFile({{
            id: 'pdf_png', fileName: 'annual_report_page_1.png', typeLabel: {repr(png_type)},
            sizeLabel: '627 KB', sizeBytes: 642000, category: 'image',
            badgeTitle: '', badgeSubtitle: '', payload: {{}}
        }})"""
    )
    rec.wait_animated(280)
    rec.wait_static(600)

    # 4. Data JSON -> YAML & Folder -> ZIP
    combos = [
        (
            "data",
            "OrbitConvert • Veri & Metin Dönüştürme" if is_tr else "OrbitConvert • Data & Markup Conversion",
            "app_settings.json → YAML / TOML / CSV",
            "data_to_yaml",
            "YAML",
            "data_yaml",
            "app_settings.yaml",
            "YAML Yapılandırma" if is_tr else "YAML Config",
            "3.9 KB",
        ),
        (
            "folder",
            "OrbitConvert • Tek Tıkla Klasör Paketleme" if is_tr else "OrbitConvert • One-Click Folder Packing",
            "brand_assets klasörü → ZIP / 7Z / TAR.GZ" if is_tr else "brand_assets folder → ZIP / 7Z / TAR.GZ",
            "archive_to_zip",
            "ZIP",
            "folder_zip",
            "brand_assets.zip",
            "ZIP Arşivi" if is_tr else "ZIP Archive",
            "2.8 KB",
        ),
    ]
    for fid, caption, sub_caption, act_id, slice_label, new_id, new_name, new_type, new_size in combos:
        page.evaluate(f"window.__showcase.setCaption({repr(caption)}, {repr(sub_caption)})")
        page.evaluate("window.__showcase.setProgress(null)")
        row_pt = get_row_target(page, fid)
        cur = rec.glide(cur, row_pt, steps=15)
        page.evaluate(f"window.__showcase.setKeyHint(true, {repr(key_label)})")
        page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
        rec.wait_animated(150)
        page.evaluate(f"window.__showcase.openFile('{fid}')")
        page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
        rec.wait_animated(300)
        rec.wait_static(400)
        page.evaluate("window.__showcase.setKeyHint(false)")
        sl_pt = get_slice_point(page, slice_label, is_sub=False)
        cur = rec.glide(cur, sl_pt, steps=14)
        page.evaluate(f"window.__showcase.hoverInner('{act_id}')")
        rec.wait_static(500)
        page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, true)")
        rec.wait_animated(140)
        page.evaluate("window.__showcase.dismiss()")
        page.evaluate(f"window.__showcase.setCursor({cur[0]:.1f}, {cur[1]:.1f}, false)")
        page.evaluate(
            f"""window.__showcase.addConvertedFile({{
                id: {repr(new_id)}, fileName: {repr(new_name)}, typeLabel: {repr(new_type)},
                sizeLabel: {repr(new_size)}, sizeBytes: 4096, category: 'archive',
                badgeTitle: '', badgeSubtitle: '', payload: {{}}
            }})"""
        )
        rec.wait_animated(280)
        rec.wait_static(500)

    # 5. Quick peek of Audio & Ebook wheels
    peeks = [
        ("audio", "Ses • MP3 / FLAC / OGG / M4A / OPUS" if is_tr else "Audio • MP3 / FLAC / OGG / M4A / OPUS"),
        ("ebook", "E-Kitap • EPUB ↔ PDF / TXT / HTML" if is_tr else "E-Book • EPUB ↔ PDF / TXT / HTML"),
    ]
    peek_title = "OrbitConvert • Tüm Formatlar Tek Çarkta" if is_tr else "OrbitConvert • Every Format in One Wheel"
    for fid, label in peeks:
        page.evaluate(f"window.__showcase.setCaption({repr(peek_title)}, {repr(label)})")
        row_pt = get_row_target(page, fid)
        cur = rec.glide(cur, row_pt, steps=13)
        page.evaluate(f"window.__showcase.openFile('{fid}')")
        rec.wait_animated(300)
        rec.wait_static(700)
        page.evaluate("window.__showcase.dismiss()")
        rec.wait_static(200)

    end_t = "OrbitConvert • Açık Kaynak Windows Radyal Dönüştürücü" if is_tr else "OrbitConvert • Open-Source Windows Radial Converter"
    page.evaluate(f'window.__showcase.setCaption({repr(end_t)}, "Rust + Tauri v2 + FFmpeg + WinRT")')
    rec.wait_static(1000)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--lang", choices=["en", "tr"], default="en")
    args = parser.parse_args()
    lang = args.lang

    media_dir = ROOT / "docs" / "media" if lang == "tr" else ROOT / "docs" / "media" / "en"
    verify_dir = ROOT / "showcase" / f"verify_frames_{lang}"
    media_dir.mkdir(parents=True, exist_ok=True)
    verify_dir.mkdir(parents=True, exist_ok=True)

    vite_proc = subprocess.Popen(
        "npx vite preview --host 127.0.0.1 --port 1420 --strictPort",
        cwd=str(ROOT),
        shell=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        wait_for_server("http://127.0.0.1:1420")
        print(f"Vite preview server ready on :1420 (lang={lang})")

        with sync_playwright() as pw:
            browser = launch_browser(pw)

            # 1. Render 9 per-file-type studio cards
            ctx = browser.new_context(viewport={"width": 640, "height": 640}, device_scale_factor=2)
            page = ctx.new_page()
            for card_type, fname in CARDS:
                page.goto(f"http://127.0.0.1:1420/?showcase=card&type={card_type}&lang={lang}", wait_until="networkidle")
                page.wait_for_timeout(450)
                out_png = media_dir / fname
                page.screenshot(path=str(out_png))
                print(f"Captured {out_png.relative_to(ROOT)}")
            ctx.close()

            # 2. Compose 4x2 Showcase Grid
            build_showcase_grid(media_dir, lang)

            # 3. Record 1920x1080 interactive demo video via FFmpeg PNG pipe
            mp4_name = "orbitconvert-x-demo.mp4" if lang == "tr" else "orbitconvert-x-demo-en.mp4"
            gif_name = "orbitconvert-demo.gif" if lang == "tr" else "orbitconvert-demo-en.gif"
            mp4_out = media_dir / mp4_name
            vctx = browser.new_context(viewport={"width": 1920, "height": 1080})
            vpage = vctx.new_page()
            vpage.goto(f"http://127.0.0.1:1420/?showcase=demo&lang={lang}", wait_until="networkidle")
            rec = PipeRecorder(vpage, mp4_out, fps=30)
            try:
                choreograph_demo(vpage, rec, lang)
            finally:
                rec.close()
                vctx.close()
            print(f"Encoded X-ready MP4: {mp4_out}")

            # 4. Generate GitHub README GIF (<10MB)
            gif_out = media_dir / gif_name
            with tempfile.TemporaryDirectory() as vid_tmp:
                palette_path = Path(vid_tmp) / "palette.png"
                subprocess.run(
                    [
                        "ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
                        "-i", str(mp4_out),
                        "-vf", "fps=15,scale=960:-1:flags=lanczos,palettegen=stats_mode=diff",
                        str(palette_path),
                    ],
                    check=True,
                )
                subprocess.run(
                    [
                        "ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
                        "-i", str(mp4_out), "-i", str(palette_path),
                        "-lavfi", "fps=15,scale=960:-1:flags=lanczos[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=3",
                        str(gif_out),
                    ],
                    check=True,
                )
            print(f"Encoded GitHub GIF: {gif_out}")

            # 5. Extract 2 verification frames
            for idx, ts in enumerate(["00:00:02", "00:00:07"], start=1):
                subprocess.run(
                    [
                        "ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
                        "-ss", ts, "-i", str(mp4_out), "-frames:v", "1",
                        str(verify_dir / f"frame_{idx}.png"),
                    ],
                    check=True,
                )

            browser.close()
    finally:
        vite_proc.terminate()
        subprocess.run("taskkill /F /T /PID " + str(vite_proc.pid), shell=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    main()
