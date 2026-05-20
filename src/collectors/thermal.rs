use super::CommandProvider;
use std::fs;

pub async fn collect_temperatures(provider: &dyn CommandProvider) -> Vec<String> {
    let mut rows = Vec::new();
    if command_exists(provider, "sensors").await
        && let Ok(output) = provider.run("sensors", &[]).await
        && output.success
    {
        for line in output.stdout.lines() {
            let trimmed = line.trim();
            if trimmed.contains("°C") && !trimmed.is_empty() {
                rows.push(trimmed.to_string());
            }
            if rows.len() >= 6 {
                break;
            }
        }
    }

    if rows.is_empty() {
        let Ok(entries) = fs::read_dir("/sys/class/thermal") else {
            return rows;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let base = entry.path();
            let temp = fs::read_to_string(base.join("temp")).ok();
            let zone_type = fs::read_to_string(base.join("type"))
                .ok()
                .map(|value| value.trim().to_string())
                .unwrap_or_else(|| name.to_string());
            if let Some(temp) = temp
                && let Ok(raw) = temp.trim().parse::<i64>()
            {
                let c = raw as f64 / 1000.0;
                rows.push(format!("{zone_type}: {c:.1}°C"));
            }
            if rows.len() >= 6 {
                break;
            }
        }
    }
    rows
}

pub fn collect_battery_info() -> Vec<String> {
    let mut rows = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return rows;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let supply_type = fs::read_to_string(path.join("type"))
            .ok()
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        if supply_type != "Battery" {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let status = fs::read_to_string(path.join("status"))
            .ok()
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| "unknown".into());
        let capacity = fs::read_to_string(path.join("capacity"))
            .ok()
            .map(|value| value.trim().to_string())
            .unwrap_or_else(|| "?".into());

        let power_mw = fs::read_to_string(path.join("power_now"))
            .ok()
            .and_then(|value| value.trim().parse::<f64>().ok().map(|v| v / 1_000_000.0))
            .or_else(|| {
                fs::read_to_string(path.join("current_now"))
                    .ok()
                    .and_then(|value| value.trim().parse::<f64>().ok().map(|v| v / 1_000_000.0))
            });

        let line = if let Some(power) = power_mw {
            format!("{name}: {status} {capacity}% {power:.1}W")
        } else {
            format!("{name}: {status} {capacity}%")
        };
        rows.push(line);
    }
    rows
}

async fn command_exists(provider: &dyn CommandProvider, binary: &str) -> bool {
    provider
        .run("which", &[binary])
        .await
        .is_ok_and(|output| output.success)
}
