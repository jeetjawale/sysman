use super::CommandProvider;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;

#[derive(Debug, Clone, Default)]
pub struct GpuRuntimeDevice {
    pub index: u32,
    pub uuid: Option<String>,
    pub name: String,
    pub utilization_pct: Option<f64>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
    pub fan_pct: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct GpuProcessRow {
    pub gpu_index: Option<u32>,
    pub pid: u32,
    pub process_name: String,
    pub used_memory_mib: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct GpuRuntimeInfo {
    pub backend: String,
    pub devices: Vec<GpuRuntimeDevice>,
    pub processes: Vec<GpuProcessRow>,
}

pub async fn collect_gpu_runtime_info(provider: &dyn CommandProvider) -> GpuRuntimeInfo {
    if command_exists(provider, "nvidia-smi").await
        && let Some((devices, processes)) = collect_nvidia_gpu_runtime(provider).await
    {
        return GpuRuntimeInfo {
            backend: "nvidia-smi".into(),
            devices,
            processes,
        };
    }

    if command_exists(provider, "rocm-smi").await
        && let Some(devices) = collect_rocm_gpu_runtime(provider).await
        && !devices.is_empty()
    {
        return GpuRuntimeInfo {
            backend: "rocm-smi".into(),
            devices,
            processes: Vec::new(), // ROCm per-process VRAM requires root; skip
        };
    }

    GpuRuntimeInfo {
        backend: "unavailable".into(),
        devices: Vec::new(),
        processes: Vec::new(),
    }
}

pub async fn collect_gpu_info(provider: &dyn CommandProvider) -> Vec<String> {
    if command_exists(provider, "nvidia-smi").await
        && let Ok(output) = provider.run("nvidia-smi", &[
                "--query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw",
                "--format=csv,noheader,nounits",
            ]).await
        && output.success
    {
        let mut rows = Vec::new();
        for line in output.stdout.lines().take(4) {
            let cols: Vec<&str> = line.split(',').map(|part| part.trim()).collect();
            if cols.len() >= 6 {
                rows.push(format!(
                    "{} {}°C util {}% mem {}/{} MiB power {}W",
                    cols[0], cols[1], cols[2], cols[3], cols[4], cols[5]
                ));
            } else {
                rows.push(line.trim().to_string());
            }
        }
        return rows;
    }

    if command_exists(provider, "rocm-smi").await
        && let Ok(output) = provider
            .run(
                "rocm-smi",
                &[
                    "--showproductname",
                    "--showtemp",
                    "--showuse",
                    "--showpower",
                ],
            )
            .await
        && output.success
    {
        return output
            .stdout
            .lines()
            .filter(|line| line.contains("GPU") || line.contains("card"))
            .take(6)
            .map(|line| line.trim().to_string())
            .collect();
    }

    if command_exists(provider, "lspci").await
        && let Ok(output) = provider.run("lspci", &[]).await
        && output.success
    {
        let rows: Vec<String> = output
            .stdout
            .lines()
            .filter(|line| {
                line.contains("VGA compatible controller") || line.contains("3D controller")
            })
            .take(4)
            .map(|line| line.trim().to_string())
            .collect();
        return rows;
    }

    Vec::new()
}

async fn collect_nvidia_gpu_runtime(
    provider: &dyn CommandProvider,
) -> Option<(Vec<GpuRuntimeDevice>, Vec<GpuProcessRow>)> {
    let devices_output = provider.run("nvidia-smi", &[
            "--query-gpu=index,uuid,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,fan.speed",
            "--format=csv,noheader,nounits",
        ]).await
        .ok()?;
    if !devices_output.success {
        return None;
    }

    let mut devices = Vec::new();
    for line in devices_output.stdout.lines() {
        let cols: Vec<&str> = line.split(',').map(|part| part.trim()).collect();
        if cols.len() < 9 {
            continue;
        }
        let index = cols[0].parse::<u32>().unwrap_or(0);
        devices.push(GpuRuntimeDevice {
            index,
            uuid: parse_optional_text(cols[1]),
            name: cols[2].to_string(),
            utilization_pct: parse_optional_f64(cols[3]),
            memory_used_mib: parse_optional_u64(cols[4]),
            memory_total_mib: parse_optional_u64(cols[5]),
            temperature_c: parse_optional_f64(cols[6]),
            power_w: parse_optional_f64(cols[7]),
            fan_pct: parse_optional_f64(cols[8]),
        });
    }

    let mut uuid_index_map = HashMap::new();
    for device in &devices {
        if let Some(uuid) = &device.uuid {
            uuid_index_map.insert(uuid.clone(), device.index);
        }
    }

    let proc_output = provider
        .run(
            "nvidia-smi",
            &[
                "--query-compute-apps=gpu_uuid,pid,process_name,used_gpu_memory",
                "--format=csv,noheader,nounits",
            ],
        )
        .await
        .ok();
    let mut processes = Vec::new();
    if let Some(output) = proc_output
        && output.success
    {
        for line in output.stdout.lines() {
            let cols: Vec<&str> = line.split(',').map(|part| part.trim()).collect();
            if cols.len() < 4 {
                continue;
            }
            let pid = cols[1].parse::<u32>().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let used_memory_mib = parse_optional_u64(cols[3]);
            processes.push(GpuProcessRow {
                gpu_index: uuid_index_map.get(cols[0]).copied(),
                pid,
                process_name: parse_optional_text(cols[2]).unwrap_or_else(|| "-".into()),
                used_memory_mib,
            });
        }
    }
    if processes.is_empty() {
        processes.extend(collect_nvidia_pmon_processes(provider).await);
    }
    processes.sort_by_key(|row| Reverse(row.used_memory_mib.unwrap_or(0)));

    Some((devices, processes))
}

async fn collect_nvidia_pmon_processes(provider: &dyn CommandProvider) -> Vec<GpuProcessRow> {
    let output = provider.run("nvidia-smi", &["pmon", "-c", "1"]).await;
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for line in output.stdout.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let Ok(gpu_index) = cols[0].parse::<u32>() else {
            continue;
        };
        let Ok(pid) = cols[1].parse::<u32>() else {
            continue;
        };
        if pid == 0 {
            continue;
        }
        let process_name = read_process_name_by_pid(pid)
            .unwrap_or_else(|| cols.last().unwrap_or(&"-").to_string());
        rows.push(GpuProcessRow {
            gpu_index: Some(gpu_index),
            pid,
            process_name,
            used_memory_mib: None,
        });
    }
    rows
}

async fn collect_rocm_gpu_runtime(provider: &dyn CommandProvider) -> Option<Vec<GpuRuntimeDevice>> {
    if let Some(devices) = collect_rocm_json(provider).await {
        return Some(devices);
    }
    collect_rocm_plain_text(provider).await
}

async fn collect_rocm_json(provider: &dyn CommandProvider) -> Option<Vec<GpuRuntimeDevice>> {
    let output = provider
        .run(
            "rocm-smi",
            &[
                "--showproductname",
                "--showuse",
                "--showtemp",
                "--showmeminfo",
                "vram",
                "--showpower",
                "--showfan",
                "--json",
            ],
        )
        .await
        .ok()?;
    if !output.success {
        return None;
    }
    let text = &output.stdout;
    rocm_parse_json(text)
}

fn rocm_parse_json(text: &str) -> Option<Vec<GpuRuntimeDevice>> {
    let mut devices: Vec<GpuRuntimeDevice> = Vec::new();
    let mut remaining = text;
    while let Some(card_start) = remaining.find("\"card") {
        remaining = &remaining[card_start + 1..];
        let name_end = remaining.find('"').unwrap_or(0);
        let card_name = &remaining[..name_end];

        let Ok(idx) = card_name.trim_start_matches("card").parse::<u32>() else {
            continue;
        };

        let brace_start = match remaining.find('{') {
            Some(pos) => pos,
            None => break,
        };
        let obj_text = &remaining[brace_start..];
        let brace_end = find_matching_brace(obj_text).unwrap_or(obj_text.len());
        let card_obj = &obj_text[1..brace_end];

        let get = |key: &str| -> Option<String> {
            let needle = format!("\"{key}\"");
            let pos = card_obj.find(&needle)?;
            let after_key = &card_obj[pos + needle.len()..];
            let colon = after_key.find(':')? + 1;
            let after_colon = after_key[colon..].trim();
            if let Some(inner) = after_colon.strip_prefix('"') {
                let end = inner.find('"').unwrap_or(inner.len());
                Some(inner[..end].to_string())
            } else {
                let end = after_colon
                    .find(|ch: char| !ch.is_ascii_digit() && ch != '.' && ch != '-')
                    .unwrap_or(after_colon.len());
                Some(after_colon[..end].to_string())
            }
        };

        let name = get("Card series")
            .or_else(|| get("Card model"))
            .or_else(|| get("GPU ID"))
            .unwrap_or_else(|| format!("AMD GPU {idx}"));

        let utilization_pct = get("GPU use (%)").as_deref().and_then(parse_optional_f64);

        let temperature_c = get("Temperature (Sensor edge) (C)")
            .or_else(|| get("Temperature (Sensor junction) (C)"))
            .or_else(|| get("Temperature (Sensor mem) (C)"))
            .as_deref()
            .and_then(parse_optional_f64);

        let power_w = get("Average Graphics Package Power (W)")
            .or_else(|| get("Current Socket Graphics Package Power (W)"))
            .as_deref()
            .and_then(parse_optional_f64);

        let fan_pct = get("Fan speed (%)").as_deref().and_then(parse_optional_f64);

        let memory_total_mib = get("VRAM Total Memory (B)")
            .as_deref()
            .and_then(|v| v.parse::<u64>().ok())
            .map(|b| b / (1024 * 1024));
        let memory_used_mib = get("VRAM Total Used Memory (B)")
            .as_deref()
            .and_then(|v| v.parse::<u64>().ok())
            .map(|b| b / (1024 * 1024));

        devices.push(GpuRuntimeDevice {
            index: idx,
            uuid: None,
            name,
            utilization_pct,
            memory_used_mib,
            memory_total_mib,
            temperature_c,
            power_w,
            fan_pct,
        });

        remaining = &remaining[brace_start + brace_end..];
    }
    if devices.is_empty() {
        None
    } else {
        Some(devices)
    }
}

fn find_matching_brace(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

async fn collect_rocm_plain_text(provider: &dyn CommandProvider) -> Option<Vec<GpuRuntimeDevice>> {
    let output = provider
        .run(
            "rocm-smi",
            &[
                "--showproductname",
                "--showuse",
                "--showtemp",
                "--showpower",
                "--showfan",
            ],
        )
        .await
        .ok()?;
    if !output.success {
        return None;
    }
    let text = &output.stdout;
    let mut gpu_blocks: HashMap<u32, Vec<(String, String)>> = HashMap::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("GPU[")
            && let Some(bracket_end) = trimmed.find(']')
            && let Ok(idx) = trimmed[4..bracket_end].parse::<u32>()
            && let Some(rest) = trimmed[bracket_end + 1..].split_once(':').map(|x| x.1)
        {
            let rest = rest.trim();
            if let Some((k, v)) = rest.split_once(':') {
                gpu_blocks
                    .entry(idx)
                    .or_default()
                    .push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }

    if gpu_blocks.is_empty() {
        return collect_rocm_concise(provider, text);
    }

    let mut devices: Vec<GpuRuntimeDevice> = gpu_blocks
        .iter()
        .map(|(&idx, kvs)| {
            let get = |key: &str| -> Option<String> {
                kvs.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v.clone())
            };
            let name = get("Card series")
                .or_else(|| get("Card model"))
                .unwrap_or_else(|| format!("AMD GPU {idx}"));
            GpuRuntimeDevice {
                index: idx,
                uuid: None,
                name,
                utilization_pct: get("GPU use (%)").as_deref().and_then(parse_optional_f64),
                temperature_c: get("Temperature (Sensor edge) (C)")
                    .or_else(|| get("Temperature (Sensor junction) (C)"))
                    .as_deref()
                    .and_then(parse_optional_f64),
                power_w: get("Average Graphics Package Power (W)")
                    .as_deref()
                    .and_then(parse_optional_f64),
                fan_pct: get("Fan speed (%)").as_deref().and_then(parse_optional_f64),
                memory_used_mib: None,
                memory_total_mib: None,
            }
        })
        .collect();
    devices.sort_by_key(|d| d.index);
    if devices.is_empty() {
        None
    } else {
        Some(devices)
    }
}

fn collect_rocm_concise(
    _provider: &dyn CommandProvider,
    text: &str,
) -> Option<Vec<GpuRuntimeDevice>> {
    let mut header_line: Option<Vec<&str>> = None;
    let mut devices = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('=') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.first() == Some(&"GPU") {
            header_line = Some(cols);
            continue;
        }
        if let Some(ref headers) = header_line
            && let Some(&gpu_str) = cols.first()
            && let Ok(idx) = gpu_str.parse::<u32>()
        {
            let col = |name: &str| -> Option<&str> {
                headers
                    .iter()
                    .position(|h| h.eq_ignore_ascii_case(name))
                    .and_then(|i| cols.get(i))
                    .copied()
            };
            let strip_suffix = |s: &str| -> Option<f64> { parse_optional_f64(s) };
            devices.push(GpuRuntimeDevice {
                index: idx,
                uuid: None,
                name: format!("AMD GPU {idx}"),
                utilization_pct: col("GPU%").and_then(strip_suffix),
                temperature_c: col("Temp").and_then(strip_suffix),
                power_w: col("AvgPwr").and_then(strip_suffix),
                fan_pct: col("Fan").and_then(strip_suffix),
                memory_used_mib: None,
                memory_total_mib: None,
            });
        }
    }
    if devices.is_empty() {
        None
    } else {
        Some(devices)
    }
}

async fn command_exists(provider: &dyn CommandProvider, binary: &str) -> bool {
    provider
        .run("which", &[binary])
        .await
        .is_ok_and(|output| output.success)
}

fn read_process_name_by_pid(pid: u32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

fn parse_optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("n/a") || trimmed == "-" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_optional_u64(value: &str) -> Option<u64> {
    let cleaned = value
        .trim()
        .trim_end_matches("MiB")
        .trim_end_matches("W")
        .trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("n/a") || cleaned == "-" {
        None
    } else {
        cleaned.parse::<u64>().ok()
    }
}

fn parse_optional_f64(value: &str) -> Option<f64> {
    let cleaned = value
        .trim()
        .trim_end_matches('%')
        .trim_end_matches('W')
        .trim();
    if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("n/a") || cleaned == "-" {
        None
    } else {
        cleaned.parse::<f64>().ok()
    }
}
