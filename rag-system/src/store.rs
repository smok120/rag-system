use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use gyrfalcon::{
    E5OrtEmbedder, Fusion, Index, IndexConfig, OrtModel, Quantization, RetrieveOptions, Document,
};

use crate::config::Config;
use crate::ingest::{self, document_id};

#[derive(Debug, Clone, Copy)]
pub struct SyncReport {
    pub skipped: bool,
    pub chunks: usize,
    pub epoch: u64,
}

/// Индексация с контролем хешей: без изменений ничего не пишет; изменённые файлы
/// заменяются целиком (только их чанки), удалённые удаляются по doc_id.
pub fn sync(cfg: &Config, base: &Path, root: &std::path::Path, force: bool) -> Result<(Store, SyncReport)> {
    let docs = crate::ingest::build_documents(cfg, base, root)?;
    let hashes = crate::ingest::source_hashes(root)?;
    let index_path = cfg.resolve(base, &cfg.index.path);
    let manifest_path = index_path.join("source_hashes.json");
    let old: Option<Vec<(String, String)>> = if manifest_path.exists() {
        Some(serde_json::from_str(&std::fs::read_to_string(&manifest_path)?)?)
    } else {
        None
    };
    let index_exists = index_path.join("manifest.json").exists();
    let full_rebuild = force || old.is_none() || !index_exists;
    let mut groups: HashMap<String, Vec<Document>> = HashMap::new();
    for doc in &docs {
        groups.entry(doc.doc_id.clone()).or_default().push(doc.clone());
    }

    if !full_rebuild {
        let old_map: HashMap<&str, &str> = old.iter().flatten().map(|(r, h)| (r.as_str(), h.as_str())).collect();
        let new_map: HashMap<&str, &str> = hashes.iter().map(|(r, h)| (r.as_str(), h.as_str())).collect();
        let unchanged = old.as_ref() == Some(&hashes);
        if !unchanged {
            let mut store = Store::open(cfg, base, false)?;
            let mut changed = false;
            let mut epoch = 0u64;
            for (rel, hash) in &hashes {
                if old_map.get(rel.as_str()).copied() == Some(hash.as_str()) {
                    continue;
                }
                changed = true;
                let doc_id = document_id(rel);
                if let Some(file_docs) = groups.get(&doc_id) {
                    let report = store.replace_documents(&doc_id, file_docs)?;
                    epoch = report.epoch;
                } else {
                    let report = store.delete_document(&doc_id)?;
                    epoch = report.epoch;
                }
            }
            for rel in old_map.keys() {
                if !new_map.contains_key(*rel) {
                    changed = true;
                    let report = store.delete_document(&document_id(rel))?;
                    epoch = report.epoch;
                }
            }
            if changed {
                let report = store.flush()?;
                epoch = report.epoch;
                std::fs::write(&manifest_path, serde_json::to_string_pretty(&hashes)?)?;
                return Ok((store, SyncReport { skipped: false, chunks: docs.len(), epoch }));
            }
            return Ok((store, SyncReport { skipped: true, chunks: docs.len(), epoch: 0 }));
        }
        let store = Store::open(cfg, base, false)?;
        return Ok((store, SyncReport { skipped: true, chunks: docs.len(), epoch: 0 }));
    }

    if index_path.exists() {
        std::fs::remove_dir_all(&index_path)?;
    }
    let mut store = Store::open(cfg, base, true)?;
    let mut epoch = 0u64;
    for (doc_id, file_docs) in &groups {
        let report = store.replace_documents(doc_id, file_docs)?;
        epoch = report.epoch;
    }
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&hashes)?)?;
    Ok((store, SyncReport { skipped: false, chunks: docs.len(), epoch }))
}

pub struct Store {
    index: Index,
}

impl Store {
    pub fn open(cfg: &Config, base: &Path, rebuild: bool) -> Result<Self> {
        let index_path = cfg.resolve(base, &cfg.index.path);
        let config = IndexConfig {
            model_id: cfg.embedder.model_id.clone(),
            dimension: cfg.embedder.dimension,
            quantization: Quantization::I8,
            analyzer_id: gyrfalcon::ANALYZER_ID.to_string(),
        };
        let mut index = if rebuild || !index_path.join("manifest.json").exists() {
            if index_path.exists() {
                std::fs::remove_dir_all(&index_path)?;
            }
            Index::create(&index_path, &config)?
        } else {
            Index::open(&index_path, &config)?
        };
        let embedder: Box<dyn gyrfalcon::Embedder> = Box::new(E5OrtEmbedder::new(
            OrtModel::load_prefetch(&cfg.resolve(base, &cfg.embedder.model_dir), true)?,
            cfg.embedder.model_id.clone(),
        ));
        index.set_embedder(embedder);
        index.fusion = match cfg.search.fusion.as_str() {
            "rescore" => Fusion::Rescore { dense_weight: cfg.search.dense_weight },
            _ => Fusion::Score { dense_weight: cfg.search.dense_weight },
        };
        Ok(Store { index })
    }

    pub fn index_documents(&mut self, docs: &[gyrfalcon::Document]) -> Result<gyrfalcon::IndexReport> {
        Ok(self.index.index_sections(docs)?)
    }

    pub fn replace_documents(
        &mut self,
        doc_id: &str,
        docs: &[gyrfalcon::Document],
    ) -> Result<gyrfalcon::IndexReport> {
        Ok(self.index.replace_document(doc_id, docs)?)
    }

    pub fn delete_document(&mut self, doc_id: &str) -> Result<gyrfalcon::DeleteReport> {
        Ok(self.index.delete_document(doc_id)?)
    }

    pub fn flush(&mut self) -> Result<gyrfalcon::IndexReport> {
        Ok(self.index.flush()?)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<gyrfalcon::Hits> {
        Ok(self.index.retrieve(query, RetrieveOptions { limit, rerank: false })?)
    }
}