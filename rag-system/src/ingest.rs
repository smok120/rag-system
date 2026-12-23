use std::io::Read;
use std::path::{Path, PathBuf};

use quick_xml::events::Event;
use zip::ZipArchive;

use gyrfalcon::Document;
use sha2::{Digest, Sha256};

use crate::config::Config;

pub const SUPPORTED: [&str; 4] = ["txt", "md", "pdf", "docx"];

pub struct Source {
    pub path: PathBuf,
    pub rel: String,
    pub text: String,
    pub base_meta: Vec<(String, String)>,
}

pub fn collect_sources(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let ext = entry.path().extension().and_then(|e| e.to_str()).unwrap_or("");
        let lower = ext.to_lowercase();
        if SUPPORTED.contains(&lower.as_str()) {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    Ok(files)
}

fn strip_frontmatter(text: &str) -> (String, Vec<(String, String)>) {
    let mut meta = Vec::new();
    let trimmed = text.trim_start_matches('\u{feff}');
    if !trimmed.starts_with("---\n") && !trimmed.starts_with("---\r\n") {
        return (text.to_string(), meta);
    }
    let rest = &trimmed[4..];
    let end = rest.find("\n---").or_else(|| rest.find("\r\n---"));
    let Some(end) = end else {
        return (text.to_string(), meta);
    };
    let block = &rest[..end];
    for line in block.lines() {
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            let value = value.trim().trim_matches('"').trim_matches('\'').to_string();
            if !key.is_empty() && !value.is_empty() {
                meta.push((key.to_string(), value));
            }
        }
    }
    let after = &rest[end + 4..];
    let after = after.strip_prefix('\n').unwrap_or(after);
    (after.to_string(), meta)
}

fn extract_docx(path: &Path) -> anyhow::Result<String> {
    let file = std::fs::File::open(path)?;
    let mut archive = ZipArchive::new(file).map_err(|e| anyhow::anyhow!("DOCX zip: {e}"))?;
    let mut xml = String::new();
    {
        let mut member = archive
            .by_name("word/document.xml")
            .map_err(|_| anyhow::anyhow!("DOCX: нет word/document.xml"))?;
        member.read_to_string(&mut xml)?;
    }

    let mut reader = quick_xml::Reader::from_reader(xml.as_bytes());
        let mut out = String::new();
    let mut paragraph = String::new();
    let mut in_text = false;
    let mut heading = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(event)) => match event.name().as_ref() {
                b"w:p" => {
                    paragraph.clear();
                    heading = false;
                }
                b"w:pStyle" => {
                    let mut style = String::new();
                    for attr in event.attributes() {
                        let attr = attr?;
                        if attr.key.as_ref() == b"w:val" {
                            style = String::from_utf8_lossy(&attr.value).into_owned();
                        }
                    }
                    let lower = style.to_lowercase();
                    heading = lower.contains("heading")
                        || lower == "title"
                        || matches!(style.as_str(), "1" | "2" | "3");
                }
                b"w:t" => in_text = true,
                _ => {}
            },
            Ok(Event::Text(text)) if in_text => {
                paragraph.push_str(&std::str::from_utf8(text.as_ref())?);
            }
            Ok(Event::End(event)) => match event.name().as_ref() {
                b"w:t" => in_text = false,
                b"w:p" => {
                    let text = paragraph.trim();
                    if !text.is_empty() {
                        if heading {
                            out.push_str("# ");
                        }
                        out.push_str(text);
                        out.push_str("\n\n");
                    }
                    paragraph.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => return Err(anyhow::anyhow!("DOCX XML: {err}")),
        }
    }
    Ok(out)
}

fn extract_text(path: &Path) -> anyhow::Result<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "txt" | "md" => Ok(std::fs::read_to_string(path)?),
        "pdf" => {
            let text = pdf_extract::extract_text(path).map_err(|e| anyhow::anyhow!("PDF: {e}"))?;
            Ok(text.replace('\u{c}', "\n"))
        }
        "docx" => extract_docx(path),
        _ => anyhow::bail!("неподдерживаемый формат: {ext}"),
    }
}

pub fn read_source(path: &Path, root: &Path) -> anyhow::Result<Source> {
    let text = extract_text(path)?;
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let (body, front) = strip_frontmatter(&text);
    let mut base_meta: Vec<(String, String)> = Vec::new();
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    base_meta.push(("file".into(), path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    base_meta.push(("path".into(), rel.clone()));
    base_meta.push(("type".into(), ext));
    base_meta.push(("status".into(), "действует".into()));
    base_meta.push(("date".into(), modified));
    for (key, value) in front {
        match key.as_str() {
            "author" => base_meta.push(("author".into(), value)),
            "title" => base_meta.push(("title".into(), value)),
            "status" => base_meta.push(("status".into(), value)),
            "date" => base_meta.push(("date".into(), value)),
            _ => {}
        }
    }
    Ok(Source { path: path.to_path_buf(), rel, text: body, base_meta })
}

struct Section {
    heading: String,
    blocks: Vec<Vec<String>>,
}

fn is_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let count = trimmed.len() - trimmed.trim_start_matches('#').len();
    (1..=6).contains(&count) && trimmed[count..].starts_with(' ')
}

fn parse_sections(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut heading = String::new();
    let mut blocks: Vec<Vec<String>> = Vec::new();
    let mut block: Vec<String> = Vec::new();
    let push_block = |block: &mut Vec<String>, blocks: &mut Vec<Vec<String>>| {
        if !block.is_empty() {
            blocks.push(std::mem::take(block));
        }
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        if is_heading(line) {
            push_block(&mut block, &mut blocks);
            sections.push(Section { heading: std::mem::take(&mut heading), blocks: std::mem::take(&mut blocks) });
            let trimmed = line.trim_start();
            let count = trimmed.len() - trimmed.trim_start_matches('#').len();
            heading = trimmed[count..].trim().to_string();
        } else if line.trim().is_empty() {
            push_block(&mut block, &mut blocks);
        } else {
            block.push(line.to_string());
        }
    }
    push_block(&mut block, &mut blocks);
    sections.push(Section { heading, blocks });
    sections.retain(|s| !s.blocks.is_empty());
    sections
}

fn split_long(text: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for sentence in text.split_inclusive(['.', '!', '?']) {
        if current.len() + sentence.len() > max && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        if sentence.len() > max {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            let mut start = 0usize;
            while start < sentence.len() {
                let end = (start + max).min(sentence.len());
                let mut end = end;
                while end > start && !sentence.is_char_boundary(end) {
                    end -= 1;
                }
                out.push(sentence[start..end].to_string());
                start = end;
            }
            current.clear();
        } else {
            current.push_str(sentence);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn chunk_body(_heading: &str, blocks: &[Vec<String>], min: usize, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for block in blocks {
        let text = block.join("\n");
        if text.trim().is_empty() {
            continue;
        }
        if text.len() > max {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            out.extend(split_long(&text, max));
            continue;
        }
        let candidate = if current.is_empty() { text.clone() } else { format!("{current}\n\n{text}") };
        if candidate.len() <= max {
            current = candidate;
        } else {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current = text;
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    while out.len() > 1 {
        let last_len = out.last().map(|s| s.len()).unwrap_or(0);
        if last_len >= min {
            break;
        }
        let prev_len = out[out.len() - 2].len();
        if prev_len + last_len + 2 <= max {
            let last = out.pop().unwrap();
            let prev = out.pop().unwrap();
            out.push(format!("{prev}\n\n{last}"));
        } else {
            break;
        }
    }
    out.into_iter().collect()
}

pub fn source_hashes(root: &Path) -> anyhow::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for path in collect_sources(root)? {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let mut hasher = Sha256::new();
        hasher.update(std::fs::read(&path)?);
        out.push((rel, format!("{:x}", hasher.finalize())));
    }
    out.sort();
    Ok(out)
}

pub fn build_documents(cfg: &Config, base: &Path, root: &Path) -> anyhow::Result<Vec<Document>> {
    let sources = collect_sources(root)?;
    if sources.is_empty() {
            anyhow::bail!("в {} нет .txt/.md/.pdf/.docx документов", root.display());
        }
        let mut docs = Vec::new();
        for source_path in &sources {
            match read_source(source_path, root) {
                Ok(source) => docs.extend(structural_chunks(
                    &source,
                    cfg.index.chunk_min_chars,
                    cfg.index.chunk_max_chars,
                    cfg.index.include_parent_context,
                )),
                Err(err) => eprintln!("Пропуск {}: {err}", source_path.display()),
            }
        }
        if docs.is_empty() {
            anyhow::bail!("не удалось распарсить ни одного документа в {}", root.display());
        }
        Ok(docs)
    }

pub fn document_id(rel: &str) -> String {
    format!("{:x}", Sha256::digest(rel.as_bytes()))
}

pub fn structural_chunks(
    source: &Source,
    min: usize,
    max: usize,
    include_parent_context: bool,
) -> Vec<Document> {
    let sections = parse_sections(&source.text);
    let file_id = document_id(&source.rel);
    let mut docs = Vec::new();
    for section in &sections {
        for (index, body) in chunk_body(&section.heading, &section.blocks, min, max).into_iter().enumerate() {
            let text = if include_parent_context && !section.heading.is_empty() {
                format!("{}\n{body}", section.heading)
            } else {
                body
            };
            let mut meta = source.base_meta.clone();
            meta.push(("heading".into(), section.heading.clone()));
            meta.push(("parent_section".into(), section.heading.clone()));
            meta.push(("chunk_index".into(), index.to_string()));
            docs.push(Document::body(file_id.clone(), text).with_metadata(meta));
        }
    }
    docs
}