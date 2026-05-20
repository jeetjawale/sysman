use super::CommandProvider;
use std::fs;

pub async fn collect_failed_logins(provider: &dyn CommandProvider) -> Vec<String> {
    let mut rows = Vec::new();
    if command_exists(provider, "journalctl").await
        && let Ok(output) = provider
            .run("journalctl", &["-n", "250", "--no-pager", "--output=short"])
            .await
        && output.success
    {
        rows.extend(
            output
                .stdout
                .lines()
                .filter(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower.contains("failed password")
                        || lower.contains("authentication failure")
                        || lower.contains("invalid user")
                })
                .rev()
                .take(6)
                .map(|line| line.trim().to_string()),
        );
    }

    if rows.is_empty() {
        for path in ["/var/log/auth.log", "/var/log/secure"] {
            if let Ok(content) = fs::read_to_string(path) {
                rows.extend(
                    content
                        .lines()
                        .filter(|line| {
                            let lower = line.to_ascii_lowercase();
                            lower.contains("failed password")
                                || lower.contains("authentication failure")
                                || lower.contains("invalid user")
                        })
                        .rev()
                        .take(6)
                        .map(|line| line.trim().to_string()),
                );
                if !rows.is_empty() {
                    break;
                }
            }
        }
    }

    rows
}

pub async fn collect_firewall_status(provider: &dyn CommandProvider) -> Vec<String> {
    if command_exists(provider, "ufw").await
        && let Ok(output) = provider.run("ufw", &["status"]).await
        && output.success
    {
        return output
            .stdout
            .lines()
            .take(4)
            .map(|line| line.trim().to_string())
            .collect();
    }

    if command_exists(provider, "firewall-cmd").await
        && let Ok(state) = provider.run("firewall-cmd", &["--state"]).await
        && state.success
    {
        let mut rows = vec![format!("firewalld: {}", state.stdout.trim())];
        if let Ok(zones) = provider.run("firewall-cmd", &["--get-active-zones"]).await
            && zones.success
        {
            rows.extend(
                zones
                    .stdout
                    .lines()
                    .take(3)
                    .map(|line| line.trim().to_string()),
            );
        }
        return rows;
    }

    if command_exists(provider, "iptables").await
        && let Ok(output) = provider.run("iptables", &["-L", "INPUT", "-n"]).await
        && output.success
    {
        return output
            .stdout
            .lines()
            .take(4)
            .map(|line| line.trim().to_string())
            .collect();
    }

    Vec::new()
}

pub async fn collect_security_modules(provider: &dyn CommandProvider) -> Vec<String> {
    let mut rows = Vec::new();

    let selinux = if let Ok(value) = fs::read_to_string("/sys/fs/selinux/enforce") {
        let mode = if value.trim() == "1" {
            "enforcing"
        } else {
            "permissive"
        };
        Some(format!("SELinux: {mode}"))
    } else if command_exists(provider, "getenforce").await {
        provider
            .run("getenforce", &[])
            .await
            .ok()
            .filter(|output| output.success)
            .map(|output| format!("SELinux: {}", output.stdout.trim()))
    } else {
        None
    };
    rows.push(selinux.unwrap_or_else(|| "SELinux: unavailable".into()));

    let apparmor = if let Ok(value) = fs::read_to_string("/sys/module/apparmor/parameters/enabled")
    {
        if value.trim().eq_ignore_ascii_case("y") {
            let profiles = fs::read_to_string("/sys/kernel/security/apparmor/profiles")
                .ok()
                .map(|content| content.lines().count())
                .unwrap_or(0);
            format!("AppArmor: enabled ({profiles} profiles)")
        } else {
            "AppArmor: disabled".into()
        }
    } else if command_exists(provider, "aa-status").await {
        provider
            .run("aa-status", &[])
            .await
            .ok()
            .filter(|output| output.success)
            .and_then(|output| {
                output
                    .stdout
                    .lines()
                    .find(|line| line.contains("profiles are loaded"))
                    .map(|line| format!("AppArmor: {}", line.trim()))
            })
            .unwrap_or_else(|| "AppArmor: unavailable".into())
    } else {
        "AppArmor: unavailable".into()
    };
    rows.push(apparmor);

    rows
}

async fn command_exists(provider: &dyn CommandProvider, binary: &str) -> bool {
    provider
        .run("which", &[binary])
        .await
        .is_ok_and(|output| output.success)
}
