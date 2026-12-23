use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command as ProcessCommand;

use anyhow::{bail, anyhow};
use clap::{Parser, Subcommand};

mod api;
mod config;
mod docx;
mod gpu;
mod ingest;
mod llm;
mod store;

use config::Config;
use store::Store;

#[derive(Parser)]
#[command(name = "rag", version, about = "Локальная RAG-система для русскоязычных документов")]
struct Cli {
    /// Путь к конфигу YAML
    #[arg(long, global = true, default_value = "config.yaml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum ModeCmd {
    /// Показать текущий режим
    Get,
    /// Переключить режим (auto/cpu/gpu)
    Set {
        /// Режим: auto, cpu или gpu
        mode: String,
    },
}

#[derive(Subcommand)]
enum SystemCmd {
    /// Показать отчёт о железе и конфигурации
    Detect,
}

#[derive(Subcommand)]
enum Command {
    /// Индексация каталога или файла
    Index {
        /// Каталог или файл для индексации
        path: PathBuf,
        /// Пересоздать индекс с нуля
        #[arg(long)]
        rebuild: bool,
    },
    /// Поиск по индексу
    Search {
        /// Поисковый запрос
        query: String,
        /// Число результатов
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Показать чанки без индексации (для проверки нарезки)
    Split {
        /// Каталог или файл
        path: PathBuf,
    },
    /// Сгенерировать DOCX по шаблону
        Generate {
            /// Шаблон (имя или .docx)
            template: String,
            /// Пары key=value для полей
            #[arg(short = 'f', long = "field", action = clap::ArgAction::Append)]
            values: Vec<String>,
        },
        /// Задать вопрос: поиск контекста + ответ локальной LLM
        Ask {
                /// Вопрос
                query: String,
                /// Число фрагментов контекста
                #[arg(long)]
                limit: Option<usize>,
            },
            /// Показать/переключить режим инференса
                    Mode {
                        #[command(subcommand)]
                        command: ModeCmd,
                    },
            /// Показать отчёт о железе и конфигурации
                    System {
                        #[command(subcommand)]
                        command: SystemCmd,
                    },
            /// Запустить HTTP-сервер (API + веб-интерфейс)
            Serve {
                /// Порт (переопределяет конфиг)
                #[arg(long)]
                port: Option<u16>,
            },
}

fn root_path(path: &PathBuf) -> PathBuf {
    if path.is_file() {
        path.parent().unwrap_or(path).to_path_buf()
    } else if path.is_absolute() {
        path.clone()
    } else {
        PathBuf::from(".").join(path)
    }
}

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    if let Err(err) = runtime.block_on(run()) {
        eprintln!("Ошибка: {err}");
        std::process::exit(1);
    }
}

async fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let (cfg, base) = Config::load(&cli.config)?;
    match cli.command {
        Command::Index { path, rebuild } => {
                    let root = root_path(&path);
                                let sources = ingest::collect_sources(&root)?;
                                if sources.is_empty() {
                                    bail!("в {} нет .txt/.md документов", root.display());
                                }
                                let (_, sync) = store::sync(&cfg, &base, &root, rebuild)?;
                                if sync.skipped {
                                    println!("Без изменений: файлов {}, чанков {}", sources.len(), sync.chunks);
                                } else {
                                    println!(
                                        "Индексация завершена: файлов {}, чанков {}, epoch {}",
                                        sources.len(),
                                        sync.chunks,
                                        sync.epoch
                                    );
                                }
                                Ok(())
                }
                Command::Serve { port } => {
                    let cfg = if let Some(port) = port {
                        let mut cfg = cfg.clone();
                        cfg.server.port = port;
                        cfg
                    } else {
                        cfg
                    };
                    let llm = match tokio::task::spawn_blocking({
                        let cfg = cfg.clone();
                        let base = base.clone();
                        move || llm::Llm::ensure(&cfg, &base)
                    })
                    .await
                    {
                        Ok(Ok(llm)) => Some(llm),
                        Ok(Err(err)) => {
                            eprintln!("LLM недоступен, сервер запустится без ответа: {err}");
                            None
                        }
                        Err(err) => {
                            eprintln!("LLM недоступен: {err}");
                            None
                        }
                    };
                    api::serve(cfg, base, cli.config.clone(), llm).await
                }
                Command::Ask { query, limit } => {
            let store = Store::open(&cfg, &base, false)?;
            let hits = store.search(&query, limit.unwrap_or(cfg.search.top_k))?;
            let context = hits
                .hits
                .iter()
                .map(|hit| {
                    let file = hit
                        .metadata
                        .iter()
                        .find(|(k, _)| k == "file")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("-");
                    let heading = hit
                        .metadata
                        .iter()
                        .find(|(k, _)| k == "heading")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("");
                    format!("[{}] {}\n{}", file, heading, hit.body.replace('\n', " "))
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            let llm = llm::Llm::ensure(&cfg, &base)?;
            let answer = llm.answer(context.as_str(), &query, cfg.llm.max_tokens, cfg.llm.temperature)?;
            println!("Ответ:\n{}", answer);
            if hits.hits.is_empty() {
                println!("\nНичего не найдено в базе.");
            } else {
                println!("\nИсточники:");
                for hit in &hits.hits {
                    let file = hit
                        .metadata
                        .iter()
                        .find(|(k, _)| k == "file")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("-");
                    let heading = hit
                        .metadata
                        .iter()
                        .find(|(k, _)| k == "heading")
                        .map(|(_, v)| v.as_str())
                        .unwrap_or("");
                    println!("- {} {}", file, heading);
                }
            }
            Ok(())
        }
        Command::Generate { template, values } => {
            let mut fields = HashMap::new();
            for item in &values {
                let (key, value) = item
                    .split_once('=')
                    .ok_or_else(|| anyhow!("поле задаётся в формате key=value: {item}"))?;
                fields.insert(key.to_string(), value.to_string());
            }
            let templates_dir = cfg.resolve(&base, &cfg.docx.templates_dir);
            let (template, manifest) = crate::docx::find_template(&templates_dir, &template)
                .ok_or_else(|| anyhow!("шаблон или манифест не найден: {template}"))?;
            let out_dir = cfg.resolve(&base, "data/generated");
            let generated = crate::docx::generate(&template, &manifest, &fields, &out_dir)?;
            println!("DOCX: {}", generated.path.display());
            Ok(())
        }
        Command::Mode { command } => match command {
                    ModeCmd::Get => {
                        println!("Режим инференса: {}", cfg.runtime.mode);
                        println!("n_gpu_layers: {}", cfg.llm.n_gpu_layers);
                        println!("Модель LLM: {}", cfg.llm.model_path);
                        Ok(())
                    }
                    ModeCmd::Set { mode } => {
                        if !matches!(mode.as_str(), "auto" | "cpu" | "gpu") {
                            bail!("режим должен быть auto, cpu или gpu");
                        }
                        let mut new_cfg = cfg.clone();
                        new_cfg.runtime.mode = mode.clone();
                        new_cfg.llm.n_gpu_layers = if mode == "gpu" { 99 } else { 0 };
                        let text = serde_yaml::to_string(&new_cfg)?;
                        std::fs::write(&cli.config, text)?;
                        #[cfg(windows)]
                        {
                            let _ = ProcessCommand::new("taskkill").args(["/F", "/IM", "llama-server.exe"]).status();
                        }
                        #[cfg(not(windows))]
                        {
                            let _ = ProcessCommand::new("pkill").args(["-f", "llama-server"]).status();
                        }
                        let _llm = llm::Llm::ensure(&new_cfg, &base)?;
                        println!("Режим: {} — llama-server перезапущен", mode);
                        Ok(())
                    }
                },
        Command::System { command } => match command {
                    SystemCmd::Detect => {
                                            let mut sys = sysinfo::System::new();
                                            sys.refresh_all();
                                            let cpu = sys.cpus().first().map(|c| c.brand()).unwrap_or_else(|| "—".into());
                                            println!("CPU: {} ({} ядер / {} потоков)", cpu, sys.physical_core_count().unwrap_or(0), sys.cpus().len());
                                            println!("RAM: {:.1} ГБ", sys.total_memory() as f64 / 1024.0 / 1024.0 / 1024.0);
                                            println!("Режим: {}", cfg.runtime.mode);
                                            println!("LLM: {}", cfg.llm.model_path);
                                            println!("Эмбеддер: {} ({})", cfg.embedder.model_id, cfg.embedder.device);
                                            let gpus = crate::gpu::devices();
                                            if gpus.is_empty() {
                                                println!("GPU: не детектированы");
                                            } else {
                                                                        for gpu in gpus {
                                                                            let name = gpu["name"].as_str().unwrap_or("—").to_string();
                                                                            let vendor = gpu["vendor"].as_str().unwrap_or("—").to_string();
                                                                            let backend = gpu["backend"].as_str().unwrap_or("—").to_string();
                                                                            let vram = gpu["vram_gb"]
                                                                                .as_f64()
                                                                                .map(|v| format!("{:.1} ГБ", v))
                                                                                .unwrap_or_else(|| "VRAM неизвестен".into());
                                                                            println!("GPU: {} ({}, {}, {})", name, vendor, backend, vram);
                                                                        }
                                                                    }
                                            Ok(())
                                        }
                },
        Command::Split { path } => {
            let root = root_path(&path);
            let sources = ingest::collect_sources(&root)?;
            for source_path in &sources {
                let source = ingest::read_source(source_path, &root)?;
                let docs = ingest::structural_chunks(
                    &source,
                    cfg.index.chunk_min_chars,
                    cfg.index.chunk_max_chars,
                    cfg.index.include_parent_context,
                );
                for (index, doc) in docs.iter().enumerate() {
                    println!("\n=== chunk {index} meta={:?}", doc.metadata);
                    println!("{}", doc.text);
                }
            }
            Ok(())
        }
        Command::Search { query, limit } => {
            let store = Store::open(&cfg, &base, false)?;
            let hits = store.search(&query, limit.unwrap_or(cfg.search.top_k))?;
            if hits.hits.is_empty() {
                println!("Ничего не найдено.");
                return Ok(());
            }
            for hit in hits.hits {
                let file = hit.metadata.iter().find(|(k, _)| k == "file").map(|(_, v)| v.as_str()).unwrap_or("-");
                let heading = hit.metadata.iter().find(|(k, _)| k == "heading").map(|(_, v)| v.as_str()).unwrap_or("");
                println!("\n[{:.3}] {} {}", hit.score, file, heading);
                println!("{}", hit.body.replace('\n', " "));
            }
            Ok(())
        }
    }
}