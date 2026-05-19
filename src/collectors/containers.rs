use crate::collectors::CommandProvider;
use anyhow::Result;
use async_trait::async_trait;
use std::any::Any;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerRow {
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub cpu: String,
    pub memory: String,
    pub net_io: String,
    pub block_io: String,
    pub pids: u32,
}

pub struct ContainersCollector;

#[async_trait]
impl crate::collectors::Collector for ContainersCollector {
    fn metadata(&self) -> crate::collectors::CollectorMeta {
        crate::collectors::CollectorMeta {
            id: "containers",
            name: "Containers",
            strategy: crate::collectors::RefreshStrategy::Fixed(std::time::Duration::from_secs(5)),
            priority: 10,
        }
    }

    async fn collect(
        &self,
        provider: &dyn crate::collectors::CommandProvider,
        previous: Option<&crate::collectors::Snapshot>,
    ) -> Result<crate::collectors::CollectorOutput, crate::collectors::CollectorError> {
        let rows_result = match collect_docker(provider).await {
            Ok(rows) => Ok(rows),
            Err(e) => match collect_podman(provider).await {
                Ok(rows) => Ok(rows),
                Err(pe) => Err(format!("Docker: {}\nPodman: {}", e, pe)),
            },
        };

        let mut rows = match rows_result {
            Ok(r) => r,
            Err(e) => {
                return Ok(crate::collectors::CollectorOutput {
                    collector_id: "containers",
                    payload: None,
                    error: Some(e),
                });
            }
        };

        // Best-effort sort by CPU usage descending
        rows.sort_by(|a, b| {
            let a_cpu = a.cpu.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
            let b_cpu = b.cpu.trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
            b_cpu.total_cmp(&a_cpu).then_with(|| a.name.cmp(&b.name))
        });

        let payload = if let Some(prev) = previous
            && prev.containers == rows
        {
            None
        } else {
            Some(Box::new(rows) as Box<dyn Any + Send + Sync>)
        };

        Ok(crate::collectors::CollectorOutput {
            collector_id: "containers",
            payload,
            error: None,
        })
    }
}

async fn collect_docker(provider: &dyn CommandProvider) -> Result<Vec<ContainerRow>> {
    let output = provider
        .run(
            "docker",
            &[
                "stats",
                "--no-stream",
                "--format",
                "{{.ID}}|{{.Name}}|{{.CPUPerc}}|{{.MemUsage}}|{{.NetIO}}|{{.BlockIO}}|{{.PIDs}}",
            ],
        )
        .await
        .map_err(|e| anyhow::anyhow!("Docker stats command failed: {}", e))?;

    if !output.success {
        return Err(anyhow::anyhow!("Docker stats failed: {}", output.stderr));
    }

    let stdout = output.stdout;
    let mut rows = Vec::new();

    // Also get images from 'docker ps' because 'stats' doesn't show them clearly
    let ps_output = provider
        .run(
            "docker",
            &["ps", "--format", "{{.ID}}|{{.Image}}|{{.Status}}"],
        )
        .await?;
    let mut ps_info = std::collections::HashMap::new();
    if ps_output.success {
        for line in ps_output.stdout.lines() {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() >= 3 {
                ps_info.insert(
                    parts[0].to_string(),
                    (parts[1].to_string(), parts[2].to_string()),
                );
            }
        }
    }

    for line in stdout.lines() {
        let cols: Vec<&str> = line.split('|').collect();
        if cols.len() >= 7 {
            let id = cols[0].to_string();
            let (image, status) = ps_info
                .get(&id)
                .cloned()
                .unwrap_or(("-".into(), "-".into()));
            rows.push(ContainerRow {
                id,
                name: cols[1].into(),
                image,
                status,
                cpu: cols[2].into(),
                memory: cols[3].into(),
                net_io: cols[4].into(),
                block_io: cols[5].into(),
                pids: cols[6].parse().unwrap_or(0),
            });
        }
    }

    Ok(rows)
}

async fn collect_podman(provider: &dyn CommandProvider) -> Result<Vec<ContainerRow>> {
    let output = provider
        .run(
            "podman",
            &[
                "stats",
                "--no-stream",
                "--format",
                "{{.ID}}|{{.Name}}|{{.CPUPerc}}|{{.MemUsage}}|{{.NetIO}}|{{.BlockIO}}|{{.PIDs}}",
            ],
        )
        .await
        .map_err(|e| anyhow::anyhow!("Podman stats command failed: {}", e))?;

    if !output.success {
        return Err(anyhow::anyhow!("Podman stats failed: {}", output.stderr));
    }

    let stdout = output.stdout;
    let mut rows = Vec::new();

    let ps_output = provider
        .run(
            "podman",
            &["ps", "--format", "{{.ID}}|{{.Image}}|{{.Status}}"],
        )
        .await?;
    let mut ps_info = std::collections::HashMap::new();
    if ps_output.success {
        for line in ps_output.stdout.lines() {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() >= 3 {
                ps_info.insert(
                    parts[0].to_string(),
                    (parts[1].to_string(), parts[2].to_string()),
                );
            }
        }
    }

    for line in stdout.lines() {
        let cols: Vec<&str> = line.split('|').collect();
        if cols.len() >= 7 {
            let id = cols[0].to_string();
            let (image, status) = ps_info
                .get(&id)
                .cloned()
                .unwrap_or(("-".into(), "-".into()));
            rows.push(ContainerRow {
                id,
                name: cols[1].into(),
                image,
                status,
                cpu: cols[2].into(),
                memory: cols[3].into(),
                net_io: cols[4].into(),
                block_io: cols[5].into(),
                pids: cols[6].parse().unwrap_or(0),
            });
        }
    }

    Ok(rows)
}

pub async fn act_on_container(
    provider: &dyn CommandProvider,
    id: &str,
    action: &str,
) -> Result<()> {
    // Try docker first, then podman
    let output = provider.run("docker", &[action, id]).await;
    match output {
        Ok(out) if out.success => Ok(()),
        _ => {
            let out = provider.run("podman", &[action, id]).await?;
            if out.success {
                Ok(())
            } else {
                Err(anyhow::anyhow!(
                    "Command failed. Docker/Podman both failed. Stderr: {}",
                    out.stderr.trim()
                ))
            }
        }
    }
}

pub async fn get_container_logs(
    provider: &dyn CommandProvider,
    id: &str,
    limit: usize,
) -> Result<Vec<String>> {
    let limit_str = limit.to_string();
    let output = provider
        .run("docker", &["logs", "--tail", &limit_str, id])
        .await;
    let output = match output {
        Ok(out) if out.success => out,
        _ => {
            provider
                .run("podman", &["logs", "--tail", &limit_str, id])
                .await?
        }
    };

    if output.success {
        let stdout = output.stdout;
        Ok(stdout.lines().map(|s| s.to_string()).collect())
    } else {
        Err(anyhow::anyhow!(
            "Failed to get logs for container {}: {}",
            id,
            output.stderr.trim()
        ))
    }
}
