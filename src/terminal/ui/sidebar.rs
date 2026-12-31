use crate::screen::*;

use logaris::logger::{LogEvent, LogLevel};

use crate::params::ParamSet;
use crate::telemetry::LogBus;

pub const C_USER: Color = Color::Cyan;
pub const C_ASSISTANT: Color = Color::Green;
pub const C_DIM: Color = Color::DarkGray;
pub const C_ACCENT: Color = Color::Magenta;
pub const C_ADD: Color = Color::Rgb(80, 200, 120);
pub const C_DEL: Color = Color::Rgb(240, 110, 110);
pub const C_WARN: Color = Color::Rgb(240, 190, 90);

/// Left column: launch parameters on top, the whole binary's log stream below.
pub fn draw_sidebar(
    f: &mut Frame,
    area: Rect,
    params: &ParamSet<std::alloc::System>,
    bus: &LogBus<
        std::alloc::System,
        Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>,
    >,
    log_scroll: u16,
    follow: bool,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(params_height(params)),
            Constraint::Min(3),
        ])
        .split(area);

    draw_params(f, rows[0], params);
    draw_logs(f, rows[1], bus, log_scroll, follow);
}

pub(super) fn params_height(params: &ParamSet<std::alloc::System>) -> u16 {
    let mut h = 2; // borders
    let mut last = "";
    for p in &params.params {
        if p.group != last {
            h += 1; // group header
            last = p.group;
        }
        h += 1;
    }
    h
}

fn draw_params(f: &mut Frame, area: Rect, params: &ParamSet<std::alloc::System>) {
    let mut lines = vec![];
    let mut last = "";
    for p in &params.params {
        if p.group != last {
            lines.push(TLine::from(Span::styled(
                p.group.to_uppercase(),
                Style::default().fg(C_ACCENT).add_modifier(Modifier::BOLD),
            )));
            last = p.group;
        }
        lines.push(TLine::from(vec![
            Span::styled(
                format!("  {:<11} ", ellipsis(p.name, 11)),
                Style::default().fg(C_DIM),
            ),
            Span::styled(ellipsis(&p.value, 28), Style::default().fg(Color::White)),
        ]));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" parameters ")
        .border_style(Style::default().fg(C_ACCENT));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_logs(
    f: &mut Frame,
    area: Rect,
    bus: &LogBus<
        std::alloc::System,
        Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>,
    >,
    scroll: u16,
    follow: bool,
) {
    let events = bus
        .snapshot()
        .unwrap_or_else(|_| primaris::Vector::new(std::alloc::System));
    let inner_h = area.height.saturating_sub(2) as usize;
    let title = format!(
        " log · {} · {} {} ",
        bus.min_level().label(),
        events.len(),
        if follow { "⏎ follow" } else { "⏸ paused" }
    );

    if events.is_empty() {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .border_style(Style::default().fg(C_DIM));
        f.render_widget(
            Paragraph::new(Span::styled("no logs", Style::default().fg(C_DIM))).block(block),
            area,
        );
        return;
    }

    // A 46-column sidebar cannot hold level+component+code+detail. Detail is
    // what the user actually reads, so columns are given up in that order.
    let width = area.width.saturating_sub(2) as usize;
    let styled: Vec<TLine> = events.iter().map(|e| styled_line(e, width)).collect();
    let start = if follow {
        styled.len().saturating_sub(inner_h)
    } else {
        (scroll as usize).min(styled.len().saturating_sub(inner_h))
    };
    let visible: Vec<TLine> = styled.into_iter().skip(start).take(inner_h).collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(C_DIM));
    f.render_widget(Paragraph::new(visible).block(block), area);
}

fn styled_line(e: &LogEvent<std::alloc::System>, width: usize) -> TLine {
    let (tag, color) = match e.level {
        LogLevel::Trace => ("TRC", C_DIM),
        LogLevel::Debug => ("DBG", C_DIM),
        LogLevel::Info => ("INF", C_ASSISTANT),
        LogLevel::Warn => ("WRN", C_WARN),
        LogLevel::Error => ("ERR", C_DEL),
        LogLevel::Fatal => ("FTL", C_DEL),
    };
    let (component_w, code_w) = match width {
        0..=24 => (0, 0),
        25..=40 => (6, 10),
        41..=56 => (9, 14),
        _ => (12, 20),
    };

    let mut spans = vec![Span::styled(format!("{tag} "), Style::default().fg(color))];
    let mut used = 4;
    if component_w > 0 {
        spans.push(Span::styled(
            format!("{:<component_w$} ", ellipsis(&e.component, component_w)),
            Style::default().fg(C_USER),
        ));
        used += component_w + 1;
    }
    if code_w > 0 {
        spans.push(Span::styled(
            format!("{:<code_w$} ", ellipsis(&e.code, code_w)),
            Style::default().fg(color),
        ));
        used += code_w + 1;
    }
    spans.push(Span::raw(ellipsis(&e.detail, width.saturating_sub(used))));
    TLine::from(spans)
}

pub fn ellipsis(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else if max <= 1 {
        "…".to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    }
}
