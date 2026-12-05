use async_trait::async_trait;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::converters::data_conv::{
    escape_html, html_or_text_to_pdf, html_to_plain_text, markdown_to_plain_text,
    wrap_html_document,
};
use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction,
};

pub struct EbookConverter;

#[async_trait]
impl Converter for EbookConverter {
    fn id(&self) -> &'static str {
        "ebook"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Ebook
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &["epub", "txt", "md"]
    }

    fn actions_for(&self, paths: &[PathBuf], _tools: &DetectedTools) -> Vec<RadialAction> {
        let mut actions = Vec::new();
        let exts: Vec<String> = paths
            .iter()
            .filter(|p| !p.is_dir())
            .filter_map(|p| p.extension().and_then(|e| e.to_str()))
            .map(|e| e.to_ascii_lowercase())
            .collect();

        if exts.is_empty() {
            return actions;
        }

        let has_epub = exts.iter().any(|e| e == "epub");
        let has_text_src = exts.iter().any(|e| e == "txt" || e == "md");

        if has_epub {
            actions.push(make_action("ebook_to_txt", "Metne Çevir (TXT)", "file-text", Some("txt"), true));
            actions.push(make_action("ebook_to_html", "HTML'e Çevir", "code", Some("html"), false));
            actions.push(make_action("ebook_to_pdf", "PDF'e Çevir", "file-text", Some("pdf"), true));
        }

        if has_text_src {
            actions.push(make_action("to_epub", "EPUB'a Çevir", "book-open", Some("epub"), false));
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
        let mut outputs = Vec::with_capacity(total);
        let action_label = match options.action_id.as_str() {
            "ebook_to_txt" => "Metne Çevir (TXT)",
            "ebook_to_html" => "HTML'e Çevir",
            "ebook_to_pdf" => "PDF'e Çevir",
            "to_epub" => "EPUB'a Çevir",
            _ => "E-Kitap Dönüşümü",
        }
        .to_string();

        for (idx, input) in inputs.iter().enumerate() {
            if !input.exists() || input.is_dir() {
                return Err(ConvertError::InvalidInput(format!(
                    "Geçersiz dosya: {}",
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
                    message: Some("E-kitap işleniyor...".into()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                },
            );

            let input_clone = input.clone();
            let options_clone = options.clone();
            let tools_clone = tools.clone();
            let out_path = tokio::task::spawn_blocking(move || {
                convert_single(&input_clone, &options_clone, &tools_clone)
            })
            .await
            .map_err(|e| ConvertError::Internal(format!("Görev hatası: {e}")))??;

            let output_size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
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

        Ok(outputs)
    }
}

fn make_action(
    id: &str,
    label: &str,
    icon: &str,
    target_ext: Option<&str>,
    is_primary: bool,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        category: FileCategory::Ebook,
        converter_id: "ebook".to_string(),
        is_primary,
        requires_tool: None,
        available: true,
        hint: None,
        sub_actions: Vec::new(),
    }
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
    let title = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("book");

    match options.action_id.as_str() {
        "to_epub" => {
            if ext != "txt" && ext != "md" {
                return Err(ConvertError::UnsupportedFormat(format!(
                    "EPUB dönüşümü için desteklenmeyen uzantı: .{ext}"
                )));
            }
            let raw = std::fs::read_to_string(input)?;
            let chapters = if ext == "md" {
                split_markdown_into_chapters(title, &raw)
            } else {
                split_text_into_chapters(title, &raw)
            };
            let out_path =
                resolve_output_path(input, "epub", options, OutputBehavior::AutoDedup)?;
            write_epub3_from_chapters(title, &chapters, &out_path)?;
            Ok(out_path)
        }
        "ebook_to_txt" | "ebook_to_html" | "ebook_to_pdf" => {
            if ext != "epub" {
                return Err(ConvertError::UnsupportedFormat(format!(
                    "Beklenen .epub, gelen .{ext}"
                )));
            }
            let (book_title, chapters) = read_epub_chapters(input)?;
            match options.action_id.as_str() {
                "ebook_to_txt" => {
                    let out_path =
                        resolve_output_path(input, "txt", options, OutputBehavior::AutoDedup)?;
                    let combined: Vec<String> = chapters
                        .iter()
                        .map(|(_, html)| html_to_plain_text(html))
                        .filter(|s| !s.is_empty())
                        .collect();
                    std::fs::write(&out_path, combined.join("\n\n---\n\n"))?;
                    Ok(out_path)
                }
                "ebook_to_html" => {
                    let out_path =
                        resolve_output_path(input, "html", options, OutputBehavior::AutoDedup)?;
                    let combined_body: String = chapters
                        .iter()
                        .map(|(_, html)| format!("<section>{}</section>", extract_html_body(html)))
                        .collect::<Vec<_>>()
                        .join("\n<hr/>\n");
                    let full = wrap_html_document(&book_title, &combined_body);
                    std::fs::write(&out_path, full)?;
                    Ok(out_path)
                }
                "ebook_to_pdf" => {
                    let out_path =
                        resolve_output_path(input, "pdf", options, OutputBehavior::AutoDedup)?;
                    let combined_body: String = chapters
                        .iter()
                        .map(|(_, html)| format!("<section>{}</section>", extract_html_body(html)))
                        .collect::<Vec<_>>()
                        .join("\n<hr/>\n");
                    let full_html = wrap_html_document(&book_title, &combined_body);
                    let plain: String = chapters
                        .iter()
                        .map(|(_, html)| html_to_plain_text(html))
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    html_or_text_to_pdf(&book_title, &full_html, &plain, &out_path, tools)?;
                    Ok(out_path)
                }
                _ => unreachable!(),
            }
        }
        other => Err(ConvertError::UnsupportedFormat(format!(
            "Bilinmeyen e-kitap aksiyonu: {other}"
        ))),
    }
}

fn split_markdown_into_chapters(default_title: &str, md: &str) -> Vec<(String, String)> {
    let mut chapters: Vec<(String, String)> = Vec::new();
    let mut current_title = default_title.to_string();
    let mut current_buf = String::new();

    for line in md.lines() {
        if let Some(heading) = line.strip_prefix("# ") {
            if !current_buf.trim().is_empty() {
                chapters.push((
                    current_title.clone(),
                    markdown_to_plain_text(&current_buf),
                ));
                current_buf.clear();
            }
            current_title = heading.trim().to_string();
        }
        current_buf.push_str(line);
        current_buf.push('\n');
    }

    if !current_buf.trim().is_empty() || chapters.is_empty() {
        chapters.push((current_title, markdown_to_plain_text(&current_buf)));
    }
    chapters
}

fn split_text_into_chapters(default_title: &str, text: &str) -> Vec<(String, String)> {
    const MAX_CHAPTER_CHARS: usize = 24_000;
    if text.len() <= MAX_CHAPTER_CHARS {
        return vec![(default_title.to_string(), text.to_string())];
    }

    let mut chapters = Vec::new();
    let mut chunk = String::new();
    let mut idx = 1usize;

    for para in text.split("\n\n") {
        if !chunk.is_empty() && chunk.len() + para.len() > MAX_CHAPTER_CHARS {
            chapters.push((format!("{default_title} - Bölüm {idx}"), chunk.clone()));
            chunk.clear();
            idx += 1;
        }
        if !chunk.is_empty() {
            chunk.push_str("\n\n");
        }
        chunk.push_str(para);
    }

    if !chunk.trim().is_empty() || chapters.is_empty() {
        chapters.push((format!("{default_title} - Bölüm {idx}"), chunk));
    }
    chapters
}

fn read_epub_chapters(path: &Path) -> Result<(String, Vec<(String, String)>), ConvertError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz EPUB arşivi: {e}")))?;

    let container_xml = read_zip_string(&mut archive, "META-INF/container.xml")?;
    let opf_path = if let Some(xml) = container_xml {
        let doc = roxmltree::Document::parse(&xml)
            .map_err(|e| ConvertError::InvalidInput(format!("container.xml hatası: {e}")))?;
        doc.descendants()
            .find(|n| n.has_tag_name("rootfile"))
            .and_then(|n| n.attribute("full-path"))
            .map(|s| s.to_string())
    } else {
        None
    };

    let opf_path = match opf_path {
        Some(p) => p,
        None => {
            // Fallback: find first .opf in archive
            let mut found = None;
            for i in 0..archive.len() {
                if let Ok(entry) = archive.by_index(i) {
                    if entry.name().ends_with(".opf") {
                        found = Some(entry.name().to_string());
                        break;
                    }
                }
            }
            found.ok_or_else(|| {
                ConvertError::InvalidInput("EPUB içinde OPF paketi bulunamadı".into())
            })?
        }
    };

    let opf_xml = read_zip_string(&mut archive, &opf_path)?
        .ok_or_else(|| ConvertError::InvalidInput(format!("OPF okunamadı: {opf_path}")))?;
    let opf_doc = roxmltree::Document::parse(&opf_xml)
        .map_err(|e| ConvertError::InvalidInput(format!("OPF XML hatası: {e}")))?;

    let title = opf_doc
        .descendants()
        .find(|n| n.tag_name().name() == "title")
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("EBook")
                .to_string()
        });

    let opf_dir = match opf_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => String::new(),
    };

    let mut manifest: HashMap<String, (String, String)> = HashMap::new();
    for item in opf_doc
        .descendants()
        .filter(|n| n.tag_name().name() == "item")
    {
        if let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) {
            let media_type = item.attribute("media-type").unwrap_or_default().to_string();
            let full_href = resolve_opf_href(&opf_dir, href);
            manifest.insert(id.to_string(), (full_href, media_type));
        }
    }

    let mut spine_paths = Vec::new();
    for itemref in opf_doc
        .descendants()
        .filter(|n| n.tag_name().name() == "itemref")
    {
        if let Some(idref) = itemref.attribute("idref") {
            if let Some((href, media)) = manifest.get(idref) {
                if media.is_empty()
                    || media.contains("html")
                    || href.ends_with(".xhtml")
                    || href.ends_with(".html")
                {
                    spine_paths.push(href.clone());
                }
            }
        }
    }

    if spine_paths.is_empty() {
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                let name = entry.name().to_string();
                if (name.ends_with(".xhtml") || name.ends_with(".html"))
                    && !name.ends_with("nav.xhtml")
                {
                    spine_paths.push(name);
                }
            }
        }
        spine_paths.sort();
    }

    let mut chapters = Vec::new();
    for (idx, chapter_path) in spine_paths.iter().enumerate() {
        if let Some(content) = read_zip_string(&mut archive, chapter_path)? {
            chapters.push((format!("Chapter {}", idx + 1), content));
        }
    }

    if chapters.is_empty() {
        return Err(ConvertError::InvalidInput(
            "EPUB içinde okunabilir bölüm bulunamadı".into(),
        ));
    }

    Ok((title, chapters))
}

fn read_zip_string(
    archive: &mut ZipArchive<File>,
    name: &str,
) -> Result<Option<String>, ConvertError> {
    let normalized = name.trim_start_matches("./");
    match archive.by_name(normalized) {
        Ok(mut f) => {
            let mut buf = String::new();
            f.read_to_string(&mut buf).map_err(|e| {
                ConvertError::InvalidInput(format!("ZIP girdisi UTF-8 değil ({normalized}): {e}"))
            })?;
            Ok(Some(buf))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(e) => Err(ConvertError::Io(format!("EPUB okuma hatası: {e}"))),
    }
}

fn resolve_opf_href(opf_dir: &str, href: &str) -> String {
    let decoded = href.replace("%20", " ");
    let joined = if opf_dir.is_empty() {
        decoded
    } else {
        format!("{opf_dir}{decoded}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn extract_html_body(html: &str) -> String {
    let re = regex::Regex::new(r"(?is)<body[^>]*>(.*?)</body>").expect("valid regex");
    if let Some(cap) = re.captures(html) {
        return cap[1].to_string();
    }
    html.to_string()
}

/// Pure-Rust EPUB3 writer. Produces a valid EPUB3 archive with uncompressed `mimetype` first,
/// `META-INF/container.xml`, `OEBPS/content.opf`, `OEBPS/nav.xhtml`, `OEBPS/toc.ncx`, and XHTML chapters.
pub(crate) fn write_epub3_from_chapters(
    title: &str,
    chapters: &[(String, String)],
    output_path: &Path,
) -> Result<(), ConvertError> {
    if chapters.is_empty() {
        return Err(ConvertError::InvalidInput(
            "EPUB oluşturmak için en az bir bölüm gerekli".into(),
        ));
    }
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file = File::create(output_path)?;
    let mut zip = ZipWriter::new(file);

    // EPUB spec requires `mimetype` as the first entry, uncompressed (Stored).
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)
        .map_err(|e| ConvertError::Io(format!("EPUB mimetype yazılamadı: {e}")))?;
    zip.write_all(b"application/epub+zip")?;

    zip.start_file("META-INF/container.xml", deflated)
        .map_err(|e| ConvertError::Io(format!("EPUB container.xml hatası: {e}")))?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#,
    )?;

    zip.start_file("OEBPS/style.css", deflated)
        .map_err(|e| ConvertError::Io(format!("EPUB style.css hatası: {e}")))?;
    zip.write_all(
        b"body { font-family: Georgia, serif; line-height: 1.65; margin: 1.2em; }\nh1 { font-size: 1.4em; margin-bottom: 0.8em; }\np { margin: 0 0 0.8em 0; }\n",
    )?;

    let mut manifest_items = String::new();
    let mut spine_items = String::new();
    let mut nav_items = String::new();
    let mut ncx_points = String::new();

    for (idx, (ch_title, ch_text)) in chapters.iter().enumerate() {
        let num = idx + 1;
        let filename = format!("chapter_{num}.xhtml");
        let item_id = format!("ch{num}");
        let escaped_ch_title = escape_html(ch_title);

        let mut paragraphs_html = String::new();
        for para in ch_text.split("\n\n") {
            let trimmed = para.trim();
            if !trimmed.is_empty() {
                let escaped = escape_html(trimmed).replace('\n', "<br/>\n");
                paragraphs_html.push_str(&format!("    <p>{escaped}</p>\n"));
            }
        }
        if paragraphs_html.is_empty() {
            paragraphs_html.push_str("    <p></p>\n");
        }

        let xhtml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="tr" lang="tr">
<head>
  <meta charset="utf-8"/>
  <title>{escaped_ch_title}</title>
  <link rel="stylesheet" type="text/css" href="style.css"/>
</head>
<body>
  <section>
    <h1>{escaped_ch_title}</h1>
{paragraphs_html}  </section>
</body>
</html>
"#
        );

        zip.start_file(format!("OEBPS/{filename}"), deflated)
            .map_err(|e| ConvertError::Io(format!("EPUB bölüm yazma hatası: {e}")))?;
        zip.write_all(xhtml.as_bytes())?;

        manifest_items.push_str(&format!(
            "    <item id=\"{item_id}\" href=\"{filename}\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine_items.push_str(&format!("    <itemref idref=\"{item_id}\"/>\n"));
        nav_items.push_str(&format!(
            "        <li><a href=\"{filename}\">{escaped_ch_title}</a></li>\n"
        ));
        ncx_points.push_str(&format!(
            "    <navPoint id=\"navPoint-{num}\" playOrder=\"{num}\"><navLabel><text>{escaped_ch_title}</text></navLabel><content src=\"{filename}\"/></navPoint>\n"
        ));
    }

    let escaped_title = escape_html(title);
    let book_uuid = uuid::Uuid::new_v4();
    let modified = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");

    let nav_xhtml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="tr" lang="tr">
<head>
  <meta charset="utf-8"/>
  <title>{escaped_title}</title>
</head>
<body>
  <nav epub:type="toc" id="toc">
    <h1>İçindekiler</h1>
    <ol>
{nav_items}    </ol>
  </nav>
</body>
</html>
"#
    );
    zip.start_file("OEBPS/nav.xhtml", deflated)
        .map_err(|e| ConvertError::Io(format!("EPUB nav.xhtml hatası: {e}")))?;
    zip.write_all(nav_xhtml.as_bytes())?;

    let toc_ncx = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="urn:uuid:{book_uuid}"/>
  </head>
  <docTitle><text>{escaped_title}</text></docTitle>
  <navMap>
{ncx_points}  </navMap>
</ncx>
"#
    );
    zip.start_file("OEBPS/toc.ncx", deflated)
        .map_err(|e| ConvertError::Io(format!("EPUB toc.ncx hatası: {e}")))?;
    zip.write_all(toc_ncx.as_bytes())?;

    let content_opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="BookId">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="BookId">urn:uuid:{book_uuid}</dc:identifier>
    <dc:title>{escaped_title}</dc:title>
    <dc:language>tr</dc:language>
    <meta property="dcterms:modified">{modified}</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
{manifest_items}  </manifest>
  <spine toc="ncx">
{spine_items}  </spine>
</package>
"#
    );
    zip.start_file("OEBPS/content.opf", deflated)
        .map_err(|e| ConvertError::Io(format!("EPUB content.opf hatası: {e}")))?;
    zip.write_all(content_opf.as_bytes())?;

    zip.finish()
        .map_err(|e| ConvertError::Io(format!("EPUB arşivi kapatılamadı: {e}")))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "orbitconvert_ebook_test_{name}_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn md_to_epub3_and_back_to_txt_html_pdf() {
        let dir = temp_workspace("roundtrip");
        let md_path = dir.join("story.md");
        std::fs::write(
            &md_path,
            "# Birinci Bölüm\n\nGüneş doğarken yolcular yola çıktı.\n\n# İkinci Bölüm\n\nDağların ardında eski bir kütüphane vardı.\n",
        )
        .unwrap();

        let conv = EbookConverter;
        let tools = DetectedTools::default();
        let (tx, _rx) = unbounded_channel();

        // MD -> EPUB
        let epub_outs = conv
            .convert(
                &[md_path],
                &ConvertOptions {
                    action_id: "to_epub".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(epub_outs[0].extension().unwrap(), "epub");

        // Verify EPUB3 mimetype is first entry and Stored
        {
            let file = File::open(&epub_outs[0]).unwrap();
            let mut za = ZipArchive::new(file).unwrap();
            let first = za.by_index(0).unwrap();
            assert_eq!(first.name(), "mimetype");
            assert_eq!(first.compression(), CompressionMethod::Stored);
        }

        // EPUB -> TXT
        let txt_outs = conv
            .convert(
                &epub_outs,
                &ConvertOptions {
                    action_id: "ebook_to_txt".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let txt = std::fs::read_to_string(&txt_outs[0]).unwrap();
        assert!(txt.contains("Birinci Bölüm"));
        assert!(txt.contains("İkinci Bölüm"));
        assert!(txt.contains("kütüphane"));

        // EPUB -> HTML
        let html_outs = conv
            .convert(
                &epub_outs,
                &ConvertOptions {
                    action_id: "ebook_to_html".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let html = std::fs::read_to_string(&html_outs[0]).unwrap();
        assert!(html.contains("<section>"));
        assert!(html.contains("yolcular"));

        // EPUB -> PDF
        let pdf_outs = conv
            .convert(
                &epub_outs,
                &ConvertOptions {
                    action_id: "ebook_to_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let pdf_bytes = std::fs::read(&pdf_outs[0]).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
