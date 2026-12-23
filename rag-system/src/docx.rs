use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use rdocx::Document;
use serde::Deserialize;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct FieldSpec {
    pub name: String,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TemplateManifest {
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub placeholders: Option<String>,
    pub fields: Vec<FieldSpec>,
}

pub fn find_template(templates_dir: &Path, name: &str) -> Option<(PathBuf, PathBuf)> {
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());
    let docx = if name.to_lowercase().ends_with(".docx") {
        templates_dir.join(name)
    } else {
        templates_dir.join(format!("{stem}.docx"))
    };
    if !docx.is_file() {
        return None;
    }
    let manifest = docx.with_extension("manifest.yaml");
    if manifest.is_file() {
        return Some((docx, manifest));
    }
    let generic = templates_dir.join("manifest.yaml");
    if generic.is_file() {
        return Some((docx, generic));
    }
    None
}

pub fn load_manifest(path: &Path) -> Result<TemplateManifest> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("не удалось прочитать манифест {}", path.display()))?;
    let manifest: TemplateManifest = serde_yaml::from_str(&text)
        .with_context(|| format!("неверный манифест {}", path.display()))?;
    if manifest.fields.is_empty() {
        bail!("в манифесте {} нет полей", path.display());
    }
    for field in &manifest.fields {
        if field.name.trim().is_empty() {
            bail!("в манифесте есть поле с пустым именем");
        }
    }
    Ok(manifest)
}

pub fn validate_values(manifest: &TemplateManifest, values: &HashMap<String, String>) -> Result<()> {
    for field in &manifest.fields {
        let value = values.get(&field.name).map(String::as_str).unwrap_or("").trim();
        if field.required && value.is_empty() {
            bail!("обязательное поле «{}» не заполнено", field.name);
        }
        if value.is_empty() {
            continue;
        }
        match field.kind.as_str() {
            "date" => {
                chrono::NaiveDate::parse_from_str(value, "%d.%m.%Y")
                    .map_err(|_| anyhow!("поле «{}» должно быть в формате dd.mm.yyyy", field.name))?;
            }
            "number" => {
                value
                    .parse::<f64>()
                    .map_err(|_| anyhow!("поле «{}» должно быть числом", field.name))?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub struct GeneratedDoc {
    pub path: PathBuf,
    pub filename: String,
    pub replacements: usize,
}

pub fn generate(
    template_path: &Path,
    manifest_path: &Path,
    values: &HashMap<String, String>,
    out_dir: &Path,
) -> Result<GeneratedDoc> {
    let manifest = load_manifest(manifest_path)?;
    validate_values(&manifest, values)?;

    let mut document = Document::open(template_path)
        .with_context(|| format!("не удалось открыть шаблон {}", template_path.display()))?;

    let mut pairs: Vec<(String, String)> = Vec::new();
    for field in &manifest.fields {
        let value = values.get(&field.name).cloned().unwrap_or_default();
        pairs.push((format!("{}{}{}", "{{", field.name, "}}"), value));
    }
    let replacements: HashMap<&str, &str> = pairs
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let replacements_count = document.replace_all(&replacements);

    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("не удалось создать {}", out_dir.display()))?;
    let stem = template_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let filename = format!("{stem}_{}.docx", Utc::now().format("%Y%m%d_%H%M%S_%3f"));
    let output = out_dir.join(&filename);
    document
        .save(&output)
        .with_context(|| format!("не удалось сохранить {}", output.display()))?;

    // Read-back через rdocx: проверяем, что файл открывается и заполнен.
    let check = Document::open(&output)
        .with_context(|| format!("read-back не удался: {}", output.display()))?;
    let text = check.text();
    for field in &manifest.fields {
        let value = values.get(&field.name).map(String::as_str).unwrap_or("").trim();
        if !value.is_empty() && !text.contains(value) {
            bail!("в сгенерированном файле не найдено значение поля «{}»", field.name);
        }
    }

    cleanup_old(out_dir, std::time::Duration::from_secs(24 * 60 * 60));

    Ok(GeneratedDoc {
        path: output,
        filename,
        replacements: replacements_count,
    })
}

fn cleanup_old(dir: &Path, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let cutoff = Utc::now().timestamp() - max_age.as_secs() as i64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("docx") {
            continue;
        }
        if let Ok(metadata) = std::fs::metadata(&path) {
            if let Ok(modified) = metadata.modified() {
                if modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0)
                    < cutoff
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}