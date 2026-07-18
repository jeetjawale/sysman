use crate::app::App;
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

pub fn draw(frame: &mut Frame, _area: Rect, app: &mut App) {
    let Some(dialog) = &app.overlay.confirmation else {
        return;
    };

    let area = frame.area();
    
    // We want a smaller modal centered on screen
    let modal_area = centered_rect(50, 25, area);
    frame.render_widget(Clear, modal_area);

    let block = Block::default()
        .title(" Confirmation Required ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.status_warn))
        .bg(Color::Black);

    frame.render_widget(block.clone(), modal_area);

    let inner_area = modal_area.inner(Margin {
        vertical: 1,
        horizontal: 2,
    });

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(3),
        ])
        .split(inner_area);

    let msg_text = format!("\n{}", dialog.message);
    let msg_paragraph = Paragraph::new(msg_text)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(Style::default().fg(app.theme.text_secondary));

    frame.render_widget(msg_paragraph, chunks[0]);

    // Footer with Yes / No options using Esc/Enter
    let buttons = Line::from(vec![
        Span::styled(" [Esc] No ", Style::default().fg(app.theme.text_muted)),
        Span::raw("    "),
        Span::styled(" [Enter] Yes ", Style::default().fg(app.theme.brand).add_modifier(Modifier::BOLD)),
    ]);

    let footer = Paragraph::new(buttons)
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
