use crate::app::App;
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};

pub fn draw(frame: &mut Frame, _area: Rect, app: &mut App) {
    let Some(settings_state) = &app.overlay.settings_state else {
        return;
    };

    let area = frame.area();
    let block = Block::default()
        .title(" Settings ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.brand))
        .bg(Color::Black);

    let modal_area = centered_rect(60, 40, area);
    frame.render_widget(Clear, modal_area);
    frame.render_widget(block, modal_area);

    let inner_area = modal_area.inner(Margin {
        vertical: 1,
        horizontal: 2,
    });

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(3)])
        .split(inner_area);

    let items = vec![
        ListItem::new(format!(
            "Refresh Rate (ms):    {}",
            settings_state.working_config.refresh_rate_ms
        )),
        ListItem::new(format!(
            "CPU High Threshold (%): {:.0}",
            settings_state.working_config.thresholds.cpu_high
        )),
        ListItem::new(format!(
            "MEM High Threshold (%): {:.0}",
            settings_state.working_config.thresholds.mem_high
        )),
        ListItem::new(format!(
            "DISK High Threshold (%): {:.0}",
            settings_state.working_config.thresholds.disk_high
        )),
        ListItem::new(format!(
            "[{}] Containers Plugin",
            if settings_state
                .working_config
                .enabled_plugins
                .contains(&"containers".into())
            {
                "X"
            } else {
                " "
            }
        )),
        ListItem::new(format!(
            "[{}] Systemd Plugin",
            if settings_state
                .working_config
                .enabled_plugins
                .contains(&"systemd".into())
            {
                "X"
            } else {
                " "
            }
        )),
    ];

    let mut state = ListState::default().with_selected(Some(settings_state.selected_index));
    let list = List::new(items)
        .highlight_style(
            Style::default()
                .bg(app.theme.brand)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

    frame.render_stateful_widget(list, chunks[0], &mut state);

    let footer = Paragraph::new(Line::from(vec![
        Span::styled("Enter", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" Apply  "),
        Span::styled("Esc", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" Cancel  "),
        Span::styled("Space", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" Cycle/Toggle"),
    ]))
    .alignment(Alignment::Center)
    .block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(app.theme.text_secondary)),
    );

    frame.render_widget(footer, chunks[1]);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
