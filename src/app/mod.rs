use crate::animation::AnimationManager;
use crate::collectors::{RealProvider, RwLockExt, Snapshot, provider::CommandProvider};
use crate::theme::{default_theme, parse_color};
use crate::ui;
use anyhow::Result;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    prelude::*,
    widgets::{Block, BorderType, Borders, Tabs},
};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use sysinfo::Networks;

mod actions;
mod navigation;
mod refresh;
mod types;

pub use types::*;

const TICK_RATE: Duration = Duration::from_millis(100);

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

pub async fn run(snapshot: Arc<RwLock<Snapshot>>) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(snapshot);
    let shutdown_token = app.shutdown_token.clone();
    let result = run_app(&mut terminal, &mut app).await;

    shutdown_token.cancel();
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    app.refresh().await;

    let mut should_redraw = true;

    loop {
        let prev_refresh_count = app.refresh_count;
        let jobs_changed = app.poll_background_jobs();
        let scheduler_changed = app.poll_scheduler();

        if app.refresh_count != prev_refresh_count || jobs_changed || scheduler_changed {
            should_redraw = true;
        }

        if should_redraw {
            {
                let process_sort = app.process_sort;
                let process_filter = app.process_filter.clone();
                let process_view = app.process_view;
                let process_tree_depth = app.process_tree_depth;
                let connection_state_filter = app.connection_state_filter;
                let logs_query = app.logs_query.clone();
                let logs_level_filter = app.logs_level_filter;
                let refresh_count = app.refresh_count;

                let snapshot = app.snapshot.read_recovered();
                app.view_model.update(
                    process_sort,
                    &process_filter,
                    process_view,
                    process_tree_depth,
                    connection_state_filter,
                    &logs_query,
                    logs_level_filter,
                    refresh_count,
                    &snapshot,
                );
            }
            #[cfg(feature = "debug-ui")]
            let draw_start = Instant::now();

            terminal.draw(|frame| app.draw(frame))?;
            #[cfg(feature = "debug-ui")]
            {
                app.ui.debug_hud.last_draw_ms = draw_start.elapsed().as_secs_f64() * 1000.0;
                app.ui.debug_hud.draw_count += 1;
            }
            should_redraw = false;
        }

        if event::poll(TICK_RATE)? {
            let event = event::read()?;
            match event {
                Event::Key(key) => {
                    if app.handle_key(key).await {
                        break;
                    }
                    should_redraw = true;
                }
                Event::Resize(_, _) => {
                    should_redraw = true;
                }
                _ => {}
            }
        }

        // Tick animation frame
        let old_anim = app.animation_frame;
        app.animation_frame = (app.animation_frame + 1) % 60;
        app.last_tick = Instant::now();
        if app.animation_frame != old_anim && (app.active_tab == Tab::Overview || app.active_tab == Tab::Cpu) {
            should_redraw = true;
        }

        if app.last_refresh.elapsed() >= app.refresh_interval {
            app.refresh().await;
            app.is_loading = false;
            should_redraw = true;
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

pub struct App {
    pub ui: UiState,
    pub selection: SelectionState,
    pub overlay: OverlayState,
    pub jobs: BackgroundJobs,

    pub snapshot: Arc<RwLock<Snapshot>>,
    pub refresh_count: u64,
    pub service_error: Option<String>,
    pub service_logs: Vec<String>,
    pub service_logs_error: Option<String>,
    pub service_failure_details: Option<crate::collectors::ServiceFailureDetails>,
    pub service_failure_error: Option<String>,
    pub status_line: String,
    pub last_refresh: Instant,
    pub last_tick: Instant,
    pub histories: HistoryStore,
    pub networks: Networks,
    pub sys: sysinfo::System,
    pub context_switch_rate: Option<u64>,
    pub throttle_events_delta: Option<u64>,
    pub memory_page_fault_rate: Option<u64>,
    pub memory_major_fault_rate: Option<u64>,
    pub memory_leak_suspects: Vec<MemoryLeakSuspect>,
    pub(crate) last_context_switches: Option<u64>,
    pub(crate) last_throttle_events: Option<u64>,
    pub(crate) last_page_faults: Option<u64>,
    pub(crate) last_major_faults: Option<u64>,
    pub(crate) process_memory_baseline: HashMap<String, u64>,
    pub(crate) process_growth_streaks: HashMap<String, u8>,
    pub view_model: crate::view::ViewModel,
    pub config: crate::config::Config,
    pub refresh_interval: Duration,
    pub collector_errors: std::collections::HashMap<String, String>,
    pub scheduler_rx:
        Option<tokio::sync::mpsc::UnboundedReceiver<crate::collectors::CollectorOutput>>,
    pub scheduler_tx:
        Option<tokio::sync::mpsc::UnboundedSender<crate::collectors::scheduler::ConfigCommand>>,
    pub provider: Arc<dyn CommandProvider>,
    pub shutdown_token: tokio_util::sync::CancellationToken,
}

use std::ops::{Deref, DerefMut};

impl Deref for App {
    type Target = UiState;
    fn deref(&self) -> &Self::Target {
        &self.ui
    }
}

impl DerefMut for App {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ui
    }
}

impl App {
    pub fn new(snapshot: Arc<RwLock<Snapshot>>) -> Self {
        let mut sys = sysinfo::System::new_all();
        sys.refresh_all();
        sys.refresh_cpu_usage();
        let config = crate::config::Config::load();
        let refresh_interval = Duration::from_millis(config.refresh_rate_ms);
        let mut theme = default_theme();
        if let Some(color_str) = &config.theme.brand_color
            && let Ok(color) = parse_color(color_str)
        {
            theme.brand = color;
            theme.border_active = color;
            theme.active_tab = color;
        }

        let provider = Arc::new(RealProvider);
        let provider_for_scheduler = Arc::clone(&provider);
        let (mut scheduler, rx, tx) = crate::collectors::Scheduler::new(provider_for_scheduler);

        scheduler.add_collector(Arc::new(crate::collectors::CoreCollector::new()));
        scheduler.add_collector(Arc::new(crate::collectors::containers::ContainersCollector));
        scheduler.add_collector(Arc::new(crate::collectors::systemd::SystemdCollector));
        scheduler.add_collector(Arc::new(crate::collectors::logs::LogsCollector));

        let shutdown_token = tokio_util::sync::CancellationToken::new();
        let scheduler_shutdown_token = shutdown_token.clone();

        let scheduler_snapshot = Arc::clone(&snapshot);
        tokio::spawn(async move {
            scheduler
                .run(scheduler_snapshot, scheduler_shutdown_token)
                .await;
        });

        Self {
            ui: UiState {
                active_tab: Tab::Overview,
                process_scroll: 0,
                container_scroll: 0,
                network_scroll: 0,
                connection_scroll: 0,
                disk_scroll: 0,
                service_scroll: 0,
                logs_scroll: 0,
                process_sort: crate::cli::ProcessSort::Cpu,
                process_view: ProcessViewMode::Flat,
                process_tree_depth: usize::MAX,
                process_filter: String::new(),
                logs_query: String::new(),
                logs_since_value: String::new(),
                logs_level_filter: LogLevelFilter::All,
                logs_source_filter: LogSourceFilter::All,
                logs_autoscroll: true,
                connection_state_filter: ConnectionStateFilter::All,
                service_state_filter: crate::cli::ServiceState::Running,
                theme: theme.clone(),
                is_loading: true,
                container_view_logs: false,
                animation_frame: 0,
                tab_transition: None,
                anim_manager: AnimationManager::new(),
                process_chart_labels: Vec::new(),
                disk_chart_labels: Vec::new(),
                dir_scan_rows: Vec::new(),
                dir_scan_target: None,
                dir_scan_depth: 2,
                large_file_rows: Vec::new(),
                interfaces: Vec::new(),
                error_spike: None,
                error_count_history: VecDeque::new(),
                logs_journal: Vec::new(),
                logs_syslog: Vec::new(),
                logs_dmesg: Vec::new(),
                process_open_files: Ok(Vec::new()),
                process_open_ports: Vec::new(),
                process_detail_error: None,
                process_cmdline: None,
                process_environ: Vec::new(),
                process_maps: Vec::new(),
                network_tool_output: Vec::new(),
                container_logs: Vec::new(),
                container_logs_error: None,
                #[cfg(feature = "debug-ui")]
                debug_hud: DebugHudState {
                    show: false,
                    draw_count: 0,
                    last_draw_ms: 0.0,
                    last_collect_ms: 0.0,
                },
            },
            selection: SelectionState {
                selected_pids: std::collections::HashSet::new(),
                selected_services: std::collections::HashSet::new(),
                container_logs_id: None,
                pending_g: false,
            },
            overlay: OverlayState {
                settings_open: false,
                settings_state: None,
                renice_input: false,
                renice_value: String::new(),
                pin_input: false,
                pin_core_value: String::new(),
                filter_input: false,
                network_tool_input: false,
                network_tool_value: String::new(),
                logs_regex_input: false,
                logs_since_input: false,
                confirmation: None,
            },
            jobs: BackgroundJobs {
                disk_scan_receiver: None,
                disk_scan_in_progress: false,
                disk_scan_progress: None,
                disk_scan_started_at: None,
                network_tool_receiver: None,
                network_tool_loading: false,
            },

            snapshot,
            refresh_count: 0,
            service_error: None,
            service_logs: Vec::new(),
            service_logs_error: None,
            service_failure_details: None,
            service_failure_error: None,
            status_line: "Loading system snapshot...".into(),
            last_refresh: Instant::now() - refresh_interval,
            last_tick: Instant::now(),
            histories: HistoryStore::default(),
            networks: Networks::new_with_refreshed_list(),
            sys,
            context_switch_rate: None,
            throttle_events_delta: None,
            memory_page_fault_rate: None,
            memory_major_fault_rate: None,
            memory_leak_suspects: Vec::new(),
            last_context_switches: None,
            last_throttle_events: None,
            last_page_faults: None,
            last_major_faults: None,
            process_memory_baseline: HashMap::new(),
            process_growth_streaks: HashMap::new(),
            view_model: crate::view::ViewModel::new(),
            config,
            refresh_interval,
            collector_errors: std::collections::HashMap::new(),
            scheduler_rx: Some(rx),
            scheduler_tx: Some(tx),
            provider,
            shutdown_token,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let span = tracing::span!(tracing::Level::TRACE, "App::draw", tab = ?self.ui.active_tab);
        let _enter = span.enter();
        let area = frame.area();
        let main_area = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(10),
                Constraint::Length(2),
            ])
            .split(area);

        frame.render_widget(self.tabs_widget(), main_area[0]);

        let content_area = main_area[1];
        let footer_area = main_area[2];

        let snapshot = self.snapshot.read_recovered().clone();
        match self.active_tab {
            Tab::Overview => ui::dashboard::draw(frame, content_area, self, &snapshot),
            Tab::Cpu => ui::cpu::draw(frame, content_area, self, &snapshot),
            Tab::Memory => ui::memory::draw(frame, content_area, self, &snapshot),
            Tab::Processes => ui::processes::draw(frame, content_area, self, &snapshot),
            Tab::Containers => ui::containers::draw(frame, content_area, self, &snapshot),
            Tab::Network => ui::network::draw(frame, content_area, self, &snapshot),
            Tab::Disk => ui::disks::draw(frame, content_area, self, &snapshot),
            Tab::Gpu => ui::gpu::draw(frame, content_area, self, &snapshot),
            Tab::Services => ui::services::draw(frame, content_area, self, &snapshot),
            Tab::Logs => ui::logs::draw(frame, content_area, self, &snapshot),
            Tab::Hardware => ui::hardware::draw(frame, content_area, self, &snapshot),
            Tab::Help => ui::help::draw(frame, content_area, self, &snapshot),
        }

        ui::footer::draw(frame, footer_area, self);

        if self.overlay.settings_open {
            ui::settings::draw(frame, area, self);
        }

        if self.overlay.confirmation.is_some() {
            ui::confirmation::draw(frame, area, self);
        }

        #[cfg(feature = "debug-ui")]
        if self.ui.debug_hud.show {
            self.draw_debug_hud(frame);
        }
    }

    fn tabs_widget(&self) -> Tabs<'static> {
        let titles: Vec<Line> = vec![
            Line::from(vec![
                Span::styled("1", Style::default().fg(self.theme.status_info)),
                Span::raw(" Overview"),
            ]),
            Line::from(vec![
                Span::styled("2", Style::default().fg(self.theme.status_info)),
                Span::raw(" CPU"),
            ]),
            Line::from(vec![
                Span::styled("3", Style::default().fg(self.theme.status_info)),
                Span::raw(" Memory"),
            ]),
            Line::from(vec![
                Span::styled("4", Style::default().fg(self.theme.status_info)),
                Span::raw(" Processes"),
            ]),
            Line::from(vec![
                Span::styled("C", Style::default().fg(self.theme.status_info)),
                Span::raw(" Containers"),
            ]),
            Line::from(vec![
                Span::styled("5", Style::default().fg(self.theme.status_info)),
                Span::raw(" Network"),
            ]),
            Line::from(vec![
                Span::styled("6", Style::default().fg(self.theme.status_info)),
                Span::raw(" Disk"),
            ]),
            Line::from(vec![
                Span::styled("7", Style::default().fg(self.theme.status_info)),
                Span::raw(" GPU"),
            ]),
            Line::from(vec![
                Span::styled("8", Style::default().fg(self.theme.status_info)),
                Span::raw(" Services"),
            ]),
            Line::from(vec![
                Span::styled("9", Style::default().fg(self.theme.status_info)),
                Span::raw(" Logs"),
            ]),
            Line::from(vec![
                Span::styled("0", Style::default().fg(self.theme.status_info)),
                Span::raw(" Hardware"),
            ]),
            Line::from(vec![
                Span::styled("?", Style::default().fg(self.theme.status_info)),
                Span::raw(" Help"),
            ]),
        ];
        let selected = match self.active_tab {
            Tab::Overview => 0,
            Tab::Cpu => 1,
            Tab::Memory => 2,
            Tab::Processes => 3,
            Tab::Containers => 4,
            Tab::Network => 5,
            Tab::Disk => 6,
            Tab::Gpu => 7,
            Tab::Services => 8,
            Tab::Logs => 9,
            Tab::Hardware => 10,
            Tab::Help => 11,
        };

        Tabs::new(titles)
            .select(selected)
            .divider(Span::styled(" | ", Style::default().fg(self.theme.border)))
            .block(
                Block::default()
                    .title(Span::styled(
                        " Sysman ",
                        Style::default()
                            .fg(self.theme.brand)
                            .add_modifier(Modifier::BOLD),
                    ))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(self.theme.border)),
            )
            .highlight_style(
                Style::default()
                    .fg(self.theme.active_tab)
                    .bg(self.theme.selection_bg)
                    .add_modifier(Modifier::BOLD),
            )
    }

    #[cfg(feature = "debug-ui")]
    fn draw_debug_hud(&self, frame: &mut Frame) {
        use ratatui::widgets::{Block, Borders, Paragraph};
        
        let area = frame.area();
        let hud_area = Rect {
            x: area.x + area.width.saturating_sub(37),
            y: area.y + 2,
            width: 35.min(area.width),
            height: 7.min(area.height),
        };

        if hud_area.width == 0 || hud_area.height == 0 {
            return;
        }

        frame.render_widget(ratatui::widgets::Clear, hud_area);

        let block = Block::default()
            .title(" Performance HUD ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.theme.status_info))
            .bg(Color::Black);

        let lines = vec![
            Line::from(vec![
                Span::styled("Draw Duration: ", Style::default().fg(self.theme.text_secondary)),
                Span::styled(format!("{:.2} ms", self.ui.debug_hud.last_draw_ms), Style::default().fg(self.theme.brand)),
            ]),
            Line::from(vec![
                Span::styled("Draw Count:    ", Style::default().fg(self.theme.text_secondary)),
                Span::raw(self.ui.debug_hud.draw_count.to_string()),
            ]),
            Line::from(vec![
                Span::styled("Collect Time:  ", Style::default().fg(self.theme.text_secondary)),
                Span::styled(format!("{:.2} ms", self.ui.debug_hud.last_collect_ms), Style::default().fg(self.theme.brand)),
            ]),
            Line::from(vec![
                Span::styled("Refresh Count: ", Style::default().fg(self.theme.text_secondary)),
                Span::raw(self.refresh_count.to_string()),
            ]),
        ];

        let p = Paragraph::new(lines).block(block);
        frame.render_widget(p, hud_area);
    }
}
