use std::path::Path;
use std::process::{Child, Command};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};

use crate::config::Config;

pub struct Llm {
    base_url: String,
    model: String,
    client: reqwest::blocking::Client,
    child: Option<Child>,
}

impl Llm {
    pub fn ensure(cfg: &Config, base: &Path) -> Result<Self> {
        let base_url = format!("http://127.0.0.1:{}", cfg.llm.port);
        let client = reqwest::blocking::Client::builder()
            .timeout(Some(Duration::from_secs(180)))
            .build()?;
        let model_path = cfg.resolve(base, &cfg.llm.model_path);
        let model = model_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let llm = Self { base_url, model, client, child: None };

        if llm.health()? {
            return Ok(llm);
        }

        let server = cfg.resolve(base, &cfg.llm.server_path);
        let ngl = match cfg.runtime.mode.as_str() {
            "gpu" if crate::gpu::has_vulkan() => 99,
            "auto" if crate::gpu::has_vulkan() => 99,
            _ => 0,
        };
        let child = match Self::spawn_server(
            &server,
            &model_path,
            cfg.llm.port,
            cfg.llm.n_ctx,
            ngl,
            cfg.llm.n_threads,
        ) {
            Ok(child) => child,
            Err(err) => {
                if cfg.runtime.mode == "gpu" {
                    eprintln!("GPU-режим недоступен ({err}); переключаюсь на CPU");
                    Self::spawn_server(
                        &server,
                        &model_path,
                        cfg.llm.port,
                        cfg.llm.n_ctx,
                        0,
                        cfg.llm.n_threads,
                    )?
                } else {
                    return Err(err);
                }
            }
        };
        let mut llm = llm;
        llm.child = Some(child);
        if Self::wait_healthy(&mut llm, 120) {
            return Ok(llm);
        }
        if cfg.runtime.mode == "gpu" {
            if let Some(mut child) = llm.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            eprintln!("llama-server не поднялся с GPU; переключаюсь на CPU");
            let child = Self::spawn_server(
                &server,
                &model_path,
                cfg.llm.port,
                cfg.llm.n_ctx,
                0,
                cfg.llm.n_threads,
            )?;
            llm.child = Some(child);
            if Self::wait_healthy(&mut llm, 120) {
                return Ok(llm);
            }
        }
        bail!("llama-server не поднялся на {}", llm.base_url)
    }

    fn spawn_server(
        server: &Path,
        model: &Path,
        port: u16,
        ctx: u32,
        ngl: u32,
        threads: usize,
    ) -> Result<Child> {
        let mut cmd = Command::new(server);
        cmd.arg("-m")
            .arg(model)
            .arg("--port")
            .arg(port.to_string())
            .arg("-c")
            .arg(ctx.to_string())
            .arg("-ngl")
            .arg(ngl.to_string());
        if threads > 0 {
            cmd.arg("-t").arg(threads.to_string());
        }
        cmd.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        Ok(cmd.spawn().context("не удалось запустить llama-server")?)
    }

    fn wait_healthy(llm: &mut Self, attempts: usize) -> bool {
        for _ in 0..attempts {
            if llm.health().unwrap_or(false) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        false
    }

    fn health(&self) -> Result<bool> {
        match self
            .client
            .get(format!("{}/v1/models", self.base_url))
            .timeout(Duration::from_secs(2))
            .send()
        {
            Ok(response) => Ok(response.status().is_success()),
            Err(_) => Ok(false),
        }
    }

    pub fn ready(&self) -> bool {
        self.health().unwrap_or(false)
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn answer(&self, context: &str, query: &str, max_tokens: u32, temperature: f32) -> Result<String> {
        let prompt = format!(
            "Ты — строгий ассистент по локальной базе документов. Отвечай только на основе контекста. \
Если в контексте нет прямого ответа — ответи ровно: В документах нет данных для ответа. Не придумывай факты, цифры, имена, даты и не ссылайся на внешние источники.\n\n\
Контекст:\n{context}\n\nЗапрос: {query}\n\nЕсли ответ есть — ответь кратко по-русски, только из контекста."
        );
        let body = json!({
            "model": self.model,
            "messages": [{ "role": "user", "content": prompt }],
            "max_tokens": max_tokens,
            "temperature": temperature,
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.base_url))
            .json(&body)
            .send()
            .context("запрос к llama-server")?
            .error_for_status()?;
        let text = response.text()?;
        let value: Value = serde_json::from_str(&text)?;
        Ok(value["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string())
    }
}

pub struct AsyncLlm {
    base_url: String,
    model: String,
}

impl AsyncLlm {
    pub fn new(cfg: &Config) -> Self {
        Self {
            base_url: format!("http://127.0.0.1:{}", cfg.llm.port),
            model: std::path::Path::new(&cfg.llm.model_path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    pub async fn stream_answer(
        &self,
        context: &str,
        query: &str,
        max_tokens: u32,
        temperature: f32,
    ) -> anyhow::Result<impl Stream<Item = anyhow::Result<String>> + Send> {
        let prompt = format!(
            "Ты — строгий ассистент по локальной базе документов. Отвечай только на основе контекста. \
Если в контексте нет прямого ответа — ответи ровно: В документах нет данных для ответа. Не придумывай факты, цифры, имена, даты и не ссылайся на внешние источники.\n\n\
Контекст:\n{context}\n\nЗапрос: {query}\n\nЕсли ответ есть — ответь кратко по-русски, только из контекста."
        );
        let body = json!({
            "model": self.model,
            "messages": [{ "role": "user", "content": prompt }],
            "max_tokens": max_tokens,
            "temperature": temperature,
            "stream": true,
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let client = reqwest::Client::new();
        let response = client
            .post(format!("{}/v1/chat/completions", self.base_url))
            .json(&body)
            .send()
            .await
            .context("запрос к llama-server")?;
        let response = response.error_for_status()?;
        let mut buffer = String::new();
        let stream = response.bytes_stream().map(move |chunk| {
            let chunk = chunk.map_err(anyhow::Error::from)?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            let mut pieces = Vec::new();
            while let Some(pos) = buffer.find("\n\n") {
                let block = buffer[..pos].to_string();
                buffer.drain(..pos + 2);
                for line in block.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        if data.trim() == "[DONE]" {
                            continue;
                        }
                        if let Ok(value) = serde_json::from_str::<Value>(data) {
                            if let Some(text) = value["choices"][0]["delta"]["content"].as_str() {
                                if !text.is_empty() {
                                    pieces.push(text.to_string());
                                }
                            }
                        }
                    }
                }
            }
            Ok(pieces.concat())
        }).map(|result| result);
        Ok(stream)
    }
}

impl Drop for Llm {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}