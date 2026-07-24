use crate::app::{App, ConfirmationAction, Tab};
use crate::collectors::RwLockExt;
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    /// Handle a key press. Returns `true` if the app should quit.
    pub(crate) async fn handle_key(&mut self, key: KeyEvent) -> bool {
        if let Some(ref dialog) = self.overlay.confirmation {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.confirmation = None;
                }
                KeyCode::Enter => {
                    let action = dialog.action.clone();
                    self.overlay.confirmation = None;
                    match action {
                        ConfirmationAction::KillProcess {
                            pids,
                            name: _,
                            force,
                        } => {
                            self.kill_processes_confirmed(pids, force).await;
                        }
                        ConfirmationAction::KillConnection { local, remote } => {
                            self.kill_connection_confirmed(local, remote).await;
                        }
                        ConfirmationAction::StopService { services, name: _ } => {
                            self.stop_services_confirmed(services).await;
                        }
                    }
                }
                _ => {}
            }
            return false;
        }

        if self.overlay.logs_regex_input {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.logs_regex_input = false;
                    self.logs_query.clear();
                }
                KeyCode::Enter => {
                    self.overlay.logs_regex_input = false;
                }
                KeyCode::Backspace => {
                    self.logs_query.pop();
                }
                KeyCode::Char(ch) => self.logs_query.push(ch),
                _ => {}
            }
            return false;
        }

        if self.overlay.logs_since_input {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.logs_since_input = false;
                    self.logs_since_value.clear();
                }
                KeyCode::Enter => {
                    self.overlay.logs_since_input = false;
                    self.refresh().await;
                }
                KeyCode::Backspace => {
                    self.logs_since_value.pop();
                }
                KeyCode::Char(ch) => self.logs_since_value.push(ch),
                _ => {}
            }
            return false;
        }

        if self.overlay.network_tool_input {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.network_tool_input = false;
                    self.overlay.network_tool_value.clear();
                }
                KeyCode::Enter => {
                    self.overlay.network_tool_input = false;
                    self.run_network_tools().await;
                    self.overlay.network_tool_value.clear();
                }
                KeyCode::Backspace => {
                    self.overlay.network_tool_value.pop();
                }
                KeyCode::Char(ch) => self.overlay.network_tool_value.push(ch),
                _ => {}
            }
            return false;
        }

        if self.overlay.pin_input {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.pin_input = false;
                    self.overlay.pin_core_value.clear();
                }
                KeyCode::Enter => {
                    self.overlay.pin_input = false;
                    self.apply_pin_selected().await;
                    self.overlay.pin_core_value.clear();
                }
                KeyCode::Backspace => {
                    self.overlay.pin_core_value.pop();
                }
                KeyCode::Char(ch) if ch.is_ascii_digit() => {
                    self.overlay.pin_core_value.push(ch);
                }
                _ => {}
            }
            return false;
        }

        if self.overlay.renice_input {
            match key.code {
                KeyCode::Esc => {
                    self.overlay.renice_input = false;
                    self.overlay.renice_value.clear();
                }
                KeyCode::Enter => {
                    self.overlay.renice_input = false;
                    self.apply_renice_selected().await;
                    self.overlay.renice_value.clear();
                }
                KeyCode::Backspace => {
                    self.overlay.renice_value.pop();
                }
                KeyCode::Char(ch) if ch.is_ascii_digit() || ch == '-' => {
                    if ch == '-' && !self.overlay.renice_value.is_empty() {
                        return false;
                    }
                    if ch != '-' || !self.overlay.renice_value.starts_with('-') {
                        self.overlay.renice_value.push(ch);
                    }
                }
                _ => {}
            }
            return false;
        }

        // Filter input mode: capture text for the process filter
        if self.overlay.filter_input {
            match key.code {
                KeyCode::Esc => self.overlay.filter_input = false,
                KeyCode::Enter => self.overlay.filter_input = false,
                KeyCode::Backspace => {
                    self.process_filter.pop();
                }
                KeyCode::Char(ch) => self.process_filter.push(ch),
                _ => {}
            }
            return false;
        }

        if self.overlay.settings_open {
            if let Some(ref mut state) = self.overlay.settings_state {
                match key.code {
                    KeyCode::Esc => {
                        self.overlay.settings_open = false;
                        self.overlay.settings_state = None;
                    }
                    KeyCode::Enter => {
                        self.apply_settings();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        state.selected_index = state.selected_index.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') if state.selected_index < 5 => {
                        state.selected_index += 1;
                    }
                    KeyCode::Char(' ') => match state.selected_index {
                        0 => {
                            state.working_config.refresh_rate_ms =
                                match state.working_config.refresh_rate_ms {
                                    500 => 1000,
                                    1000 => 2000,
                                    2000 => 5000,
                                    _ => 500,
                                };
                        }
                        1 => {
                            state.working_config.thresholds.cpu_high =
                                match state.working_config.thresholds.cpu_high as u32 {
                                    50 => 60.0,
                                    60 => 70.0,
                                    70 => 80.0,
                                    80 => 85.0,
                                    85 => 90.0,
                                    90 => 95.0,
                                    _ => 50.0,
                                };
                        }
                        2 => {
                            state.working_config.thresholds.mem_high =
                                match state.working_config.thresholds.mem_high as u32 {
                                    50 => 60.0,
                                    60 => 70.0,
                                    70 => 80.0,
                                    80 => 85.0,
                                    85 => 90.0,
                                    90 => 95.0,
                                    _ => 50.0,
                                };
                        }
                        3 => {
                            state.working_config.thresholds.disk_high =
                                match state.working_config.thresholds.disk_high as u32 {
                                    50 => 60.0,
                                    60 => 70.0,
                                    70 => 80.0,
                                    80 => 85.0,
                                    85 => 90.0,
                                    90 => 95.0,
                                    _ => 50.0,
                                };
                        }
                        4 => {
                            let id = "containers".to_string();
                            if let Some(pos) = state
                                .working_config
                                .enabled_plugins
                                .iter()
                                .position(|p| p == &id)
                            {
                                state.working_config.enabled_plugins.remove(pos);
                            } else {
                                state.working_config.enabled_plugins.push(id);
                            }
                        }
                        5 => {
                            let id = "systemd".to_string();
                            if let Some(pos) = state
                                .working_config
                                .enabled_plugins
                                .iter()
                                .position(|p| p == &id)
                            {
                                state.working_config.enabled_plugins.remove(pos);
                            } else {
                                state.working_config.enabled_plugins.push(id);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            return false;
        }

        let quit = match key.code {
            KeyCode::Char('q') => true,

            // Tab navigation
            KeyCode::Left | KeyCode::Char('h') => {
                self.previous_tab().await;
                false
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.next_tab().await;
                false
            }
            KeyCode::Tab => {
                self.next_tab().await;
                false
            }
            KeyCode::BackTab => {
                self.previous_tab().await;
                false
            }
            KeyCode::Char('1') => {
                self.set_tab(Tab::Overview).await;
                false
            }
            KeyCode::Char('2') => {
                self.set_tab(Tab::Cpu).await;
                false
            }
            KeyCode::Char('3') => {
                self.set_tab(Tab::Memory).await;
                false
            }
            KeyCode::Char('4') => {
                self.set_tab(Tab::Processes).await;
                false
            }
            KeyCode::Char('5') => {
                self.set_tab(Tab::Network).await;
                false
            }
            KeyCode::Char('6') => {
                self.set_tab(Tab::Disk).await;
                false
            }
            KeyCode::Char('7') => {
                self.set_tab(Tab::Gpu).await;
                false
            }
            KeyCode::Char('8') => {
                self.set_tab(Tab::Services).await;
                false
            }
            KeyCode::Char('C') => {
                self.set_tab(Tab::Containers).await;
                false
            }
            KeyCode::Char('9') => {
                self.set_tab(Tab::Logs).await;
                false
            }
            KeyCode::Char('0') => {
                self.set_tab(Tab::Hardware).await;
                false
            }
            KeyCode::Char('?') => {
                self.set_tab(Tab::Help).await;
                false
            }

            // Scrolling
            KeyCode::Down | KeyCode::Char('j') => {
                self.scroll_down().await;
                false
            }
            KeyCode::Up => {
                self.scroll_up().await;
                false
            }

            // Filter
            KeyCode::Char('/') => {
                if self.active_tab == Tab::Processes {
                    self.overlay.pin_input = false;
                    self.overlay.renice_input = false;
                    self.overlay.filter_input = true;
                } else if self.active_tab == Tab::Logs {
                    self.overlay.filter_input = false;
                    self.overlay.renice_input = false;
                    self.overlay.pin_input = false;
                    self.overlay.network_tool_input = false;
                    self.overlay.logs_regex_input = true;
                }
                false
            }
            KeyCode::Esc => {
                if self.active_tab == Tab::Containers && self.container_view_logs {
                    self.container_view_logs = false;
                } else if self.active_tab == Tab::Processes {
                    self.process_filter.clear();
                    self.selection.selected_pids.clear();
                } else if self.active_tab == Tab::Logs {
                    self.logs_query.clear();
                    self.logs_since_value.clear();
                } else if self.active_tab == Tab::Services {
                    self.selection.selected_services.clear();
                }
                false
            }

            // Sort or Settings
            KeyCode::Char('s') => {
                if self.active_tab == Tab::Processes {
                    self.cycle_process_sort();
                    self.refresh().await;
                } else if self.active_tab == Tab::Services {
                    self.cycle_service_state_filter().await;
                } else {
                    self.overlay.settings_open = true;
                    self.overlay.settings_state = Some(crate::app::SettingsState {
                        working_config: self.config.clone(),
                        selected_index: 0,
                    });
                }
                false
            }
            KeyCode::Char('p') => {
                if self.active_tab == Tab::Processes {
                    self.cycle_process_view().await;
                }
                false
            }
            KeyCode::Char(' ') => {
                if self.active_tab == Tab::Processes {
                    let snapshot = self.snapshot.read_recovered();
                    if let Some(process) = self.selected_process(&snapshot) {
                        let pid = process.pid.clone();
                        if self.selection.selected_pids.contains(&pid) {
                            self.selection.selected_pids.remove(&pid);
                        } else {
                            self.selection.selected_pids.insert(pid);
                        }
                    }
                } else if self.active_tab == Tab::Services {
                    let snapshot = self.snapshot.read_recovered();
                    if let Some(name) = self.selected_service_name(&snapshot) {
                        let name = name.clone();
                        if self.selection.selected_services.contains(&name) {
                            self.selection.selected_services.remove(&name);
                        } else {
                            self.selection.selected_services.insert(name);
                        }
                    }
                }
                false
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                if self.active_tab == Tab::Processes {
                    self.change_tree_depth(true).await;
                }
                false
            }
            KeyCode::Char('-') => {
                if self.active_tab == Tab::Processes {
                    self.change_tree_depth(false).await;
                }
                false
            }

            // Process actions
            KeyCode::Char('k') => {
                if self.active_tab == Tab::Processes {
                    self.confirm_kill_selected_process(false).await;
                } else if self.active_tab == Tab::Network {
                    self.confirm_kill_selected_connection().await;
                } else {
                    self.scroll_up().await;
                }
                false
            }
            KeyCode::Char('K') | KeyCode::Char('z') => {
                if self.active_tab == Tab::Processes {
                    self.confirm_kill_selected_process(true).await;
                }
                false
            }
            KeyCode::Char('x') => {
                if self.active_tab == Tab::Processes {
                    self.confirm_kill_selected_process(false).await;
                } else if self.active_tab == Tab::Network {
                    self.confirm_kill_selected_connection().await;
                }
                false
            }
            KeyCode::Char('r') => {
                if self.active_tab == Tab::Processes {
                    self.overlay.pin_input = false;
                    self.overlay.filter_input = false;
                    self.overlay.renice_input = true;
                    self.overlay.renice_value.clear();
                } else {
                    self.refresh().await;
                }
                false
            }
            KeyCode::F(5) | KeyCode::Char('R') => {
                self.refresh().await;
                false
            }
            #[cfg(feature = "debug-ui")]
            KeyCode::F(12) => {
                self.ui.debug_hud.show = !self.ui.debug_hud.show;
                false
            }
            KeyCode::Char('n') => {
                if self.active_tab == Tab::Processes {
                    self.overlay.filter_input = false;
                    self.overlay.pin_input = false;
                    self.overlay.renice_input = true;
                    self.overlay.renice_value.clear();
                } else if self.active_tab == Tab::Logs {
                    self.navigate_logs_match(true);
                }
                false
            }
            KeyCode::Char('N') => {
                if self.active_tab == Tab::Logs {
                    self.navigate_logs_match(false);
                }
                false
            }
            KeyCode::Char('a') => {
                if self.active_tab == Tab::Processes {
                    self.overlay.filter_input = false;
                    self.overlay.renice_input = false;
                    self.overlay.pin_input = true;
                    self.overlay.pin_core_value.clear();
                } else if self.active_tab == Tab::Logs {
                    self.toggle_logs_autoscroll();
                }
                false
            }
            KeyCode::Char('f') => {
                if self.active_tab == Tab::Disk {
                    self.scan_selected_disk_dirs();
                }
                false
            }
            KeyCode::Char('m') => {
                if self.active_tab == Tab::Disk {
                    self.cycle_disk_scan_depth();
                }
                false
            }
            KeyCode::Char('v') => {
                if self.active_tab == Tab::Logs {
                    self.cycle_logs_level_filter();
                }
                false
            }
            KeyCode::Char('o') => {
                if self.active_tab == Tab::Services {
                    self.act_on_selected_service("restart").await;
                } else if self.active_tab == Tab::Logs {
                    self.cycle_logs_source_filter();
                } else if self.active_tab == Tab::Containers {
                    self.act_on_selected_container("restart").await;
                }
                false
            }
            KeyCode::Char('u') => {
                if self.active_tab == Tab::Containers {
                    self.act_on_selected_container("start").await;
                } else if self.active_tab == Tab::Services {
                    self.act_on_selected_service("start").await;
                }
                false
            }
            KeyCode::Char('i') => {
                if self.active_tab == Tab::Containers {
                    self.act_on_selected_container("stop").await;
                } else if self.active_tab == Tab::Services {
                    self.confirm_stop_selected_service().await;
                }
                false
            }
            KeyCode::Enter => {
                if self.active_tab == Tab::Containers {
                    self.container_view_logs = true;
                    self.refresh_selected_container_logs().await;
                }
                false
            }
            KeyCode::Char('b') => {
                if self.active_tab == Tab::Network {
                    self.block_selected_remote_ip().await;
                }
                false
            }
            KeyCode::Char('c') => {
                if self.active_tab == Tab::Network {
                    self.cycle_connection_state_filter();
                }
                false
            }
            KeyCode::Char('t') => {
                if self.active_tab == Tab::Network {
                    self.overlay.filter_input = false;
                    self.overlay.renice_input = false;
                    self.overlay.pin_input = false;
                    self.overlay.network_tool_input = true;
                    self.overlay.network_tool_value.clear();
                } else if self.active_tab == Tab::Logs {
                    self.overlay.filter_input = false;
                    self.overlay.renice_input = false;
                    self.overlay.pin_input = false;
                    self.overlay.network_tool_input = false;
                    self.overlay.logs_regex_input = false;
                    self.overlay.logs_since_input = true;
                }
                false
            }

            KeyCode::Char('e') => {
                if self.active_tab == Tab::Services {
                    self.act_on_selected_service("enable").await;
                }
                false
            }
            KeyCode::Char('d') => {
                if self.active_tab == Tab::Services {
                    self.act_on_selected_service("disable").await;
                }
                false
            }
            KeyCode::Char('w') => {
                if self.active_tab == Tab::Services {
                    self.act_on_selected_service("mask").await;
                }
                false
            }
            KeyCode::Char('W') => {
                if self.active_tab == Tab::Services {
                    self.act_on_selected_service("unmask").await;
                }
                false
            }

            // Vim-style jump
            KeyCode::Char('g') => {
                if self.selection.pending_g {
                    self.scroll_top().await;
                    self.selection.pending_g = false;
                } else {
                    self.selection.pending_g = true;
                }
                false
            }
            KeyCode::Char('G') => {
                self.scroll_bottom().await;
                self.selection.pending_g = false;
                false
            }

            _ => false,
        };

        // Reset pending 'g' key if any other key is pressed
        if !matches!(key.code, KeyCode::Char('g')) {
            self.selection.pending_g = false;
        }

        quit
    }
}
