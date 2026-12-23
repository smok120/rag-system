use std::process::Command;

use serde_json::{json, Value};

/// Возвращает Vulkan-устройства, найденные через `vulkaninfo --summary`.
/// VRAM берётся из `nvidia-smi` для NVIDIA; для других вендоров — null (не известна).
pub fn devices() -> Vec<Value> {
    let output = Command::new("vulkaninfo")
        .arg("--summary")
        .output()
        .or_else(|_| Command::new("vulkaninfo.exe").arg("--summary").output());
    let output = match output {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut gpus: Vec<Value> = Vec::new();
    let mut current: Option<Vec<String>> = None; // name, device_type, vendor_id

    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("GPU") && line.contains(':') {
            if let Some(parts) = current.take() {
                gpus.push(make_gpu(&parts));
            }
            current = Some(vec![String::new(); 3]);
        } else if let Some(rest) = line.strip_prefix("deviceName") {
            if let Some(parts) = current.as_mut() {
                parts[0] = rest.split('=').nth(1).unwrap_or("").trim().to_string();
            }
        } else if let Some(rest) = line.strip_prefix("deviceType") {
            if let Some(parts) = current.as_mut() {
                parts[1] = rest.split('=').nth(1).unwrap_or("").trim().to_string();
            }
        } else if let Some(rest) = line.strip_prefix("vendorID") {
            if let Some(parts) = current.as_mut() {
                parts[2] = rest.split('=').nth(1).unwrap_or("").trim().to_string();
            }
        }
    }
    if let Some(parts) = current.take() {
        gpus.push(make_gpu(&parts));
    }

    // NVIDIA: дополняем VRAM через nvidia-smi (vulkaninfo --summary не всегда печатает память).
    if let Ok(smi) = Command::new("nvidia-smi")
        .args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        .output()
    {
        if smi.status.success() {
            let smi_text = String::from_utf8_lossy(&smi.stdout);
            for line in smi_text.lines() {
                let mut it = line.split(',');
                let name = it.next().unwrap_or("").trim();
                let vram: f64 = it.next().unwrap_or("0").trim().parse().unwrap_or(0.0);
                if name.is_empty() {
                    continue;
                }
                for gpu in gpus.iter_mut() {
                    let gname = gpu["name"].as_str().unwrap_or("");
                    if gname.to_lowercase().contains(&name.to_lowercase())
                        || name.to_lowercase().contains(&gname.to_lowercase())
                    {
                        gpu["vram_gb"] = json!(vram / 1024.0);
                        gpu["vram_known"] = json!(true);
                    }
                }
            }
        }
    }

    for gpu in &mut gpus {
        if gpu.get("vram_gb").is_none() {
            gpu["vram_gb"] = Value::Null;
            gpu["vram_known"] = json!(false);
        }
    }
    gpus
}

fn make_gpu(parts: &[String]) -> Value {
    let name = parts.get(0).cloned().unwrap_or_default();
    let device_type = parts.get(1).cloned().unwrap_or_default();
    let vendor_id = parts.get(2).cloned().unwrap_or_default();
    let vendor = match vendor_id.as_str() {
        "0x10de" => "nvidia",
        "0x8086" => "intel",
        "0x1002" => "amd",
        _ => "unknown",
    };
    json!({
        "name": name,
        "vendor": vendor,
        "device_type": device_type,
        "backend": "vulkan",
        "available": true,
        "vram_gb": Value::Null,
        "vram_known": false,
    })
}

pub fn has_vulkan() -> bool {
    !devices().is_empty()
}