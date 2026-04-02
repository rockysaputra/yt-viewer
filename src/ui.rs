use crate::app::{App, Focus};
use crate::events::RepeatMode;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(5),
            Constraint::Length(6),
        ])
        .split(f.size());

    render_search(f, app, chunks[0]);
    render_results(f, app, chunks[1]);
    render_queue(f, app, chunks[2]);
    render_now_playing(f, app, chunks[3]);
}

fn render_search(f: &mut Frame, app: &App, area: Rect) {
    let border_style = if app.focus == Focus::Search {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Search ")
        .border_style(border_style);

    let loading = if app.is_loading { " [searching...]" } else { "" };
    let text = format!("> {}{}", app.search_input, loading);
    let paragraph = Paragraph::new(text).block(block);
    f.render_widget(paragraph, area);
}

fn render_results(f: &mut Frame, app: &App, area: Rect) {
    let border_style = if app.focus == Focus::Results {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Results (↑↓ navigate  Enter play  a add to queue) ")
        .border_style(border_style);

    if let Some(ref msg) = app.status_message {
        let p = Paragraph::new(msg.as_str())
            .style(Style::default().fg(Color::Red))
            .block(block);
        f.render_widget(p, area);
        return;
    }

    let items: Vec<ListItem> = app
        .search_results
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let is_playing = app
                .now_playing
                .as_ref()
                .map(|np| np.id == v.id)
                .unwrap_or(false);
            let is_selected = i == app.selected_result;
            let prefix = if is_selected { "► " } else { "  " };
            let play_icon = if is_playing { "♪ " } else { "  " };
            let line = Line::from(vec![
                Span::raw(format!("{prefix}{play_icon}{:<48}", truncate(&v.title, 46))),
                Span::styled(
                    format!(" [{:>5}]", v.duration_display()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("  {}", truncate(&v.channel, 20)),
                    Style::default().fg(Color::Cyan),
                ),
            ]);
            let style = if is_selected {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.selected_result));
    let list = List::new(items).block(block);
    f.render_stateful_widget(list, area, &mut state);
}

fn render_queue(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" Queue ({}) ", app.queue.len()));
    let items: Vec<ListItem> = app
        .queue
        .iter()
        .take(3)
        .map(|v| ListItem::new(format!("  {} [{}]", truncate(&v.title, 55), v.duration_display())))
        .collect();
    let list = List::new(items).block(block);
    f.render_widget(list, area);
}

fn render_now_playing(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Length(1),
            Constraint::Length(3),
        ])
        .split(area);

    let (title, channel, duration) = match &app.now_playing {
        Some(v) => (v.title.as_str(), v.channel.as_str(), v.duration_secs),
        None => ("No track playing", "", 0),
    };

    let shuffle_str = if app.shuffle { "[S]" } else { "[ ]" };
    let repeat_str = match app.repeat {
        RepeatMode::Off => "[R:off]",
        RepeatMode::One => "[R:1]  ",
        RepeatMode::All => "[R:all]",
    };
    let pause_icon = if app.is_paused { "▶ " } else { "⏸ " };
    let vol_pct = (app.volume * 100.0) as u32;

    let header = Paragraph::new(Line::from(vec![
        Span::styled(pause_icon, Style::default().fg(Color::Green)),
        Span::styled(
            truncate(title, 40),
            Style::default().add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(" — {channel}")),
        Span::styled(
            format!("  {}/{}", fmt_time(app.position_secs), fmt_time(duration)),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            format!("  Vol:{vol_pct}%  {shuffle_str} {repeat_str}"),
            Style::default().fg(Color::DarkGray),
        ),
    ]))
    .block(
        Block::default()
            .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT)
            .title(" Now Playing "),
    );
    f.render_widget(header, chunks[0]);

    let progress = if duration > 0 {
        (app.position_secs * 100 / duration) as u16
    } else {
        0
    };
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(Color::Green))
        .percent(progress.min(100));
    f.render_widget(gauge, chunks[1]);

    let hints = Paragraph::new(
        " [Space]play/pause  [←→]seek  [n]ext  [b]ack  [a]dd  [+/-]vol  [s]huffle  [r]epeat  [/]search  [q]uit",
    )
    .style(Style::default().fg(Color::DarkGray))
    .block(Block::default().borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM));
    f.render_widget(hints, chunks[2]);
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..s.char_indices().nth(max.saturating_sub(1)).map(|(i, _)| i).unwrap_or(s.len())])
    }
}

fn fmt_time(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
