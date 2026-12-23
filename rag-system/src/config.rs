use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: Server,
    pub runtime: Runtime,
    pub index: IndexCfg,
    pub embedder: EmbedderCfg,
    pub search: SearchCfg,
    pub llm: Llm,
    pub docx: Docx,
    pub ui: Ui,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: Server::default(),
            runtime: Runtime::default(),
            index: IndexCfg::default(),
            embedder: EmbedderCfg::default(),
            search: SearchCfg::default(),
            llm: Llm::default(),
            docx: Docx::default(),
            ui: Ui::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub max_upload_mb: u64,
    pub csrf: bool,
}

impl Default for Server {
    fn default() -> Self {
        Self { host: "127.0.0.1".into(), port: 8080, max_upload_mb: 50, csrf: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Runtime {
    pub mode: String,
    pub gpu_backend: String,
}

impl Default for Runtime {
    fn default() -> Self {
        Self { mode: "auto".into(), gpu_backend: "auto".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexCfg {
    pub path: String,
    pub corpus: String,
    pub analyzer: String,
    pub chunking: String,
    pub chunk_min_chars: usize,
    pub chunk_max_chars: usize,
    pub include_parent_context: bool,
}

impl Default for IndexCfg {
    fn default() -> Self {
        Self {
            path: "data/index".into(),
            corpus: "docs".into(),
            analyzer: "ru".into(),
            chunking: "structural".into(),
            chunk_min_chars: 400,
            chunk_max_chars: 1200,
            include_parent_context: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbedderCfg {
    pub r#type: String,
    pub model_dir: String,
    pub model_id: String,
    pub dimension: u32,
    pub pooling: String,
    pub normalize: bool,
    pub query_prefix: String,
    pub passage_prefix: String,
    pub device: String,
    pub auto_download: bool,
}

impl Default for EmbedderCfg {
    fn default() -> Self {
        Self {
            r#type: "ort".into(),
            model_dir: "../models/e5-small".into(),
            model_id: "intfloat/multilingual-e5-small".into(),
            dimension: 384,
            pooling: "mean".into(),
            normalize: true,
            query_prefix: "query: ".into(),
            passage_prefix: "passage: ".into(),
            device: "auto".into(),
            auto_download: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub top_k: usize,
    pub fusion: String,
    pub bm25_weight: f32,
    pub dense_weight: f32,
    pub rerank: bool,
}

impl Default for SearchCfg {
    fn default() -> Self {
        Self {
            top_k: 5,
            fusion: "score".into(),
            bm25_weight: 0.45,
            dense_weight: 0.55,
            rerank: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Llm {
    pub engine: String,
    pub server_path: String,
    pub port: u16,
    pub model_path: String,
    pub n_ctx: u32,
    pub n_threads: usize,
    pub n_gpu_layers: i32,
    pub temperature: f32,
    pub max_tokens: u32,
    pub max_concurrent: u32,
}

impl Default for Llm {
    fn default() -> Self {
        Self {
            engine: "llama-server".into(),
            server_path: "bin/llama-server.exe".into(),
            port: 8081,
            model_path: "../models/Qwen3.5-2B-Q4_K_M.gguf".into(),
            n_ctx: 4096,
            n_threads: 0,
            n_gpu_layers: 0,
            temperature: 0.2,
            max_tokens: 512,
            max_concurrent: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Docx {
    pub templates_dir: String,
    pub placeholder_format: String,
    pub library: String,
}

impl Default for Docx {
    fn default() -> Self {
        Self {
            templates_dir: "../templates".into(),
            placeholder_format: "{{field}}".into(),
            library: "rdocx".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    pub language: String,
    pub theme: String,
}

impl Default for Ui {
    fn default() -> Self {
        Self { language: "ru".into(), theme: "auto".into() }
    }
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<(Self, PathBuf)> {
        let base = path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        if !path.exists() {
            anyhow::bail!("не найден конфиг: {}", path.display());
        }
        let text = std::fs::read_to_string(path)?;
        let cfg: Config = serde_yaml::from_str(&text)?;
        Ok((cfg, base))
    }

    pub fn resolve(&self, base: &Path, value: &str) -> PathBuf {
        let path = Path::new(value);
        if path.is_absolute() { path.to_path_buf() } else { base.join(path) }
    }
}