use crate::app::{App, LogSourceFilter};
use crate::collectors::{self, Snapshot};
use crate::ui::widgets;
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
use regex::Regex;

pub fn draw(frame: &mut Frame, area: Rect, app: &mut App, _snapshot: &Snapshot) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(12)])
        .split(area);

    let journal_rows = &app.view_model.logs.journal_rows;
    let syslog_rows = &app.view_model.logs.syslog_rows;
    let dmesg_rows = &app.view_model.logs.dmesg_rows;
    let regex = app.view_model.logs.compiled_regex.as_ref();

    frame.render_widget(
        logs_summary(app, &journal_rows, &syslog_rows, &dmesg_rows),
        sections[0],
    );

    match app.logs_source_filter {
        LogSourceFilter::All => {
            let panes = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Percentage(32),
                    Constraint::Percentage(34),
                    Constraint::Percentage(34),
                ])
                .split(sections[1]);
            frame.render_widget(
                log_panel(
                    app,
                    "Journalctl",
                    &journal_rows,
                    app.logs_scroll,
                    panes[0].height.saturating_sub(3) as usize,
                    regex,
                ),
                panes[0],
            );
            frame.render_widget(
                log_panel(
                    app,
                    "Syslog",
                    &syslog_rows,
                    app.logs_scroll,
                    panes[1].height.saturating_sub(3) as usize,
                    regex,
                ),
                panes[1],
            );
            frame.render_widget(
                log_panel(
                    app,
                    "Dmesg",
                    &dmesg_rows,
                    app.logs_scroll,
                    panes[2].height.saturating_sub(3) as usize,
                    regex,
                ),
                panes[2],
            );
        }
        LogSourceFilter::Journal => frame.render_widget(
            log_panel(
                app,
                "Journalctl",
                &journal_rows,
                app.logs_scroll,
                sections[1].height.saturating_sub(3) as usize,
                regex,
            ),
            sections[1],
        ),
        LogSourceFilter::Syslog => frame.render_widget(
            log_panel(
                app,
                "Syslog",
                &syslog_rows,
                app.logs_scroll,
                sections[1].height.saturating_sub(3) as usize,
                regex,
            ),
            sections[1],
        ),
        LogSourceFilter::Dmesg => frame.render_widget(
            log_panel(
                app,
                "Dmesg",
                &dmesg_rows,
                app.logs_scroll,
                sections[1].height.saturating_sub(3) as usize,
                regex,
            ),
            sections[1],
        ),
    }
}

fn logs_summary(
    app: &App,
    journal: &[String],
    syslog: &[String],
    dmesg: &[String],
) -> Paragraph<'static> {
    let total = journal.len() + syslog.len() + dmesg.len();
    let (spike_text, is_spike) = match &app.error_spike {
        Some(msg) => (msg.clone(), true),
        None => ("stable".into(), false),
    };

    Paragraph::new(vec![
        Line::from(vec![
            Span::styled("Level: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                app.logs_level_label().to_uppercase(),
                Style::default()
                    .fg(app.theme.brand)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled("Source: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                app.logs_source_label().to_uppercase(),
                Style::default()
                    .fg(app.theme.status_info)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled("Regex: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                if app.logs_query.is_empty() {
                    "none".into()
                } else {
                    app.logs_query.clone()
                },
                Style::default().fg(app.theme.status_info),
            ),
            Span::raw("  "),
            Span::styled("Since: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                if app.logs_since_value.is_empty() {
                    "all".into()
                } else {
                    app.logs_since_value.clone()
                },
                Style::default().fg(app.theme.status_info),
            ),
            Span::raw("  "),
            Span::styled("Rows: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                total.to_string(),
                Style::default().fg(app.theme.text_primary),
            ),
        ]),
        Line::from(vec![
            Span::styled("Spike: ", Style::default().fg(app.theme.text_muted)),
            Span::styled(
                spike_text,
                Style::default().fg(if is_spike {
                    app.theme.status_error
                } else {
                    app.theme.status_good
                }),
            ),
            Span::raw("  "),
            Span::styled(
                format!(
                    "(`/` regex, `t` time, `v` level, `o` source, `a` autoscroll:{}, `n/N` matches)",
                    if app.logs_autoscroll { "on" } else { "off" }
                ),
                Style::default().fg(app.theme.text_muted),
            ),
        ]),
    ])
    .block(widgets::block(&app.theme, "Logs Controls"))
}

fn log_panel<'a>(
    app: &App,
    title: &'a str,
    lines: &[String],
    scroll: usize,
    height: usize,
    regex: Option<&Regex>,
) -> Paragraph<'a> {
    let mut rows: Vec<Line> = Vec::new();
    if lines.is_empty() {
        rows.push(Line::from("No log data available"));
    } else {
        let offset = if lines.len() <= height {
            0
        } else {
            scroll.min(lines.len().saturating_sub(height))
        };
        for line in lines.iter().skip(offset).take(height.max(1)) {
            rows.push(highlight_line(app, &collectors::truncate(line, 180), regex));
        }
    }
    Paragraph::new(rows)
        .block(widgets::block(&app.theme, title))
        .wrap(Wrap { trim: false })
}

fn highlight_line(app: &App, line: &str, regex: Option<&Regex>) -> Line<'static> {
    let Some(regex) = regex else {
        return Line::from(line.to_string());
    };

    let mut spans: Vec<Span> = Vec::new();
    let mut cursor = 0usize;
    for matched in regex.find_iter(line) {
        if matched.start() > cursor {
            spans.push(Span::raw(line[cursor..matched.start()].to_string()));
        }
        spans.push(Span::styled(
            line[matched.start()..matched.end()].to_string(),
            Style::default()
                .bg(app.theme.highlight_bg)
                .fg(app.theme.status_warn)
                .add_modifier(Modifier::BOLD),
        ));
        cursor = matched.end();
    }
    if cursor < line.len() {
        spans.push(Span::raw(line[cursor..].to_string()));
    }

    if spans.is_empty() {
        Line::from(line.to_string())
    } else {
        Line::from(spans)
    }
}
