use std::{
    collections::HashMap,
    convert::Infallible,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{Path as AxumPath, State, Json},
    http::{header, Method, StatusCode},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::get,
    Router,
};
use base64::Engine as _;
use futures_util::{Stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, Semaphore};
use tower_http::services::ServeDir;

use crate::{
    config::Config,
    ingest,
    llm::{AsyncLlm, Llm},
    store::Store,
};

#[derive(Clone)]
struct AppState {
    cfg: Arc<tokio::sync::RwLock<Config>>,
    base: Arc<PathBuf>,
    store: Arc<std::sync::Mutex<Option<Store>>>,
    llm: Arc<tokio::sync::Mutex<Option<Llm>>>,
    llm_sem: Arc<Semaphore>,
    csrf: Arc<String>,
    rate: Arc<RateLimiter>,
    config_path: Arc<PathBuf>,
}

struct RateLimiter {
    entries: Mutex<HashMap<IpAddr, Vec<Instant>>>,
    limit: usize,
    window: Duration,
}

impl RateLimiter {
    fn new(limit: usize, window: Duration) -> Self {
        Self { entries: Mutex::new(HashMap::new()), limit, window }
    }

    fn allow(&self, ip: IpAddr) -> bool {
        let mut entries = self.entries.lock().unwrap();
        let now = Instant::now();
        let window = self.window;
        let bucket = entries.entry(ip).or_default();
        bucket.retain(|t| now.duration_since(*t) < window);
        if bucket.len() >= self.limit {
            return false;
        }
        bucket.push(now);
        if entries.len() > 1024 {
            entries.retain(|_, v| !v.is_empty());
        }
        true
    }
}

fn internal(err: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
}

fn meta<'a>(hit: &'a gyrfalcon::Hit, key: &str) -> Option<&'a str> {
    hit.metadata.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn hit_json(hit: &gyrfalcon::Hit) -> Value {
    let mut metadata = Map::new();
    for (key, value) in &hit.metadata {
        metadata.insert(key.clone(), Value::String(value.clone()));
    }
    json!({
        "score": hit.score,
        "chunk_id": hit.chunk_id,
        "doc_id": hit.doc_id,
        "text": hit.body,
        "metadata": metadata,
        "file": meta(hit, "file").unwrap_or("-"),
        "heading": meta(hit, "heading").unwrap_or(""),
        "status": meta(hit, "status").unwrap_or("действует"),
    })
}

fn build_context(hits: &gyrfalcon::Hits) -> String {
    hits.hits
        .iter()
        .map(|hit| {
            format!(
                "[{}] {}\n{}",
                meta(hit, "file").unwrap_or("-"),
                meta(hit, "heading").unwrap_or(""),
                hit.body.replace('\n', " ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn manifest_fields(path: &Path) -> anyhow::Result<Vec<Value>> {
    let text = std::fs::read_to_string(path)?;
    let value: serde_yaml::Value = serde_yaml::from_str(&text)?;
    let mut fields = Vec::new();
    if let Some(list) = value.get("fields").and_then(|v| v.as_sequence()) {
        for field in list {
            fields.push(serde_json::to_value(field).unwrap_or(Value::Null));
        }
    }
    Ok(fields)
}

async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    let cfg = state.cfg.read().await.clone();
    let llm = state.llm.lock().await.is_some();
    Json(json!({
        "status": "ok",
        "mode": cfg.runtime.mode,
        "backend": cfg.runtime.gpu_backend,
        "llm": {
            "loaded": llm,
            "port": cfg.llm.port,
            "model": std::path::Path::new(&cfg.llm.model_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        },
        "index": {
            "path": cfg.resolve(&state.base, &cfg.index.path).display().to_string(),
            "corpus": cfg.resolve(&state.base, &cfg.index.corpus).display().to_string(),
        },
        "csrf_token": state.csrf.as_str(),
    }))
}

#[derive(Deserialize)]
struct SearchReq {
    query: String,
    #[serde(default)]
    limit: Option<usize>,
}

async fn search(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SearchReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    if req.query.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Запрос не может быть пустым".into()));
    }
    let cfg = state.cfg.read().await.clone();
    let limit = req.limit.unwrap_or(cfg.search.top_k).max(1);
    let guard = state
        .store
        .lock()
        .map_err(|_| internal("индекс заблокирован"))?;
    let store = guard
        .as_ref()
        .ok_or_else(|| internal("индекс не инициализирован"))?;
    let hits = store.search(&req.query, limit).map_err(internal)?;
    Ok(Json(json!({
        "query": req.query,
        "limit": limit,
        "results": hits.hits.iter().map(hit_json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct ChatReq {
    query: String,
    #[serde(default)]
    limit: Option<usize>,
}

async fn ensure_llm(state: &Arc<AppState>, cfg: &Config) -> Result<(), (StatusCode, String)> {
    let mut guard = state.llm.lock().await;
    let need = match guard.as_ref() {
        Some(llm) => !llm.ready(),
        None => true,
    };
    if need {
        if let Some(llm) = guard.as_mut() {
            llm.stop();
        }
        let cfg = cfg.clone();
        let base = state.base.clone();
        let new_llm = tokio::task::spawn_blocking(move || Llm::ensure(&cfg, &base))
            .await
            .map_err(|_| internal("перезапуск LLM прерван"))?
            .map_err(internal)?;
        *guard = Some(new_llm);
    }
    Ok(())
}

async fn chat(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChatReq>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, (StatusCode, String)> {
    if req.query.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Запрос не может быть пустым".into()));
    }
    if !state.rate.allow(IpAddr::from([127, 0, 0, 1])) {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            "Слишком много запросов к чату. Подождите немного.".into(),
        ));
    }
    let cfg = state.cfg.read().await.clone();
    let limit = req.limit.unwrap_or(cfg.search.top_k).max(1);
    let hits = {
        let guard = state
            .store
            .lock()
            .map_err(|_| internal("индекс заблокирован"))?;
        let store = guard
            .as_ref()
            .ok_or_else(|| internal("индекс не инициализирован"))?;
        store.search(&req.query, limit).map_err(internal)?
    };
    const CHAT_MIN_SCORE: f32 = 0.60;
    let best_score = hits.hits.first().map(|hit| hit.score).unwrap_or(0.0);
    let denial = "В предоставленных документах нет достаточных данных для ответа. \
Уточните вопрос или добавьте нужный документ в базу.";
    let (tx, rx) = mpsc::channel::<Result<String, String>>(16);
    if best_score < CHAT_MIN_SCORE {
        eprintln!(
            "chat: слабый контекст (best={best_score:.3}), отказ без LLM: {}",
            req.query
        );
        let _ = tx.send(Ok(denial.to_string())).await;
        drop(tx);
    } else {
        ensure_llm(&state, &cfg).await?;
        let context = build_context(&hits);
        let llm = state.llm.lock().await;
        let Some(llm) = llm.as_ref() else {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "LLM-процесс не запущен".into()));
        };
        let client = AsyncLlm::new(&cfg);
        let semaphore = state.llm_sem.clone();
        tokio::spawn(async move {
            let _permit = match semaphore.acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => return,
            };
            match client
                .stream_answer(
                    context.as_str(),
                    &req.query,
                    cfg.llm.max_tokens,
                    cfg.llm.temperature,
                )
                .await
            {
                Ok(mut stream) => {
                    while let Some(chunk) = stream.next().await {
                        match chunk {
                            Ok(text) => {
                                if tx.send(Ok(text)).await.is_err() {
                                    break;
                                }
                            }
                            Err(err) => {
                                let _ = tx.send(Err(err.to_string())).await;
                                break;
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(Err(err.to_string())).await;
                }
            }
        });
    }

    let stream = async_stream::stream! {
        let mut rx = rx;
        while let Some(item) = rx.recv().await {
            match item {
                Ok(text) => yield Event::default().data(text),
                Err(err) => {
                    yield Event::default().event("error").data(err);
                    break;
                }
            }
        }
    }
    .map(|event| Ok::<Event, Infallible>(event));
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

#[derive(Deserialize)]
struct IndexReq {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    rebuild: Option<bool>,
}

#[derive(Deserialize)]
struct UploadReq {
    filename: String,
    content_base64: String,
}

#[derive(Deserialize)]
struct DeleteReq {
    file: String,
}

#[derive(Deserialize)]
struct GenerateReq {
    template: String,
    #[serde(default)]
    fields: Option<HashMap<String, String>>,
}



fn safe_name(name: &str) -> Option<String> {
    Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty() && n != "." && n != "..")
}

async fn reindex(
    state: &Arc<AppState>,
    root: PathBuf,
    rebuild: bool,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let base = state.base.clone();
    let root_display = root.display().to_string();
    let old = state
        .store
        .lock()
        .map_err(|_| internal("индекс заблокирован"))?
        .take();
    drop(old);
    let (new_store, sync) = tokio::task::spawn_blocking(move || crate::store::sync(&cfg, &base, &root, rebuild))
        .await
        .map_err(|_| internal("задача индексации прервана"))?
        .map_err(internal)?;
    *state
        .store
        .lock()
        .map_err(|_| internal("индекс заблокирован"))? = Some(new_store);
    Ok(Json(json!({
        "status": "ok",
        "skipped": sync.skipped,
        "root": root_display,
        "chunks": sync.chunks,
        "epoch": sync.epoch,
    })))
}

async fn index_documents(
    State(state): State<Arc<AppState>>,
    Json(req): Json<IndexReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let root = match &req.path {
        Some(path) => cfg.resolve(&state.base, path),
        None => cfg.resolve(&state.base, &cfg.index.corpus),
    };
    let root_display = root.display().to_string();
    let base = state.base.clone();
    let rebuild = req.rebuild.unwrap_or(false);
    let old = state
        .store
        .lock()
        .map_err(|_| internal("индекс заблокирован"))?
        .take();
    drop(old);

    let (new_store, sync) = tokio::task::spawn_blocking(move || crate::store::sync(&cfg, &base, &root, req.rebuild.unwrap_or(false)))
        .await
        .map_err(|_| internal("задача индексации прервана"))?
        .map_err(internal)?;
    *state
        .store
        .lock()
        .map_err(|_| internal("индекс заблокирован"))? = Some(new_store);
    Ok(Json(json!({
        "status": "ok",
        "skipped": sync.skipped,
        "root": root_display,
        "chunks": sync.chunks,
        "epoch": sync.epoch,
    })))
}

async fn upload_document(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UploadReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let root = cfg.resolve(&state.base, &cfg.index.corpus);
    let name = safe_name(&req.filename).ok_or((StatusCode::BAD_REQUEST, "Некорректное имя файла".into()))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(&req.content_base64)
        .map_err(|_| (StatusCode::BAD_REQUEST, "Некорректный base64".into()))?;
    let path = root.join(&name);
    if data.len() as u64 > cfg.server.max_upload_mb * 1024 * 1024 {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "Файл больше лимита".into()));
    }
    tokio::fs::write(&path, &data)
        .await
        .map_err(internal)?;
    let result = reindex(&state, root, false).await?;
    Ok(Json(json!({
        "status": "ok",
        "file": name,
        "chunks": result["chunks"],
        "epoch": result["epoch"],
    })))
}

async fn delete_document(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DeleteReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let root = cfg.resolve(&state.base, &cfg.index.corpus);
    let name = safe_name(&req.file).ok_or((StatusCode::BAD_REQUEST, "Некорректное имя файла".into()))?;
    let path = root.join(&name);
    if !path.is_file() {
        return Err((StatusCode::NOT_FOUND, "Файл не найден".into()));
    }
    tokio::fs::remove_file(&path).await.map_err(internal)?;
    let result = reindex(&state, root, false).await?;
    Ok(Json(json!({
        "status": "ok",
        "deleted": name,
        "chunks": result["chunks"],
        "epoch": result["epoch"],
    })))
}

fn search_text(store: &Store, query: &str, limit: usize) -> String {
    match store.search(query, limit) {
        Ok(hits) => hits
            .hits
            .iter()
            .map(|h| h.body.replace('\n', " "))
            .collect::<Vec<_>>()
            .join(" "),
        Err(_) => String::new(),
    }
}

fn llm_text(
    cfg: &Config,
    base: &Path,
    store: &Store,
    field: &crate::docx::FieldSpec,
) -> String {
    let query = field.query.clone().unwrap_or_else(|| field.name.clone());
    let context = search_text(store, &query, 3);
    let prompt = field
        .prompt
        .clone()
        .unwrap_or_else(|| format!("Заполни поле {} по контексту:", field.name));
    let llm = match Llm::ensure(cfg, base) {
        Ok(llm) => llm,
        Err(_) => return String::new(),
    };
    llm.answer(&context, &prompt, cfg.llm.max_tokens, cfg.llm.temperature)
        .unwrap_or_default()
}

async fn generate_document(
    State(state): State<Arc<AppState>>,
    Json(req): Json<GenerateReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let templates_dir = cfg.resolve(&state.base, &cfg.docx.templates_dir);
    let (template, manifest_path) = crate::docx::find_template(&templates_dir, &req.template)
        .ok_or((StatusCode::NOT_FOUND, "Шаблон или манифест не найден".into()))?;
    let manifest = crate::docx::load_manifest(&manifest_path).map_err(internal)?;
    let values = req.fields.unwrap_or_default();
    let mut values = values;
    let store_guard = state.store.lock().ok();
    let store = store_guard.as_ref().and_then(|guard| guard.as_ref());
    let mut fill_notes: Vec<String> = Vec::new();
    for field in &manifest.fields {
        let provided = values
            .get(&field.name)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        if provided {
            continue;
        }
        let filled = match field.source.as_str() {
            "search" => {
                let query = field.query.as_deref().unwrap_or(field.name.as_str());
                let text = store
                    .as_ref()
                    .map(|s| search_text(s, query, 3))
                    .unwrap_or_default();
                if text.is_empty() {
                    fill_notes.push(format!("поиск по «{query}» не дал контекста"));
                }
                text
            }
            "llm" => {
                let text = store
                    .as_ref()
                    .map(|s| llm_text(&cfg, &state.base, s, field))
                    .unwrap_or_default();
                if text.is_empty() {
                    fill_notes.push("LLM недоступен или не вернул текст".to_string());
                }
                text
            }
            _ => String::new(),
        };
        if !filled.is_empty() {
            values.insert(field.name.clone(), filled);
        }
    }
    let missing: Vec<&crate::docx::FieldSpec> = manifest
        .fields
        .iter()
        .filter(|field| {
            field.required
                && values
                    .get(&field.name)
                    .map(|v| v.trim().is_empty())
                    .unwrap_or(true)
        })
        .collect();
    if !missing.is_empty() {
        let detail = missing
            .iter()
            .map(|field| match field.source.as_str() {
                "llm" => format!("«{}»: LLM не сгенерировал текст", field.name),
                "search" => format!("«{}»: в контексте нет данных", field.name),
                _ => format!("«{}»: не задано", field.name),
            })
            .collect::<Vec<_>>()
            .join("; ");
        let notes = if fill_notes.is_empty() {
            String::new()
        } else {
            format!(" ({})", fill_notes.join("; "))
        };
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("Генерация не начата: {detail}{notes}"),
        ));
    }
    let out_dir = cfg.resolve(&state.base, "data/generated");
    let generated = crate::docx::generate(&template, &manifest_path, &values, &out_dir)
        .map_err(internal)?;
    Ok(Json(json!({
        "status": "ok",
        "template": template.file_name().and_then(|n| n.to_str()).unwrap_or_default(),
        "file": generated.filename,
        "download_url": format!("/api/documents/download/{}", generated.filename),
        "replacements": generated.replacements,
    })))
}

async fn download_document(
    State(state): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
) -> Result<Response, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let dir = cfg.resolve(&state.base, "data/generated");
    let safe = safe_name(&name).ok_or((StatusCode::BAD_REQUEST, "Некорректное имя файла".into()))?;
    let path = dir.join(safe);
    let data = std::fs::read(&path).map_err(|_| (StatusCode::NOT_FOUND, "Файл не найден".into()))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from(data),
    )
        .into_response())
}

async fn documents(State(state): State<Arc<AppState>>) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let root = cfg.resolve(&state.base, &cfg.index.corpus);
    let sources = ingest::collect_sources(&root).map_err(internal)?;
    let mut items = Vec::new();
    for path in sources {
        let source = ingest::read_source(&path, &root).map_err(internal)?;
        let metadata: Map<String, Value> = source
            .base_meta
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        items.push(json!({
            "file": metadata.get("file").cloned().unwrap_or(Value::Null),
            "path": metadata.get("path").cloned().unwrap_or(Value::Null),
            "type": metadata.get("type").cloned().unwrap_or(Value::Null),
            "status": metadata.get("status").cloned().unwrap_or(Value::String("действует".into())),
            "date": metadata.get("date").cloned().unwrap_or(Value::Null),
            "author": metadata.get("author").cloned().unwrap_or(Value::Null),
            "size": size,
        }));
    }
    Ok(Json(json!({ "documents": items })))
}

async fn templates(State(state): State<Arc<AppState>>) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = state.cfg.read().await.clone();
    let dir = cfg.resolve(&state.base, &cfg.docx.templates_dir);
    let mut items = Vec::new();
    if dir.is_dir() {
        for entry in walkdir::WalkDir::new(&dir).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let is_docx = path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("docx")).unwrap_or(false);
            if !is_docx {
                continue;
            }
            let manifest = path.with_extension("manifest.yaml");
            let fields = if manifest.exists() {
                manifest_fields(&manifest).unwrap_or_default()
            } else {
                Vec::new()
            };
            items.push(json!({
                "template": path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "file": path.display().to_string(),
                "fields": fields,
            }));
        }
    }
    Ok(Json(json!({ "templates": items })))
}

async fn get_settings(State(state): State<Arc<AppState>>) -> Json<Value> {
    let cfg = state.cfg.read().await.clone();
    Json(serde_json::to_value(&cfg).unwrap_or(Value::Null))
}

#[derive(Deserialize)]
struct SettingsReq {
    #[serde(flatten)]
    patch: Value,
}

async fn put_settings(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SettingsReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let mut cfg = state.cfg.write().await;
    let mut current = serde_json::to_value(&*cfg).map_err(internal)?;
    merge_json(&mut current, &req.patch);
    let new_cfg: Config = serde_json::from_value(current).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    *cfg = new_cfg;
    let text = serde_yaml::to_string(&*cfg).map_err(internal)?;
    std::fs::write(state.config_path.as_ref(), text).map_err(internal)?;
    Ok(Json(serde_json::to_value(&*cfg).map_err(internal)?))
}

fn merge_json(base: &mut Value, patch: &Value) {
    if let (Some(base_obj), Some(patch_obj)) = (base.as_object_mut(), patch.as_object()) {
        for (key, value) in patch_obj {
            match base_obj.get_mut(key) {
                Some(slot) if slot.is_object() && value.is_object() => merge_json(slot, value),
                Some(slot) => *slot = value.clone(),
                None => {
                    base_obj.insert(key.clone(), value.clone());
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct ModeReq {
    mode: String,
}

async fn set_mode(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ModeReq>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let mode = req.mode.as_str();
    if !matches!(mode, "auto" | "cpu" | "gpu") {
        return Err((StatusCode::BAD_REQUEST, "Режим должен быть auto, cpu или gpu".into()));
    }
    let cfg = state.cfg.read().await.clone();
    let base = state.base.clone();
    let new_cfg = {
        let mut cfg = cfg.clone();
        cfg.runtime.mode = mode.into();
        cfg.llm.n_gpu_layers = if mode == "gpu" { 99 } else { 0 };
        cfg
    };
    let old = state.llm.lock().await.take();
    drop(old);
    let cfg_for_llm = new_cfg.clone();
    let new_llm = tokio::task::spawn_blocking(move || Llm::ensure(&cfg_for_llm, &base))
        .await
        .map_err(|_| internal("перезапуск LLM прерван"))?
        .map_err(internal)?;
    state.llm.lock().await.replace(new_llm);
    if let Ok(text) = serde_yaml::to_string(&new_cfg) {
        let _ = std::fs::write(&*state.config_path, text);
    }
    state.cfg.write().await.clone_from(&new_cfg);
    Ok(Json(json!({
        "status": "ok",
        "mode": mode,
        "note": "llama-server перезапущен с новым режимом",
    })))
}

async fn system(State(state): State<Arc<AppState>>) -> Json<Value> {
    let cfg = state.cfg.read().await.clone();
    let mut sys = sysinfo::System::new();
    sys.refresh_all();
    let model = sys.cpus().first().map(|cpu| cpu.brand()).unwrap_or_default();
    Json(json!({
        "cpu": {
            "cores": sys.physical_core_count().unwrap_or(0),
            "threads": sys.cpus().len(),
            "model": model,
        },
        "ram_gb": (sys.total_memory() as f64 / 1024.0 / 1024.0 / 1024.0),
        "gpu": crate::gpu::devices(),
        "runtime": {
            "mode": cfg.runtime.mode,
            "backend": cfg.runtime.gpu_backend,
        },
        "llm": {
            "model": std::path::Path::new(&cfg.llm.model_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            "loaded": state.llm.lock().await.is_some(),
            "port": cfg.llm.port,
            "queue": 0,
        },
        "embedder": {
            "model": cfg.embedder.model_id,
            "device": cfg.embedder.device,
        },
        "note": if crate::gpu::has_vulkan() {
            "Vulkan-устройства найдены; режим выбирается при запуске/переключении"
        } else {
            "Vulkan-устройства не найдены, используется CPU"
        },
    }))
}

async fn detect(State(state): State<Arc<AppState>>) -> Json<Value> {
    system(State(state)).await
}

async fn generate() -> Response {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"error": "Генерация DOCX по шаблону — следующий этап"})),
    )
        .into_response()
}

async fn security(
    State(state): State<Arc<AppState>>,
    mut req: axum::extract::Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let host_only = host.rsplit_once(':').map(|(host, _)| host).unwrap_or(host);
    let host_ok = matches!(host_only, "127.0.0.1" | "localhost" | "[::1]");
    if !host_ok {
        return Err(StatusCode::FORBIDDEN);
    }
    if req.method() != Method::GET {
        if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            let allowed = format!("http://127.0.0.1:{}", state.cfg.read().await.server.port)
                == origin
                || format!("http://localhost:{}", state.cfg.read().await.server.port) == origin;
            if !allowed {
                return Err(StatusCode::FORBIDDEN);
            }
        }
        if state.cfg.read().await.server.csrf {
            let token = req
                .headers()
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if token != state.csrf.as_str() {
                return Err(StatusCode::FORBIDDEN);
            }
        }
    }
    Ok(next.run(req).await)
}

pub async fn serve(
    cfg: Config,
    base: PathBuf,
    config_path: PathBuf,
    llm: Option<Llm>,
) -> anyhow::Result<()> {
    let store = Store::open(&cfg, &base, false)?;
    let state = AppState {
        cfg: Arc::new(tokio::sync::RwLock::new(cfg.clone())),
        base: Arc::new(base.clone()),
        store: Arc::new(std::sync::Mutex::new(Some(store))),
        llm: Arc::new(tokio::sync::Mutex::new(llm)),
        llm_sem: Arc::new(Semaphore::new(cfg.llm.max_concurrent.max(1) as usize)),
        csrf: Arc::new(format!("{:x}", rand::random::<u128>())),
        rate: Arc::new(RateLimiter::new(120, Duration::from_secs(60))),
        config_path: Arc::new(config_path.clone()),
    };
    let app = router(Arc::new(state), config_path, base.join("web/build"));
    let listener = tokio::net::TcpListener::bind((cfg.server.host.as_str(), cfg.server.port)).await?;
    println!(
        "RAG-сервер: http://{}:{}/api/health (CSRF-токен в /api/health)",
        cfg.server.host, cfg.server.port
    );
    axum::serve(listener, app).with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}

pub fn router(state: Arc<AppState>, config_path: PathBuf, web_dir: PathBuf) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/search", post(search))
        .route("/api/chat", post(chat))
        .route("/api/index", post(index_documents))
        .route("/api/documents", get(documents))
        .route("/api/documents/upload", post(upload_document))
        .route("/api/documents/delete", post(delete_document))
        .route("/api/documents/download/{name}", get(download_document))
        .route("/api/generate", post(generate_document))
        .route("/api/templates", get(templates))
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/settings/llm/mode", post(set_mode))
        .route("/api/system", get(system))
        .route("/api/system/detect", get(detect).post(detect))
        
        .fallback_service(ServeDir::new(web_dir))
        .layer(middleware::from_fn_with_state(state.clone(), security))
        .with_state(state)
}

use axum::routing::post;