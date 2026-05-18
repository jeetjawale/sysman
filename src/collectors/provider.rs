use anyhow::Result;
use async_trait::async_trait;

#[async_trait]
pub trait CommandProvider: Send + Sync {
    async fn run(&self, command: &str, args: &[&str]) -> Result<CommandOutput>;
}

#[derive(Debug, Clone, Default)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
}

pub struct RealProvider;

#[async_trait]
impl CommandProvider for RealProvider {
    async fn run(&self, command: &str, args: &[&str]) -> Result<CommandOutput> {
        let mut out = tokio::process::Command::new(command)
            .args(args)
            .output()
            .await?;

        // If the command failed with a permission-like error, try with sudo non-interactive.
        // List of common tools that often require root for full functionality.
        let priv_commands = [
            "smartctl",
            "dmidecode",
            "ethtool",
            "nvme",
            "ip",
            "ss",
            "iptables",
            "ufw",
            "systemctl",
            "docker",
            "podman",
        ];

        let stderr_lower = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
        let look_like_permission = !out.status.success()
            && (stderr_lower.contains("permission denied")
                || stderr_lower.contains("must be root")
                || stderr_lower.contains("privileged"));

        if priv_commands.contains(&command) && look_like_permission {
            let mut sudo_args = vec!["-n", command];
            sudo_args.extend_from_slice(args);
            if let Ok(sudo_out) = tokio::process::Command::new("sudo")
                .args(&sudo_args)
                .output()
                .await
                && sudo_out.status.success()
            {
                out = sudo_out;
            }
        }

        Ok(CommandOutput {
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
            success: out.status.success(),
        })
    }
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub enum MockBehavior {
    Success(CommandOutput),
    ExitFailure {
        stderr: String,
    },
    #[allow(dead_code)]
    Timeout,
}

#[cfg(test)]
pub struct MockProvider {
    pub responses: std::collections::HashMap<String, MockBehavior>,
}

#[cfg(test)]
#[async_trait]
impl CommandProvider for MockProvider {
    async fn run(&self, command: &str, args: &[&str]) -> Result<CommandOutput> {
        let key = format!("{} {}", command, args.join(" "));
        match self.responses.get(&key) {
            Some(MockBehavior::Success(out)) => Ok(out.clone()),
            Some(MockBehavior::ExitFailure { stderr }) => Ok(CommandOutput {
                stdout: String::new(),
                stderr: stderr.clone(),
                success: false,
            }),
            Some(MockBehavior::Timeout) => Err(anyhow::anyhow!("Command timed out")),
            None => Err(anyhow::anyhow!("Mock response not found for: {key}")),
        }
    }
}

#[cfg(test)]
mod resilience_tests {
    use super::*;
    use std::collections::HashMap;

    #[tokio::test]
    async fn test_mock_provider_fault_injection() {
        let mut responses = HashMap::new();
        responses.insert(
            "ls -l".to_string(),
            MockBehavior::ExitFailure {
                stderr: "permission denied".into(),
            },
        );

        let provider = MockProvider { responses };
        let result = provider.run("ls", &["-l"]).await.unwrap();
        assert!(!result.success);
        assert_eq!(result.stderr, "permission denied");
    }
}
