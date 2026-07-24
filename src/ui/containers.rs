use crate::app::App;
use crate::collectors::{self, Snapshot};
use crate::ui::widgets;
use ratatui::{
    prelude::*,
    widgets::{
        Block, Borders, Cell, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
        Table, TableState,
    },
};

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, snapshot: &Snapshot) {
    if app.container_view_logs {
        draw_logs(frame, area, app);
        return;
    }

    let draw_area = if let Some(raw_err) = app.collector_errors.get("containers") {
        let diagnostic = crate::collectors::interpret_error("containers", raw_err);
        let error_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(6), Constraint::Min(0)])
            .split(area);

        frame.render_widget(
            widgets::error_block(&app.theme, "Containers Diagnostics", diagnostic),
            error_chunks[0],
        );
        error_chunks[1]
    } else {
        area
    };

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(draw_area);

    // Summary header
    let count_str = snapshot.containers.len().to_string();
    let header = widgets::metric_card(
        &app.theme,
        "Containers",
        &count_str,
        "Docker / Podman active",
        app.theme.brand,
        app.animation_frame,
    );
    frame.render_widget(header, sections[0]);

    let split_areas = if area.width >= 100 && !snapshot.containers.is_empty() {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(sections[1])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100), Constraint::Percentage(0)])
            .split(sections[1])
    };

    let table_area = split_areas[0];
    let inspector_area = split_areas[1];

    let mut state = TableState::default();
    state.select(Some(app.container_scroll));

    frame.render_stateful_widget(
        container_table(
            app,
            snapshot,
            app.container_scroll,
            widgets::visible_rows(table_area, 4),
        ),
        table_area,
        &mut state,
    );

    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .thumb_style(Style::default().fg(app.theme.brand))
        .track_style(Style::default().fg(app.theme.border));
    let mut scrollbar_state = ScrollbarState::new(snapshot.containers.len())
        .position(app.container_scroll)
        .viewport_content_length(widgets::visible_rows(table_area, 4));
    frame.render_stateful_widget(scrollbar, table_area, &mut scrollbar_state);

    if inspector_area.width > 0 {
        let index = app
            .container_scroll
            .min(snapshot.containers.len().saturating_sub(1));
        draw_container_details(frame, inspector_area, app, &snapshot.containers[index]);
    }
}

fn container_table<'a>(
    app: &App,
    snapshot: &'a Snapshot,
    offset: usize,
    height: usize,
) -> Table<'a> {
    let rows: Vec<Row> = snapshot
        .containers
        .iter()
        .enumerate()
        .skip(offset.min(snapshot.containers.len()))
        .take(height)
        .map(|(idx, c)| {
            let row_style = if idx % 2 == 0 {
                Style::default()
            } else {
                Style::default().bg(app.theme.alt_row_bg)
            };

            Row::new(vec![
                Cell::from(c.id.chars().take(12).collect::<String>())
                    .style(Style::default().fg(app.theme.status_info)),
                Cell::from(collectors::truncate(&c.name, 20))
                    .style(Style::default().add_modifier(Modifier::BOLD)),
                Cell::from(collectors::truncate(&c.image, 24)),
                Cell::from(c.status.clone()),
                Cell::from(c.cpu.clone()).style(Style::default().fg(app.theme.status_warn)),
                Cell::from(c.memory.clone()).style(Style::default().fg(app.theme.status_good)),
                Cell::from(c.net_io.clone()),
                Cell::from(c.block_io.clone()),
                Cell::from(c.pids.to_string()),
            ])
            .style(row_style)
        })
        .collect();

    let selected_style = Style::default()
        .bg(app.theme.highlight_bg)
        .add_modifier(Modifier::BOLD);

    Table::new(
        rows,
        [
            Constraint::Length(14),
            Constraint::Length(22),
            Constraint::Length(26),
            Constraint::Length(16),
            Constraint::Length(8),
            Constraint::Length(16),
            Constraint::Length(18),
            Constraint::Length(18),
            Constraint::Length(6),
        ],
    )
    .header(
        Row::new(vec![
            "ID",
            "Name",
            "Image",
            "Status",
            "CPU%",
            "Mem",
            "Net I/O",
            "Block I/O",
            "PIDs",
        ])
        .style(
            Style::default()
                .fg(app.theme.active_tab)
                .add_modifier(Modifier::BOLD),
        ),
    )
    .row_highlight_style(selected_style)
    .block(widgets::active_block(
        &app.theme,
        "Containers (docker/podman stats) | `u` start, `i` stop, `o` restart, `Enter` logs",
        app.animation_frame,
    ))
}

fn draw_logs(frame: &mut Frame, area: Rect, app: &mut App) {
    let id = app.selection.container_logs_id.as_deref().unwrap_or("?");
    let title = format!("Container Logs: {id} | `Esc` back");

    let content = if let Some(error) = &app.container_logs_error {
        vec![Line::from(vec![
            Span::styled("Error: ", Style::default().fg(app.theme.status_error)),
            Span::raw(error),
        ])]
    } else if app.container_logs.is_empty() {
        vec![Line::from("No logs found.")]
    } else {
        app.container_logs
            .iter()
            .map(|s| Line::from(s.as_str()))
            .collect()
    };

    let p = Paragraph::new(content)
        .block(widgets::active_block(
            &app.theme,
            &title,
            app.animation_frame,
        ))
        .wrap(ratatui::widgets::Wrap { trim: false });

    frame.render_widget(p, area);
}

fn draw_container_details(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    container: &crate::collectors::containers::ContainerRow,
) {
    let block = Block::default()
        .title(" Container Inspector ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.brand));

    let inner = area.inner(Margin {
        vertical: 1,
        horizontal: 2,
    });
    frame.render_widget(block, area);

    let details = vec![
        Line::from(vec![
            Span::styled("Name:   ", Style::default().fg(app.theme.text_secondary)),
            Span::styled(
                &container.name,
                Style::default()
                    .fg(app.theme.brand)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("ID:     ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.id),
        ]),
        Line::from(vec![
            Span::styled("Image:  ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.image),
        ]),
        Line::from(vec![
            Span::styled("Status: ", Style::default().fg(app.theme.text_secondary)),
            Span::styled(
                &container.status,
                Style::default().fg(if container.status.contains("Up") {
                    app.theme.status_good
                } else {
                    app.theme.status_error
                }),
            ),
        ]),
        Line::from(vec![
            Span::styled("CPU:    ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.cpu),
        ]),
        Line::from(vec![
            Span::styled("Memory: ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.memory),
        ]),
        Line::from(vec![
            Span::styled("Net IO: ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.net_io),
        ]),
        Line::from(vec![
            Span::styled("Block:  ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(&container.block_io),
        ]),
        Line::from(vec![
            Span::styled("PIDs:   ", Style::default().fg(app.theme.text_secondary)),
            Span::raw(container.pids.to_string()),
        ]),
    ];

    let paragraph = Paragraph::new(details).wrap(ratatui::widgets::Wrap { trim: true });
    frame.render_widget(paragraph, inner);
}
