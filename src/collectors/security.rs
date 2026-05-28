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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collectors::provider::{CommandOutput, MockBehavior, MockProvider};
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_failed_logins_parsing() {
        let mut responses = HashMap::new();
        responses.insert(
            "which journalctl".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/bin/journalctl\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "journalctl -n 250 --no-pager --output=short".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
May 25 10:00:00 host sshd[123]: Invalid user admin from 1.2.3.4
May 25 10:01:00 host sshd[123]: Failed password for root from 1.2.3.4 port 12345 ssh2
May 25 10:02:00 host login[456]: pam_unix(login:auth): authentication failure; logname= uid=0 euid=0 tty=tty1 ruser= rhost=  user=root
May 25 10:03:00 host sshd[123]: Connection closed by 1.2.3.4
".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );

        let provider = MockProvider { responses };
        let failed_logins = collect_failed_logins(&provider).await;

        assert_eq!(failed_logins.len(), 3);
        assert!(failed_logins[0].contains("authentication failure"));
        assert!(failed_logins[1].contains("Failed password"));
        assert!(failed_logins[2].contains("Invalid user"));
    }

    #[tokio::test]
    async fn test_firewall_status_ufw() {
        let mut responses = HashMap::new();
        responses.insert(
            "which ufw".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/sbin/ufw\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "ufw status".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
Status: active

To                         Action      From
--                         ------      ----
22/tcp                     ALLOW       Anywhere
"
                .to_string(),
                stderr: String::new(),
                success: true,
            }),
        );

        let provider = MockProvider { responses };
        let status = collect_firewall_status(&provider).await;
        assert_eq!(status.len(), 4);
        assert_eq!(status[0], "Status: active");
    }

    #[tokio::test]
    async fn test_security_modules_mock() {
        let mut responses = HashMap::new();
        responses.insert(
            "which getenforce".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/sbin/getenforce\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "getenforce".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "Enforcing\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "which aa-status".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/sbin/aa-status\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "aa-status".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
apparmor module is loaded.
6 profiles are loaded.
"
                .to_string(),
                stderr: String::new(),
                success: true,
            }),
        );

        let provider = MockProvider { responses };
        let security = collect_security_modules(&provider).await;
        assert_eq!(security.len(), 2);
        assert!(security[0].contains("SELinux"));
        assert!(security[1].contains("AppArmor"));
    }
}
