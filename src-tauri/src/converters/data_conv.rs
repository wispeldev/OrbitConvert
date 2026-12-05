use async_trait::async_trait;
use pulldown_cmark::{html as cm_html, Options as CmOptions, Parser as CmParser};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::converters::{emit_progress, resolve_output_path, Converter};
use crate::types::{
    ConvertError, ConvertOptions, DetectedTools, FileCategory, OutputBehavior, ProgressSender,
    ProgressStatus, ProgressUpdate, RadialAction,
};

pub struct DataConverter;

const STRUCTURED_EXTS: &[&str] = &["json", "yaml", "yml", "toml", "csv"];
const MARKUP_EXTS: &[&str] = &["md", "markdown", "html", "htm", "txt"];

#[async_trait]
impl Converter for DataConverter {
    fn id(&self) -> &'static str {
        "data"
    }

    fn category(&self) -> FileCategory {
        FileCategory::Data
    }

    fn supported_inputs(&self) -> &'static [&'static str] {
        &[
            "json", "yaml", "yml", "toml", "csv", "md", "markdown", "html", "htm", "txt",
        ]
    }

    fn actions_for(&self, paths: &[PathBuf], tools: &DetectedTools) -> Vec<RadialAction> {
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

        let has_structured = exts.iter().any(|e| STRUCTURED_EXTS.contains(&e.as_str()));
        let has_md = exts.iter().any(|e| e == "md" || e == "markdown");
        let has_html = exts.iter().any(|e| e == "html" || e == "htm");
        let has_txt = exts.iter().any(|e| e == "txt");

        if has_structured {
            let all_json = exts.iter().all(|e| e == "json");
            let all_yaml = exts.iter().all(|e| e == "yaml" || e == "yml");
            let all_toml = exts.iter().all(|e| e == "toml");
            let all_csv = exts.iter().all(|e| e == "csv");

            if !all_json {
                actions.push(make_action("data_to_json", "JSON'a Çevir", "braces", Some("json"), true, None));
            }
            if !all_yaml {
                actions.push(make_action("data_to_yaml", "YAML'a Çevir", "file-code", Some("yaml"), true, None));
            }
            if !all_toml {
                actions.push(make_action("data_to_toml", "TOML'a Çevir", "settings", Some("toml"), false, None));
            }
            if !all_csv {
                actions.push(make_action("data_to_csv", "CSV'ye Çevir", "table", Some("csv"), false, None));
            }
        }

        if has_md {
            actions.push(make_action("md_to_html", "HTML'e Çevir", "code", Some("html"), true, None));
        }

        if has_html {
            actions.push(make_action("html_to_md", "Markdown'a Çevir", "file-text", Some("md"), true, None));
        }

        if has_txt {
            actions.push(make_action("txt_to_html", "HTML'e Çevir", "code", Some("html"), false, None));
            actions.push(make_action("txt_to_md", "Markdown'a Çevir", "file-text", Some("md"), false, None));
        }

        if has_md || has_html || has_txt {
            let pdf_hint = if tools.msedge.installed {
                Some("Edge Headless + Saf Rust PDF".to_string())
            } else {
                Some("Saf Rust PDF".to_string())
            };
            actions.push(make_action("doc_to_pdf", "PDF'e Çevir", "file-text", Some("pdf"), true, pdf_hint));
        }

        if has_md || has_html {
            actions.push(make_action("doc_to_txt", "Metne Çevir (TXT)", "align-left", Some("txt"), false, None));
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
        let action_label = action_display_name(&options.action_id).to_string();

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
                    message: Some("Dönüştürülüyor...".into()),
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
    hint: Option<String>,
) -> RadialAction {
    RadialAction {
        id: id.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        target_ext: target_ext.map(|s| s.to_string()),
        category: FileCategory::Data,
        converter_id: "data".to_string(),
        is_primary,
        requires_tool: None,
        available: true,
        hint,
        sub_actions: Vec::new(),
    }
}

fn action_display_name(action_id: &str) -> &str {
    match action_id {
        "data_to_json" => "JSON'a Çevir",
        "data_to_yaml" => "YAML'a Çevir",
        "data_to_toml" => "TOML'a Çevir",
        "data_to_csv" => "CSV'ye Çevir",
        "md_to_html" | "txt_to_html" => "HTML'e Çevir",
        "html_to_md" | "txt_to_md" => "Markdown'a Çevir",
        "doc_to_pdf" => "PDF'e Çevir",
        "doc_to_txt" => "Metne Çevir (TXT)",
        _ => "Veri Dönüşümü",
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

    let raw = std::fs::read_to_string(input)?;
    let title = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");

    let target_ext = match options.action_id.as_str() {
        "data_to_json" => "json",
        "data_to_yaml" => "yaml",
        "data_to_toml" => "toml",
        "data_to_csv" => "csv",
        "md_to_html" | "txt_to_html" => "html",
        "html_to_md" | "txt_to_md" => "md",
        "doc_to_pdf" => "pdf",
        "doc_to_txt" => "txt",
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "Bilinmeyen veri dönüşüm aksiyonu: {other}"
            )))
        }
    };

    let out_path = resolve_output_path(input, target_ext, options, OutputBehavior::AutoDedup)?;

    if STRUCTURED_EXTS.contains(&ext.as_str()) {
        let value = parse_structured(&ext, &raw)?;
        let formatted = serialize_structured(target_ext, &value)?;
        std::fs::write(&out_path, formatted)?;
        return Ok(out_path);
    }

    if !MARKUP_EXTS.contains(&ext.as_str()) {
        return Err(ConvertError::UnsupportedFormat(format!(
            "Desteklenmeyen dosya uzantısı: .{ext}"
        )));
    }

    match options.action_id.as_str() {
        "md_to_html" => {
            let html = markdown_to_full_html(title, &raw);
            std::fs::write(&out_path, html)?;
        }
        "txt_to_html" => {
            let html = text_to_full_html(title, &raw);
            std::fs::write(&out_path, html)?;
        }
        "html_to_md" => {
            let md = htmd::convert(&raw).map_err(|e| {
                ConvertError::ConversionFailed(format!("HTML → Markdown hatası: {e}"))
            })?;
            std::fs::write(&out_path, md)?;
        }
        "txt_to_md" => {
            let md = format!("# {title}\n\n{raw}");
            std::fs::write(&out_path, md)?;
        }
        "doc_to_txt" => {
            let plain = match ext.as_str() {
                "html" | "htm" => html_to_plain_text(&raw),
                "md" | "markdown" => markdown_to_plain_text(&raw),
                _ => raw,
            };
            std::fs::write(&out_path, plain)?;
        }
        "doc_to_pdf" => {
            let (html_doc, plain_text) = match ext.as_str() {
                "md" | "markdown" => (
                    markdown_to_full_html(title, &raw),
                    markdown_to_plain_text(&raw),
                ),
                "html" | "htm" => (raw.clone(), html_to_plain_text(&raw)),
                _ => (text_to_full_html(title, &raw), raw.clone()),
            };
            html_or_text_to_pdf(title, &html_doc, &plain_text, &out_path, tools)?;
        }
        other => {
            return Err(ConvertError::UnsupportedFormat(format!(
                "'{ext}' için desteklenmeyen aksiyon: {other}"
            )))
        }
    }

    Ok(out_path)
}

fn parse_structured(ext: &str, raw: &str) -> Result<Value, ConvertError> {
    match ext {
        "json" => serde_json::from_str(raw)
            .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz JSON: {e}"))),
        "yaml" | "yml" => serde_yaml::from_str(raw)
            .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz YAML: {e}"))),
        "toml" => {
            let tv: toml::Value = toml::from_str(raw)
                .map_err(|e| ConvertError::InvalidInput(format!("Geçersiz TOML: {e}")))?;
            serde_json::to_value(tv)
                .map_err(|e| ConvertError::ConversionFailed(format!("TOML dönüşüm hatası: {e}")))
        }
        "csv" => parse_csv_to_json(raw),
        _ => Err(ConvertError::UnsupportedFormat(format!(
            "Desteklenmeyen yapısal format: {ext}"
        ))),
    }
}

fn parse_csv_to_json(raw: &str) -> Result<Value, ConvertError> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(raw.as_bytes());

    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| ConvertError::InvalidInput(format!("CSV başlık hatası: {e}")))?
        .iter()
        .map(|h| h.to_string())
        .collect();

    let mut rows = Vec::new();
    for result in rdr.records() {
        let record =
            result.map_err(|e| ConvertError::InvalidInput(format!("CSV satır hatası: {e}")))?;
        let mut obj = Map::new();
        for (idx, field) in record.iter().enumerate() {
            let key = headers
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("col_{idx}"));
            obj.insert(key, parse_csv_scalar(field));
        }
        rows.push(Value::Object(obj));
    }
    Ok(Value::Array(rows))
}

fn parse_csv_scalar(field: &str) -> Value {
    let trimmed = field.trim();
    if trimmed.is_empty() {
        return Value::String(String::new());
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    // Preserve leading-zero identifiers like "007" as strings
    let has_leading_zero = trimmed.len() > 1
        && trimmed.starts_with('0')
        && !trimmed.starts_with("0.")
        && trimmed.chars().all(|c| c.is_ascii_digit());
    if !has_leading_zero {
        if let Ok(i) = trimmed.parse::<i64>() {
            return Value::Number(i.into());
        }
        if let Ok(f) = trimmed.parse::<f64>() {
            if let Some(n) = serde_json::Number::from_f64(f) {
                return Value::Number(n);
            }
        }
    }
    Value::String(field.to_string())
}

fn serialize_structured(target_ext: &str, value: &Value) -> Result<String, ConvertError> {
    match target_ext {
        "json" => serde_json::to_string_pretty(value)
            .map_err(|e| ConvertError::ConversionFailed(format!("JSON yazma hatası: {e}"))),
        "yaml" | "yml" => serde_yaml::to_string(value)
            .map_err(|e| ConvertError::ConversionFailed(format!("YAML yazma hatası: {e}"))),
        "toml" => {
            let sanitized = strip_nulls_for_toml(value);
            let root = match sanitized {
                Value::Object(map) => Value::Object(map),
                other => {
                    let mut wrapper = Map::new();
                    wrapper.insert("items".to_string(), other);
                    Value::Object(wrapper)
                }
            };
            toml::to_string_pretty(&root)
                .map_err(|e| ConvertError::ConversionFailed(format!("TOML yazma hatası: {e}")))
        }
        "csv" => serialize_json_to_csv(value),
        _ => Err(ConvertError::UnsupportedFormat(format!(
            "Desteklenmeyen hedef format: {target_ext}"
        ))),
    }
}

fn strip_nulls_for_toml(value: &Value) -> Value {
    match value {
        Value::Null => Value::String(String::new()),
        Value::Array(arr) => Value::Array(arr.iter().map(strip_nulls_for_toml).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                if !v.is_null() {
                    out.insert(k.clone(), strip_nulls_for_toml(v));
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn serialize_json_to_csv(value: &Value) -> Result<String, ConvertError> {
    let rows: Vec<Map<String, Value>> = match value {
        Value::Array(arr) => arr
            .iter()
            .map(|item| match item {
                Value::Object(m) => m.clone(),
                other => {
                    let mut m = Map::new();
                    m.insert("value".to_string(), other.clone());
                    m
                }
            })
            .collect(),
        Value::Object(map) => {
            if map.len() == 1 {
                if let Some(Value::Array(arr)) = map.values().next() {
                    return serialize_json_to_csv(&Value::Array(arr.clone()));
                }
            }
            vec![map.clone()]
        }
        other => {
            let mut m = Map::new();
            m.insert("value".to_string(), other.clone());
            vec![m]
        }
    };

    if rows.is_empty() {
        return Ok(String::new());
    }

    let mut header_set = BTreeSet::new();
    let mut headers = Vec::new();
    for row in &rows {
        for key in row.keys() {
            if header_set.insert(key.clone()) {
                headers.push(key.clone());
            }
        }
    }

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(&headers)
        .map_err(|e| ConvertError::ConversionFailed(format!("CSV başlık yazma hatası: {e}")))?;

    for row in &rows {
        let record: Vec<String> = headers
            .iter()
            .map(|h| match row.get(h) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s.clone(),
                Some(Value::Bool(b)) => b.to_string(),
                Some(Value::Number(n)) => n.to_string(),
                Some(other) => other.to_string(),
            })
            .collect();
        wtr.write_record(&record)
            .map_err(|e| ConvertError::ConversionFailed(format!("CSV satır yazma hatası: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| ConvertError::ConversionFailed(format!("CSV bitirme hatası: {e}")))?;
    String::from_utf8(bytes)
        .map_err(|e| ConvertError::ConversionFailed(format!("CSV UTF-8 hatası: {e}")))
}

pub(crate) fn markdown_to_full_html(title: &str, markdown: &str) -> String {
    let mut opts = CmOptions::empty();
    opts.insert(CmOptions::ENABLE_TABLES);
    opts.insert(CmOptions::ENABLE_STRIKETHROUGH);
    opts.insert(CmOptions::ENABLE_TASKLISTS);
    opts.insert(CmOptions::ENABLE_FOOTNOTES);

    let parser = CmParser::new_ext(markdown, opts);
    let mut body = String::new();
    cm_html::push_html(&mut body, parser);

    wrap_html_document(title, &body)
}

pub(crate) fn text_to_full_html(title: &str, text: &str) -> String {
    let mut body = String::new();
    for para in text.split("\n\n") {
        let escaped = escape_html(para.trim_end());
        let with_br = escaped.replace('\n', "<br/>\n");
        body.push_str(&format!("<p>{with_br}</p>\n"));
    }
    wrap_html_document(title, &body)
}

pub(crate) fn wrap_html_document(title: &str, body_html: &str) -> String {
    let escaped_title = escape_html(title);
    format!(
        r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>{escaped_title}</title>
<style>
  body {{ font-family: "Segoe UI", system-ui, -apple-system, sans-serif; line-height: 1.65; color: #1f2937; max-width: 820px; margin: 2.5rem auto; padding: 0 1.5rem; }}
  h1, h2, h3 {{ color: #111827; margin-top: 1.6em; }}
  pre, code {{ font-family: Consolas, "Cascadia Code", monospace; background: #f3f4f6; border-radius: 4px; }}
  pre {{ padding: 1rem; overflow-x: auto; }}
  code {{ padding: 0.15rem 0.35rem; }}
  blockquote {{ border-left: 3px solid #6366f1; margin: 1rem 0; padding-left: 1rem; color: #4b5563; }}
  table {{ border-collapse: collapse; width: 100%; margin: 1rem 0; }}
  th, td {{ border: 1px solid #d1d5db; padding: 0.5rem 0.75rem; text-align: left; }}
  th {{ background: #f9fafb; }}
</style>
</head>
<body>
{body_html}
</body>
</html>
"#
    )
}

pub(crate) fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(crate) fn html_to_plain_text(html: &str) -> String {
    // Strip <script> and <style> blocks first, then use htmd or tag stripping
    let re_script = regex::Regex::new(r"(?is)<(script|style|head)[^>]*>.*?</(script|style|head)>")
        .expect("valid regex");
    let cleaned = re_script.replace_all(html, "");
    let re_block = regex::Regex::new(r"(?i)</?(p|div|br|h[1-6]|li|tr|blockquote|hr)[^>]*>")
        .expect("valid regex");
    let with_breaks = re_block.replace_all(&cleaned, "\n");
    let re_tags = regex::Regex::new(r"<[^>]+>").expect("valid regex");
    let stripped = re_tags.replace_all(&with_breaks, "");
    let decoded = decode_basic_entities(&stripped);

    let re_multi_nl = regex::Regex::new(r"\n{3,}").expect("valid regex");
    re_multi_nl
        .replace_all(decoded.trim(), "\n\n")
        .trim()
        .to_string()
}

pub(crate) fn markdown_to_plain_text(markdown: &str) -> String {
    let mut html_out = String::new();
    let parser = CmParser::new(markdown);
    cm_html::push_html(&mut html_out, parser);
    html_to_plain_text(&html_out)
}

fn decode_basic_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

pub(crate) fn html_or_text_to_pdf(
    title: &str,
    html_doc: &str,
    plain_text: &str,
    out_path: &Path,
    tools: &DetectedTools,
) -> Result<(), ConvertError> {
    if tools.msedge.installed {
        if let Some(edge_path) = &tools.msedge.path {
            if try_edge_print_to_pdf(edge_path, html_doc, out_path).is_ok() {
                return Ok(());
            }
        }
    }
    render_text_to_pdf(title, plain_text, out_path)
}

fn try_edge_print_to_pdf(edge_path: &str, html_doc: &str, out_path: &Path) -> Result<(), ConvertError> {
    let temp_dir = std::env::temp_dir().join(format!("orbitconvert_edge_{}", uuid::Uuid::new_v4()));
    let profile_dir = temp_dir.join("profile");
    std::fs::create_dir_all(&profile_dir)?;
    let html_file = temp_dir.join("render.html");
    std::fs::write(&html_file, html_doc)?;

    let abs_html = std::fs::canonicalize(&html_file).unwrap_or(html_file.clone());
    let abs_out = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        std::env::current_dir()?.join(out_path)
    };

    let mut cmd = std::process::Command::new(edge_path);
    cmd.args([
        "--headless",
        "--disable-gpu",
        "--no-sandbox",
        "--print-to-pdf-no-header",
        &format!("--user-data-dir={}", profile_dir.display()),
        &format!("--print-to-pdf={}", abs_out.display()),
        &format!("file:///{}", abs_html.to_string_lossy().replace('\\', "/")),
    ]);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let status = cmd.status();
    let _ = std::fs::remove_dir_all(&temp_dir);

    match status {
        Ok(s) if s.success() && out_path.exists() && std::fs::metadata(out_path).map(|m| m.len() > 0).unwrap_or(false) => Ok(()),
        Ok(s) => Err(ConvertError::ConversionFailed(format!(
            "Edge PDF çıktısı başarısız (kod: {:?})",
            s.code()
        ))),
        Err(e) => Err(ConvertError::ConversionFailed(format!(
            "Edge başlatılamadı: {e}"
        ))),
    }
}

/// Pure-Rust multi-page A4 text-to-PDF renderer using `printpdf`, loading a Unicode system font
/// when available so Turkish characters render faithfully, with a `BuiltinFont::Helvetica` fallback.
pub(crate) fn render_text_to_pdf(
    title: &str,
    text: &str,
    out_path: &Path,
) -> Result<(), ConvertError> {
    use printpdf::{BuiltinFont, IndirectFontRef, Mm, PdfDocument};

    let page_w = Mm(210.0);
    let page_h = Mm(297.0);
    let margin_x = Mm(18.0);
    let top_y = 277.0_f32;
    let bottom_y = 18.0_f32;
    let font_size = 10.5_f32;
    let line_height_mm = 5.2_f32;
    let max_chars_per_line = 86_usize;

    let (doc, first_page, first_layer) = PdfDocument::new(title, page_w, page_h, "Layer 1");

    let (font_ref, is_unicode): (IndirectFontRef, bool) = load_system_ttf_font(&doc)
        .map(|f| (f, true))
        .unwrap_or_else(|| {
            let f = doc
                .add_builtin_font(BuiltinFont::Helvetica)
                .expect("Builtin Helvetica font");
            (f, false)
        });

    let prepared_text = if is_unicode {
        text.to_string()
    } else {
        transliterate_to_winansi(text)
    };

    let wrapped_lines = wrap_text_lines(&prepared_text, max_chars_per_line);
    let mut current_layer = doc.get_page(first_page).get_layer(first_layer);
    let mut cursor_y = top_y;

    for line in wrapped_lines {
        if cursor_y < bottom_y {
            let (new_page, new_layer) = doc.add_page(page_w, page_h, "Layer 1");
            current_layer = doc.get_page(new_page).get_layer(new_layer);
            cursor_y = top_y;
        }
        if !line.is_empty() {
            current_layer.use_text(&line, font_size, margin_x, Mm(cursor_y), &font_ref);
        }
        cursor_y -= line_height_mm;
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(out_path)?;
    doc.save(&mut BufWriter::new(file))
        .map_err(|e| ConvertError::ConversionFailed(format!("PDF kaydetme hatası: {e}")))?;

    Ok(())
}

fn load_system_ttf_font(doc: &printpdf::PdfDocumentReference) -> Option<printpdf::IndirectFontRef> {
    let candidates = [
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in candidates {
        if Path::new(path).exists() {
            if let Ok(file) = File::open(path) {
                if let Ok(font) = doc.add_external_font(file) {
                    return Some(font);
                }
            }
        }
    }
    None
}

fn transliterate_to_winansi(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'ğ' => 'g',
            'Ğ' => 'G',
            'ş' => 's',
            'Ş' => 'S',
            'ı' => 'i',
            'İ' => 'I',
            c if (c as u32) <= 0xFF => c,
            _ => '?',
        })
        .collect()
}

fn wrap_text_lines(text: &str, max_chars: usize) -> Vec<String> {
    let mut result = Vec::new();
    for raw_line in text.lines() {
        let trimmed_end = raw_line.trim_end();
        if trimmed_end.is_empty() {
            result.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in trimmed_end.split_whitespace() {
            let word_len = word.chars().count();
            let cur_len = current.chars().count();
            if cur_len == 0 {
                if word_len <= max_chars {
                    current.push_str(word);
                } else {
                    let chars: Vec<char> = word.chars().collect();
                    for chunk in chars.chunks(max_chars) {
                        result.push(chunk.iter().collect());
                    }
                }
            } else if cur_len + 1 + word_len <= max_chars {
                current.push(' ');
                current.push_str(word);
            } else {
                result.push(current);
                current = String::new();
                if word_len <= max_chars {
                    current.push_str(word);
                } else {
                    let chars: Vec<char> = word.chars().collect();
                    for chunk in chars.chunks(max_chars) {
                        result.push(chunk.iter().collect());
                    }
                }
            }
        }
        if !current.is_empty() {
            result.push(current);
        }
    }
    if result.is_empty() {
        result.push(String::new());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn temp_workspace(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbitconvert_data_test_{name}_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn structured_cross_conversions_roundtrip() {
        let dir = temp_workspace("structured");
        let csv_path = dir.join("users.csv");
        std::fs::write(&csv_path, "name,age,active\nAlice,30,true\nBob,25,false\n").unwrap();

        let conv = DataConverter;
        let tools = DetectedTools::default();
        let (tx, _rx) = unbounded_channel();

        // CSV -> JSON
        let json_outs = conv
            .convert(
                &[csv_path.clone()],
                &ConvertOptions {
                    action_id: "data_to_json".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(json_outs[0].extension().unwrap(), "json");
        let json_str = std::fs::read_to_string(&json_outs[0]).unwrap();
        let parsed: Value = serde_json::from_str(&json_str).unwrap();
        assert_eq!(parsed[0]["name"], "Alice");
        assert_eq!(parsed[0]["age"], 30);
        assert_eq!(parsed[1]["active"], false);

        // JSON -> YAML
        let yaml_outs = conv
            .convert(
                &json_outs,
                &ConvertOptions {
                    action_id: "data_to_yaml".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(yaml_outs[0].extension().unwrap(), "yaml");
        let yaml_str = std::fs::read_to_string(&yaml_outs[0]).unwrap();
        assert!(yaml_str.contains("Alice"));

        // YAML -> TOML
        let toml_outs = conv
            .convert(
                &yaml_outs,
                &ConvertOptions {
                    action_id: "data_to_toml".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(toml_outs[0].extension().unwrap(), "toml");
        let toml_str = std::fs::read_to_string(&toml_outs[0]).unwrap();
        assert!(toml_str.contains("Alice"));

        // TOML -> CSV
        let csv_outs = conv
            .convert(
                &toml_outs,
                &ConvertOptions {
                    action_id: "data_to_csv".into(),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        assert_eq!(csv_outs[0].extension().unwrap(), "csv");
        let csv_out_str = std::fs::read_to_string(&csv_outs[0]).unwrap();
        assert!(csv_out_str.contains("Alice"));
        assert!(csv_out_str.contains("Bob"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn markdown_html_txt_and_pure_rust_pdf() {
        let dir = temp_workspace("markup");
        let md_path = dir.join("notes.md");
        std::fs::write(&md_path, "# Başlık\n\nMerhaba **dünya** — Türkçe test: ğşçıöü.\n").unwrap();

        let conv = DataConverter;
        let tools = DetectedTools::default(); // msedge=false -> tests pure-Rust printpdf fallback
        let (tx, _rx) = unbounded_channel();

        // MD -> HTML
        let html_outs = conv
            .convert(
                &[md_path.clone()],
                &ConvertOptions {
                    action_id: "md_to_html".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let html = std::fs::read_to_string(&html_outs[0]).unwrap();
        assert!(html.contains("<h1>Başlık</h1>"));
        assert!(html.contains("<strong>dünya</strong>"));

        // HTML -> MD
        let md_outs = conv
            .convert(
                &html_outs,
                &ConvertOptions {
                    action_id: "html_to_md".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let md_back = std::fs::read_to_string(&md_outs[0]).unwrap();
        assert!(md_back.contains("Başlık"));
        assert!(md_back.contains("**dünya**"));

        // MD -> PDF (pure Rust)
        let pdf_outs = conv
            .convert(
                &[md_path.clone()],
                &ConvertOptions {
                    action_id: "doc_to_pdf".into(),
                    ..Default::default()
                },
                &tools,
                tx.clone(),
            )
            .await
            .unwrap();
        let pdf_bytes = std::fs::read(&pdf_outs[0]).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        // MD -> TXT
        let txt_outs = conv
            .convert(
                &[md_path],
                &ConvertOptions {
                    action_id: "doc_to_txt".into(),
                    ..Default::default()
                },
                &tools,
                tx,
            )
            .await
            .unwrap();
        let txt = std::fs::read_to_string(&txt_outs[0]).unwrap();
        assert!(txt.contains("Başlık"));
        assert!(txt.contains("dünya"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
