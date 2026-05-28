use super::CommandProvider;

pub async fn collect_logged_in_users(provider: &dyn CommandProvider) -> Vec<String> {
    if !command_exists(provider, "who").await {
        return Vec::new();
    }
    let Ok(output) = provider.run("who", &[]).await else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    output
        .stdout
        .lines()
        .take(6)
        .map(|line| line.trim().to_string())
        .collect()
}

pub async fn collect_login_history(provider: &dyn CommandProvider) -> Vec<String> {
    if !command_exists(provider, "last").await {
        return Vec::new();
    }
    let Ok(output) = provider.run("last", &["-n", "6"]).await else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    output
        .stdout
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.contains("wtmp begins"))
        .take(6)
        .map(|line| line.trim().to_string())
        .collect()
}

pub async fn collect_ssh_sessions(provider: &dyn CommandProvider) -> Vec<String> {
    let mut rows = Vec::new();
    if command_exists(provider, "ss").await
        && let Ok(output) = provider.run("ss", &["-tnp"]).await
        && output.success
    {
        rows.extend(
            output
                .stdout
                .lines()
                .filter(|line| line.contains("ESTAB") && line.contains(":22"))
                .take(6)
                .map(|line| line.trim().to_string()),
        );
    }

    if rows.is_empty()
        && command_exists(provider, "who").await
        && let Ok(output) = provider.run("who", &[]).await
        && output.success
    {
        rows.extend(
            output
                .stdout
                .lines()
                .filter(|line| line.contains("pts/") && line.contains('('))
                .take(6)
                .map(|line| line.trim().to_string()),
        );
    }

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
    async fn test_collect_users_mock() {
        let mut responses = HashMap::new();
        responses.insert(
            "which who".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/bin/who\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "who ".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
j33t     tty7         2026-05-25 08:30 (:0)
j33t     pts/0        2026-05-25 08:31 (192.168.1.5)
"
                .to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "which last".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/bin/last\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "last -n 6".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
j33t     pts/0        192.168.1.5      Mon May 25 08:31   still logged in
reboot   system boot  7.0.9-202.fc44   Mon May 25 08:29   still running

wtmp begins Mon May 25 08:29:01 2026
"
                .to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "which ss".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "/usr/sbin/ss\n".to_string(),
                stderr: String::new(),
                success: true,
            }),
        );
        responses.insert(
            "ss -tnp".to_string(),
            MockBehavior::Success(CommandOutput {
                stdout: "\
ESTAB      0      0   192.168.1.100:22    192.168.1.5:54321   users:((\"sshd\",pid=1234,fd=3))
"
                .to_string(),
                stderr: String::new(),
                success: true,
            }),
        );

        let provider = MockProvider { responses };

        let logged_in = collect_logged_in_users(&provider).await;
        assert_eq!(logged_in.len(), 2);
        assert!(logged_in[0].starts_with("j33t     tty7"));

        let history = collect_login_history(&provider).await;
        assert_eq!(history.len(), 2);
        assert!(history[0].contains("still logged in"));
        assert!(!history.iter().any(|l| l.contains("wtmp begins")));

        let ssh = collect_ssh_sessions(&provider).await;
        assert_eq!(ssh.len(), 1);
        assert!(ssh[0].contains("192.168.1.100:22"));
    }
}
