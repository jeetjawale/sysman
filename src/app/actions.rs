use crate::app::App;
use crate::collectors::{self, RwLockExt};
use std::sync::Arc;
use super::NetworkToolsEvent;

impl App {
    pub(crate) async fn kill_selected_process(&mut self, force: bool) {
        let targets: Vec<String> = {
            let snapshot = self.snapshot.read_recovered();
            if !self.selected_pids.is_empty() {
                self.selected_pids.iter().cloned().collect()
            } else if let Some(process) = self.selected_process(&snapshot) {
                vec![process.pid.clone()]
            } else {
                Vec::new()
            }
        };

        if targets.is_empty() {
            self.status_line = "No process selected".into();
            return;
        }

        let mut success_count = 0;
        let mut last_error = String::new();
        let signal = if force { "-KILL" } else { "-TERM" };
        let action = if force { "SIGKILL" } else { "SIGTERM" };

        for pid in &targets {
            match self.provider.run("kill", &[signal, pid]).await {
                Ok(output) if output.success => success_count += 1,
                Ok(output) => last_error = output.stderr.trim().to_string(),
                Err(error) => last_error = error.to_string(),
            }
        }

        if success_count == targets.len() {
            self.status_line = format!("Sent {action} to {success_count} process(es)");
            self.selected_pids.clear();
        } else {
            self.status_line = format!(
                "Sent {action} to {}/{} process(es). Last error: {}",
                success_count,
                targets.len(),
                last_error
            );
        }
        self.refresh().await;
    }

    pub(crate) async fn apply_renice_selected(&mut self) {
        let targets: Vec<String> = {
            let snapshot = self.snapshot.read_recovered();
            if !self.selected_pids.is_empty() {
                self.selected_pids.iter().cloned().collect()
            } else if let Some(process) = self.selected_process(&snapshot) {
                vec![process.pid.clone()]
            } else {
                Vec::new()
            }
        };

        if targets.is_empty() {
            self.status_line = "No process selected".into();
            return;
        }

        let value = self.renice_value.trim();
        let Ok(nice) = value.parse::<i32>() else {
            self.status_line = format!("Invalid nice value: {value}");
            return;
        };
        if !(-20..=19).contains(&nice) {
            self.status_line = "Nice value must be in range -20..19".into();
            return;
        }

        let mut success_count = 0;
        let mut last_error = String::new();

        for pid in &targets {
            match self
                .provider
                .run("renice", &[&nice.to_string(), "-p", pid])
                .await
            {
                Ok(output) if output.success => success_count += 1,
                Ok(output) => last_error = output.stderr.trim().to_string(),
                Err(error) => last_error = error.to_string(),
            }
        }

        if success_count == targets.len() {
            self.status_line = format!("Reniced {success_count} process(es) to {nice}");
            self.selected_pids.clear();
        } else {
            self.status_line = format!(
                "Reniced {}/{} process(es). Last error: {}",
                success_count,
                targets.len(),
                last_error
            );
        }
        self.refresh().await;
    }

    pub(crate) async fn apply_pin_selected(&mut self) {
        if !cfg!(target_os = "linux") {
            self.status_line = "CPU affinity is currently supported on Linux only".into();
            return;
        }

        let (targets, cpu_cores) = {
            let snapshot = self.snapshot.read_recovered();
            let pids: Vec<String> = if !self.selected_pids.is_empty() {
                self.selected_pids.iter().cloned().collect()
            } else if let Some(process) = self.selected_process(&snapshot) {
                vec![process.pid.clone()]
            } else {
                Vec::new()
            };
            (pids, snapshot.cpu_cores)
        };

        if targets.is_empty() {
            self.status_line = "No process selected".into();
            return;
        }

        let value = self.pin_core_value.trim();
        let Ok(core) = value.parse::<usize>() else {
            self.status_line = format!("Invalid CPU core: {value}");
            return;
        };
        if core >= cpu_cores {
            self.status_line = format!("CPU core out of range: 0..{}", cpu_cores.saturating_sub(1));
            return;
        }

        let mut success_count = 0;
        let mut last_error = String::new();

        for pid in &targets {
            match self
                .provider
                .run("taskset", &["-cp", &core.to_string(), pid])
                .await
            {
                Ok(output) if output.success => success_count += 1,
                Ok(output) => last_error = output.stderr.trim().to_string(),
                Err(error) => last_error = error.to_string(),
            }
        }

        if success_count == targets.len() {
            self.status_line = format!("Pinned {success_count} process(es) to CPU core {core}");
            self.selected_pids.clear();
        } else {
            self.status_line = format!(
                "Pinned {}/{} process(es). Last error: {}",
                success_count,
                targets.len(),
                last_error
            );
        }
        self.refresh().await;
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

        if target.starts_with('-') {
            self.status_line = "Invalid target: cannot start with a dash".into();
            return;
        }

        let (tx, rx) = std::sync::mpsc::channel();
        self.network_tools_receiver = Some(rx);

        let provider = Arc::clone(&self.provider);
        let target = target.to_string();

        self.status_line = format!("Running network diagnostics for {}...", target);
        self.network_tool_output.clear();
        self.network_tool_output.push(format!("Target: {target}"));
        self.network_tool_output.push(String::new());
        self.network_tool_output.push("Running diagnostics...".into());

        tokio::spawn(async move {
            let mut output = Vec::new();
            output.push(format!("Target: {target}"));
            output.push(String::new());

            // 1. DNS
            let _ = tx.send(NetworkToolsEvent::Update({
                let mut temp = output.clone();
                temp.push("DNS (running...)".into());
                temp
            }));
            let dns = collectors::netstat::run_dns_lookup(provider.as_ref(), &target, 6).await;
            output.push("DNS".into());
            output.extend(dns.into_iter().map(|line| format!("  {line}")));
            output.push(String::new());

            // 2. Ping
            let _ = tx.send(NetworkToolsEvent::Update({
                let mut temp = output.clone();
                temp.push("Ping (running...)".into());
                temp
            }));
            let ping = collectors::netstat::run_ping(provider.as_ref(), &target, 6).await;
            output.push("Ping".into());
            output.extend(ping.into_iter().map(|line| format!("  {line}")));
            output.push(String::new());

            // 3. Traceroute
            let _ = tx.send(NetworkToolsEvent::Update({
                let mut temp = output.clone();
                temp.push("Traceroute (running...)".into());
                temp
            }));
            let trace = collectors::netstat::run_traceroute(provider.as_ref(), &target, 6).await;
            output.push("Traceroute".into());
            output.extend(trace.into_iter().map(|line| format!("  {line}")));
            output.push(String::new());

            // 4. HTTP Probe
            let _ = tx.send(NetworkToolsEvent::Update({
                let mut temp = output.clone();
                temp.push("HTTP Probe (running...)".into());
                temp
            }));
            let http = collectors::netstat::run_http_probe(provider.as_ref(), &target, 4).await;
            output.push("HTTP probe".into());
            output.extend(http.into_iter().map(|line| format!("  {line}")));

            let status = format!("Network diagnostics complete for {target}");
            let _ = tx.send(NetworkToolsEvent::Complete {
                output,
                status,
            });
        });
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
        let targets: Vec<String> = {
            let snapshot = self.snapshot.read_recovered();
            if !self.selected_services.is_empty() {
                self.selected_services.iter().cloned().collect()
            } else if let Some(service) = self.selected_service_name(&snapshot) {
                vec![service]
            } else {
                Vec::new()
            }
        };

        if targets.is_empty() {
            self.status_line = "No service selected".into();
            return;
        }

        if let Err(error) = collectors::systemd::ensure_linux_systemd() {
            self.status_line = format!("{error}");
            return;
        }

        let mut success_count = 0;
        let mut last_error = String::new();

        for service in &targets {
            match collectors::systemd::run_systemctl(self.provider.as_ref(), &[action, service])
                .await
            {
                Ok(_) => success_count += 1,
                Err(error) => last_error = error.to_string(),
            }
        }

        if success_count == targets.len() {
            self.status_line = format!("{action} OK for {success_count} service(s)");
            self.selected_services.clear();
        } else {
            self.status_line = format!(
                "{action} OK for {}/{} service(s). Last error: {}",
                success_count,
                targets.len(),
                last_error
            );
        }
        self.refresh().await;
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
