use super::app::App;
use super::app::{LineKind, View};
use super::{C_ACCENT, C_ASSISTANT, C_DEL, C_DIM, C_USER, C_WARN};
use crate::screen::*;
pub(super) fn draw_chat(f: &mut Frame, app: &App<impl super::app::Presentation>, area: Rect) {
    let mut lines: Vec<TLine> = vec![];
    if app.command_mode {
        let width = usize::from(area.width.saturating_sub(2)).max(1);
        let height = usize::from(area.height.saturating_sub(2));
        for line in app.lines.iter().rev().skip(usize::from(app.chat_scroll)) {
            if lines.len() >= height {
                break;
            }
            let color = match line.kind {
                LineKind::User => C_USER,
                LineKind::ToolErr => C_DEL,
                LineKind::ToolDenied => C_WARN,
                LineKind::System => Color::White,
                _ => C_ASSISTANT,
            };
            let chars: Vec<char> = line.text.chars().collect();
            for chunk in chars.chunks(width).rev().take(height - lines.len()) {
                lines.push(TLine::from(Span::styled(
                    chunk.iter().collect::<String>(),
                    Style::default().fg(color),
                )));
            }
        }
        lines.reverse();
    }
    for l in app
        .lines
        .iter()
        .take(if app.command_mode { 0 } else { app.lines.len() })
    {
        match &l.kind {
            LineKind::User => lines.push(TLine::from(vec![
                Span::styled(
                    "❯ ",
                    Style::default().fg(C_USER).add_modifier(Modifier::BOLD),
                ),
                Span::styled(l.text.clone(), Style::default().fg(C_USER)),
            ])),
            LineKind::Assistant => {
                lines.push(TLine::from(Span::styled(
                    l.text.clone(),
                    Style::default().fg(C_ASSISTANT),
                )));
            }
            LineKind::Reasoning => {
                lines.push(TLine::from(Span::styled(
                    l.text.clone(),
                    Style::default().fg(C_DIM),
                )));
            }
            LineKind::ToolOk => {
                lines.push(TLine::from(Span::styled(
                    format!("  ⚙ {}", l.text),
                    Style::default().fg(C_DIM),
                )));
            }
            LineKind::ToolErr => {
                lines.push(TLine::from(Span::styled(
                    format!("  ✗ {}", l.text),
                    Style::default().fg(C_DEL),
                )));
            }
            LineKind::ToolDenied => {
                lines.push(TLine::from(Span::styled(
                    format!("  ⨯ {}", l.text),
                    Style::default().fg(C_WARN),
                )));
            }
            LineKind::System => {
                lines.push(TLine::from(Span::styled(
                    format!("  {}", l.text),
                    Style::default().fg(C_ACCENT),
                )));
            }
            LineKind::Block(title) => {
                lines.push(TLine::from(Span::styled(
                    title.clone(),
                    Style::default().fg(C_ACCENT).add_modifier(Modifier::BOLD),
                )));
                for l in l.text.lines() {
                    lines.push(TLine::from(Span::raw(format!("  {l}"))));
                }
            }
        }
        if !app.command_mode {
            lines.push(TLine::from(""));
        }
    }
    if !app.streaming.is_empty() {
        lines.push(TLine::from(Span::styled(
            app.streaming.clone(),
            Style::default().fg(C_ASSISTANT),
        )));
    }

    let total = lines.len() as u16;
    let height = area.height.saturating_sub(2);
    let start = if app.command_mode {
        0
    } else {
        total.saturating_sub(height.saturating_add(app.chat_scroll))
    };
    let visible: Vec<TLine> = lines.iter().skip(start as usize).cloned().collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(if app.plain_console() || area.width < 32 {
            short(&app.model)
        } else {
            format!(" Clivaris · {} ", short(&app.model))
        })
        .border_style(Style::default().fg(C_ACCENT));
    f.render_widget(
        Paragraph::new(visible)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub(super) fn draw_status(f: &mut Frame, app: &App<impl super::app::Presentation>, area: Rect) {
    let left = if app.busy {
        format!(" ⏳ {} ", app.status)
    } else {
        format!(" {} ", app.status)
    };
    let right = match app.view {
        View::Chat if app.command_mode => "Tab panels · /help · Ctrl+Q quit ",
        View::Chat => "Tab files · Ctrl+/ help ",
        View::Changes => "↑↓ scroll · Tab back ",
        View::Sessions | View::Params => "Tab back ",
        View::Help => "Tab back ",
    };
    let w = area.width as usize;
    let rw = right.chars().count().min(w);
    let lw = left.chars().count().min(w.saturating_sub(rw));
    let pad = w.saturating_sub(lw + rw);
    let spans = vec![
        Span::styled(
            left,
            Style::default().fg(if app.busy { C_WARN } else { C_DIM }),
        ),
        Span::raw(" ".repeat(pad)),
        Span::styled(right, Style::default().fg(C_DIM)),
    ];
    f.render_widget(Paragraph::new(TLine::from(spans)), area);
}

pub(super) fn draw_input(f: &mut Frame, app: &App<impl super::app::Presentation>, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(C_USER));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let w = inner.width as usize;
    if w == 0 {
        return;
    }
    // Scroll the buffer so the caret stays inside the field.
    let caret = app.input[..app.cursor.min(app.input.len())].chars().count();
    if app.command_mode {
        let start = caret.saturating_sub(w.saturating_sub(3));
        let before: String = app.input[..app.cursor].chars().skip(start).collect();
        let mut tail = app.input[app.cursor..].chars();
        let current = tail.next().unwrap_or(' ');
        let spans = vec![
            Span::styled("❯ ", Style::default().fg(C_USER)),
            Span::raw(before),
            Span::styled(
                current.to_string(),
                Style::default().fg(Color::Black).bg(C_USER),
            ),
            Span::raw(tail.as_str()),
        ];
        f.render_widget(Paragraph::new(TLine::from(spans)), inner);
        return;
    }
    let scroll = caret.saturating_sub(w.saturating_sub(1));
    let visible: String = app.input.chars().skip(scroll).take(w).collect();
    let pad = w.saturating_sub(visible.chars().count());
    let spans = vec![
        Span::styled(format!(" {visible}"), Style::default().fg(Color::White)),
        Span::styled(" ".repeat(pad), Style::default()),
    ];
    f.render_widget(Paragraph::new(TLine::from(spans)), inner);
}

fn short(s: &str) -> String {
    if s.chars().count() > 28 {
        format!("{}…", s.chars().take(27).collect::<String>())
    } else {
        s.to_string()
    }
}
