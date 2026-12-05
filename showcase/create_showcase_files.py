import json
import os
import struct
import subprocess
import zlib
import zipfile
from pathlib import Path

BASE = Path(r"c:\Users\Korhan\Desktop\AG Korhan\Converter\showcase\files")
BASE.mkdir(parents=True, exist_ok=True)


def run_ffmpeg(args: list[str]) -> None:
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", *args],
        check=True,
    )


def create_banner_png() -> None:
    out = BASE / "banner_art.png"
    # Rich obsidian-to-cyan/violet gradient banner via ffmpeg
    run_ffmpeg(
        [
            "-f",
            "lavfi",
            "-i",
            "gradients=s=1280x720:c0=0x0B1020:c1=0x1E1B4B:c2=0x0EA5E9:c3=0x8B5CF6:duration=0.1:speed=0.5",
            "-frames:v",
            "1",
            str(out),
        ]
    )


def create_svg_logo() -> None:
    svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <defs>
    <linearGradient id="g" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#38BDF8"/>
      <stop offset="50%" stop-color="#6366F1"/>
      <stop offset="100%" stop-color="#A855F7"/>
    </linearGradient>
  </defs>
  <rect width="256" height="256" rx="56" fill="#0D1017"/>
  <circle cx="128" cy="128" r="78" fill="none" stroke="url(#g)" stroke-width="18" stroke-dasharray="90 18"/>
  <circle cx="128" cy="128" r="34" fill="url(#g)"/>
  <circle cx="192" cy="72" r="14" fill="#38BDF8"/>
</svg>
"""
    (BASE / "orbit_logo.svg").write_text(svg, encoding="utf-8")


def create_demo_mp4() -> None:
    out = BASE / "demo_clip.mp4"
    run_ffmpeg(
        [
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=960x540:rate=30:duration=2.5",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "20",
            str(out),
        ]
    )


def create_ambient_wav() -> None:
    out = BASE / "ambient_loop.wav"
    run_ffmpeg(
        [
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=2.0",
            "-ac",
            "2",
            str(out),
        ]
    )


def create_valid_pdf() -> None:
    # Minimal valid 2-page PDF with real text streams
    objects: list[bytes] = []
    objects.append(b"<< /Type /Catalog /Pages 2 0 R >>")
    objects.append(b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>")
    objects.append(
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R /Resources << /Font << /F1 7 0 R >> >> >>"
    )
    objects.append(
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>"
    )
    stream1 = b"BT /F1 24 Tf 72 700 Td (OrbitConvert Annual Showcase) Tj 0 -36 Td /F1 14 Tf (Page 1 - Native Windows Radial Converter) Tj ET"
    objects.append(
        f"<< /Length {len(stream1)} >>\nstream\n".encode("ascii")
        + stream1
        + b"\nendstream"
    )
    stream2 = b"BT /F1 22 Tf 72 700 Td (Page 2 - Pure Rust & WinRT PDF Engine) Tj 0 -32 Td /F1 13 Tf (Split, Merge, Compress, PNG/JPG Export) Tj ET"
    objects.append(
        f"<< /Length {len(stream2)} >>\nstream\n".encode("ascii")
        + stream2
        + b"\nendstream"
    )
    objects.append(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")

    buf = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for i, obj in enumerate(objects, start=1):
        offsets.append(len(buf))
        buf.extend(f"{i} 0 obj\n".encode("ascii"))
        buf.extend(obj)
        buf.extend(b"\nendobj\n")

    xref_pos = len(buf)
    buf.extend(f"xref\n0 {len(objects) + 1}\n".encode("ascii"))
    buf.extend(b"0000000000 65535 f \n")
    for off in offsets[1:]:
        buf.extend(f"{off:010d} 00000 n \n".encode("ascii"))
    buf.extend(
        f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n".encode(
            "ascii"
        )
    )
    (BASE / "annual_report.pdf").write_bytes(bytes(buf))


def create_json() -> None:
    data = {
        "app": "OrbitConvert",
        "version": "0.1.0",
        "theme": "obsidianGlass",
        "hotkey": "Ctrl+Shift+LeftClick",
        "engines": ["PureRust", "WinRT", "FFmpeg"],
        "metrics": {"startupMs": 42, "memoryMb": 29},
    }
    (BASE / "app_settings.json").write_text(
        json.dumps(data, indent=2), encoding="utf-8"
    )


def create_markdown() -> None:
    md = """# OrbitConvert Release Notes

- **Ctrl + Shift + Click** opens a 2-tier Obsidian Glass radial menu around your cursor.
- Supports **8 converter modules**: Image, Video/Codec/GIF, Audio, PDF, Archive, Data, EPUB, Office.
- Zero-dependency Pure Rust + Windows Native engines, with FFmpeg acceleration.
"""
    (BASE / "release_notes.md").write_text(md, encoding="utf-8")


def create_epub() -> None:
    out = BASE / "starlight_tale.epub"
    container_xml = """<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"""
    content_opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="bookid" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="bookid">urn:uuid:11111111-2222-3333-4444-555555555555</dc:identifier>
    <dc:title>Starlight Tale</dc:title>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="ch1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"""
    chapter1 = """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title></head>
<body><h1>Chapter 1: Into the Orbit</h1><p>A radial wheel spun beneath the stars.</p></body>
</html>"""
    with zipfile.ZipFile(out, "w") as zf:
        zf.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        zf.writestr("META-INF/container.xml", container_xml, compress_type=zipfile.ZIP_DEFLATED)
        zf.writestr("OEBPS/content.opf", content_opf, compress_type=zipfile.ZIP_DEFLATED)
        zf.writestr("OEBPS/chapter1.xhtml", chapter1, compress_type=zipfile.ZIP_DEFLATED)


def create_folder_and_zip() -> None:
    folder = BASE / "brand_assets"
    folder.mkdir(exist_ok=True)
    (folder / "palette.txt").write_text(
        "Obsidian: #0D1017\nCyan: #38BDF8\nViolet: #A855F7\n", encoding="utf-8"
    )
    (folder / "badge.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><circle cx="32" cy="32" r="28" fill="#38BDF8"/></svg>',
        encoding="utf-8",
    )

    with zipfile.ZipFile(BASE / "release_bundle.zip", "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("README.txt", "OrbitConvert Release Bundle v0.1.0\n")
        zf.writestr("manifest.json", '{"package":"orbit-convert","arch":"x64"}\n')


def create_docx() -> None:
    out = BASE / "proposal.docx"
    content_types = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"""
    rels = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"""
    doc = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>OrbitConvert Office Proposal</w:t></w:r></w:p></w:body>
</w:document>"""
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("[Content_Types].xml", content_types)
        zf.writestr("_rels/.rels", rels)
        zf.writestr("word/document.xml", doc)


if __name__ == "__main__":
    create_banner_png()
    create_svg_logo()
    create_demo_mp4()
    create_ambient_wav()
    create_valid_pdf()
    create_json()
    create_markdown()
    create_epub()
    create_folder_and_zip()
    create_docx()
    print("Created showcase files:")
    for p in sorted(BASE.iterdir()):
        print(" -", p.name)
