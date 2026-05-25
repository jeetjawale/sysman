use crate::app::App;
use crate::collectors::{self, RwLockExt};

impl App {
    pub(crate) async fn kill_selected_process(&mut self, force: bool) {
        let (pid, signal, action) = {
            let snapshot = self.snapshot.read_recovered();
            let Some(process) = self.selected_process(&snapshot) else {
                self.status_line = "No process selected".into();
                return;
            };
            (
                process.pid.clone(),
                if force { "-KILL" } else { "-TERM" },
                if force { "SIGKILL" } else { "SIGTERM" },
            )
        };

        let output = self.provider.run("kill", &[signal, &pid]).await;

        match output {
            Ok(output) if output.success => {
                self.status_line = format!("{action} sent to PID {pid}");
                self.refresh().await;
            }
            Ok(output) => {
                let stderr = output.stderr.trim().to_string();
                self.status_line = if stderr.is_empty() {
                    format!("Failed to send {action} to PID {pid}")
                } else {
                    format!("{action} failed for PID {pid}: {stderr}")
                };
            }
            Err(error) => {
                self.status_line = format!("Failed to run kill for PID {pid}: {error}");
            }
        }
    }

    pub(crate) async fn apply_renice_selected(&mut self) {
        let pid = {
            let snapshot = self.snapshot.read_recovered();
            let Some(process) = self.selected_process(&snapshot) else {
                self.status_line = "No process selected".into();
                return;
            };
            process.pid.clone()
        };
        let value = self.renice_value.trim();
        let Ok(nice) = value.parse::<i32>() else {
            self.status_line = format!("Invalid nice value: {value}");
            return;
        };
        if !(-20..=19).contains(&nice) {
            self.status_line = "Nice value must be in range -20..19".into();
            return;
        }

        let output = self
            .provider
            .run("renice", &[&nice.to_string(), "-p", &pid])
            .await;

        match output {
            Ok(output) if output.success => {
                self.status_line = format!("Set PID {pid} nice to {nice}");
                self.refresh().await;
            }
            Ok(output) => {
                let stderr = output.stderr.trim().to_string();
                self.status_line = if stderr.is_empty() {
                    format!("Renice failed for PID {pid}")
                } else {
                    format!("Renice failed for PID {pid}: {stderr}")
                };
            }
            Err(error) => {
                self.status_line = format!("Failed to run renice for PID {pid}: {error}");
            }
        }
    }

    pub(crate) async fn apply_pin_selected(&mut self) {
        if !cfg!(target_os = "linux") {
            self.status_line = "CPU affinity is currently supported on Linux only".into();
            return;
        }

        let (pid, cpu_cores) = {
            let snapshot = self.snapshot.read_recovered();
            let Some(process) = self.selected_process(&snapshot) else {
                self.status_line = "No process selected".into();
                return;
            };
            (process.pid.clone(), snapshot.cpu_cores)
        };

        let value = self.pin_core_value.trim();
        let Ok(core) = value.parse::<usize>() else {
            self.status_line = format!("Invalid CPU core: {value}");
            return;
        };
        if core >= cpu_cores {
            self.status_line = format!("CPU core out of range: 0..{}", cpu_cores.saturating_sub(1));
            return;
        }

        let output = self
            .provider
            .run("taskset", &["-cp", &core.to_string(), &pid])
            .await;

        match output {
            Ok(output) if output.success => {
                self.status_line = format!("Pinned PID {pid} to CPU core {core}");
                self.refresh().await;
            }
            Ok(output) => {
                let stderr = output.stderr.trim().to_string();
                self.status_line = if stderr.is_empty() {
                    format!("CPU pin failed for PID {pid}")
                } else {
                    format!("CPU pin failed for PID {pid}: {stderr}")
                };
            }
            Err(error) => {
                self.status_line = format!("Failed to run taskset for PID {pid}: {error}");
            }
        }
    }

    pub(crate) async fn kill_selected_connection(&mut self) {
        let conn = {
            let snapshot = self.snapshot.read_recovered();
            self.selected_connection(&snapshot).cloned()
        };
        let Some(conn) = conn else {
            self.status_line = "No connection selected".into();
            return;
        };
        match collectors::netstat::kill_connection(self.provider.as_ref(), &conn).await {
            Ok(msg) => {
                self.status_line = msg;
                self.refresh().await;
            }
            Err(error) => {
                self.status_line = error;
            }
        }
    }

    pub(crate) async fn block_selected_remote_ip(&mut self) {
        let conn = {
            let snapshot = self.snapshot.read_recovered();
            self.selected_connection(&snapshot).cloned()
        };
        let Some(conn) = conn else {
            self.status_line = "No connection selected".into();
            return;
        };
        match collectors::netstat::block_ip(self.provider.as_ref(), &conn.remote_ip).await {
            Ok(msg) => {
                self.status_line = msg;
                self.refresh().await;
            }
            Err(error) => {
                self.status_line = error;
            }
        }
    }

    pub(crate) async fn run_network_tools(&mut self) {
        let target = self.network_tool_value.trim();
        if target.is_empty() {
            self.status_line = "Network tools target is empty".into();
            return;
        }

        self.network_tool_output.clear();
        self.network_tool_output.push(format!("Target: {target}"));
        self.network_tool_output.push(String::new());
        self.network_tool_output.push("DNS".into());
        self.network_tool_output.extend(
            collectors::netstat::run_dns_lookup(self.provider.as_ref(), target, 6)
                .await
                .into_iter()
                .map(|line| format!("  {line}")),
        );
        self.network_tool_output.push(String::new());
        self.network_tool_output.push("Ping".into());
        self.network_tool_output.extend(
            collectors::netstat::run_ping(self.provider.as_ref(), target, 6)
                .await
                .into_iter()
                .map(|line| format!("  {line}")),
        );
        self.network_tool_output.push(String::new());
        self.network_tool_output.push("Traceroute".into());
        self.network_tool_output.extend(
            collectors::netstat::run_traceroute(self.provider.as_ref(), target, 6)
                .await
                .into_iter()
                .map(|line| format!("  {line}")),
        );
        self.network_tool_output.push(String::new());
        self.network_tool_output.push("HTTP probe".into());
        self.network_tool_output.extend(
            collectors::netstat::run_http_probe(self.provider.as_ref(), target, 4)
                .await
                .into_iter()
                .map(|line| format!("  {line}")),
        );
        self.status_line = format!("Network tools refreshed for {target}");
    }

    pub(crate) async fn act_on_selected_container(&mut self, action: &str) {
        let (id, name) = {
            let snapshot = self.snapshot.read_recovered();
            if snapshot.containers.is_empty() {
                self.status_line = "No containers found".into();
                return;
            }
            let index = self
                .container_scroll
                .min(snapshot.containers.len().saturating_sub(1));
            (
                snapshot.containers[index].id.clone(),
                snapshot.containers[index].name.clone(),
            )
        };

        match collectors::containers::act_on_container(self.provider.as_ref(), &id, action).await {
            Ok(_) => {
                self.status_line = format!("{} sent to container {} ({})", action, name, id);
                self.refresh().await;
            }
            Err(error) => {
                self.status_line = format!("Failed to {} container: {}", action, error);
            }
        }
    }

    pub(crate) async fn act_on_selected_service(&mut self, action: &str) {
        let service = {
            let snapshot = self.snapshot.read_recovered();
            let Some(service) = self.selected_service_name(&snapshot) else {
                self.status_line = "No service selected".into();
                return;
            };
            service
        };

        if let Err(error) = collectors::systemd::ensure_linux_systemd() {
            self.status_line = format!("{error}");
            return;
        }

        match collectors::systemd::run_systemctl(self.provider.as_ref(), &[action, &service]).await
        {
            Ok(_) => {
                self.status_line = format!("service {service}: {action} OK");
                self.refresh().await;
            }
            Err(error) => {
                self.status_line = format!("service {service}: {action} failed ({error})");
            }
        }
    }

    pub(crate) fn apply_settings(&mut self) {
        let Some(state) = self.settings_state.take() else {
            return;
        };

        if let Err(e) = state.working_config.save() {
            self.status_line = format!("Failed to save config: {}", e);
        } else {
            self.config = state.working_config;
            self.refresh_interval = tokio::time::Duration::from_millis(self.config.refresh_rate_ms);
            if let Some(tx) = &self.scheduler_tx {
                let _ = tx.send(crate::collectors::scheduler::ConfigCommand::ReloadPlugins(
                    self.config.enabled_plugins.clone(),
                ));
            }
            self.status_line = "Settings applied successfully".into();
        }
        self.settings_open = false;
    }
}
