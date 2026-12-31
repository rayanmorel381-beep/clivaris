use super::app::App;
use super::dialogs::draw_diff;
use super::{C_ACCENT, C_ADD, C_DEL, C_DIM, C_USER, C_WARN};
use crate::screen::*;
pub(super) fn draw_changes(
    f: &mut Frame,
    app: &App<impl super::app::Presentation>,
    summary: &[(std::path::PathBuf, crate::patch::PatchKind, usize, usize)],
    patches: &[crate::patch::Patch],
    area: Rect,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);

    let items: Vec<ListItem> = if summary.is_empty() {
        vec![ListItem::new(Span::styled(
            "no modified files",
            Style::default().fg(C_DIM),
        ))]
    } else {
        summary
            .iter()
            .map(|(p, kind, adds, rems)| {
                ListItem::new(TLine::from(vec![
                    Span::styled(
                        format!("{:<9}", kind.label()),
                        Style::default().fg(match kind {
                            crate::patch::PatchKind::Create => C_ADD,
                            crate::patch::PatchKind::Delete => C_DEL,
                            _ => C_WARN,
                        }),
                    ),
                    Span::raw(p.display().to_string()),
                    Span::styled(format!("  +{adds} -{rems}"), Style::default().fg(C_DIM)),
                ]))
            })
            .collect()
    };

    let mut state = ListState::default();
    if !summary.is_empty() {
        state.select(Some(app.selected_change.min(summary.len() - 1)));
    }
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" modified files "),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(45, 40, 60))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    f.render_widget(list, cols[0]);

    // Show the diff of the selected file.
    if let Some(entry) = summary.get(app.selected_change.min(summary.len().saturating_sub(1))) {
        if let Some(p) = patches.iter().rev().find(|p| p.path == entry.0) {
            let hunks = crate::patch::diff(
                p.before.as_deref().unwrap_or(""),
                p.after.as_deref().unwrap_or(""),
            );
            draw_diff(
                f,
                cols[1],
                &p.path.display().to_string(),
                &hunks,
                app.diff_scroll,
            );
            return;
        }
    }
    f.render_widget(
        Paragraph::new(Span::styled(
            "select a file to view changes",
            Style::default().fg(C_DIM),
        ))
        .block(Block::default().borders(Borders::ALL).title(" diff ")),
        cols[1],
    );
}

pub(super) fn draw_sessions(f: &mut Frame, app: &App<impl super::app::Presentation>, area: Rect) {
    let mut lines = vec![
        TLine::from(Span::styled(
            "Session history",
            Style::default().fg(C_ACCENT).add_modifier(Modifier::BOLD),
        )),
        TLine::from(""),
    ];
    lines.push(TLine::from(vec![
        Span::styled("current session  ", Style::default().fg(C_DIM)),
        Span::styled(&app.session_id, Style::default().fg(C_USER)),
    ]));
    let messages = app.message_count();
    lines.push(TLine::from(vec![
        Span::styled("messages          ", Style::default().fg(C_DIM)),
        Span::raw(format!("{} · {} tools", messages, app.tools.len())),
    ]));
    lines.push(TLine::from(vec![
        Span::styled("directory        ", Style::default().fg(C_DIM)),
        Span::raw(app.cwd.display().to_string()),
    ]));
    lines.push(TLine::from(""));
    if app.state.standard_commands() {
        lines.push(TLine::from(Span::styled(
            "/new   /save   /sessions list   /import   /quit",
            Style::default().fg(C_DIM),
        )));
    }
    f.render_widget(
        Paragraph::new(lines).block(Block::default().borders(Borders::ALL).title(" sessions ")),
        area,
    );
}

/// Full-width read-only view of every launch parameter, with the help text
/// that the sidebar truncates.
pub(super) fn draw_params_view(f: &mut Frame, params: &crate::params::ParamSet<std::alloc::System>, area: Rect) {
    let mut lines = vec![];
    let mut last = "";
    for p in &params.params {
        if p.group != last {
            if !last.is_empty() {
                lines.push(TLine::from(""));
            }
            lines.push(TLine::from(Span::styled(
                p.group.to_uppercase(),
                Style::default().fg(C_ACCENT).add_modifier(Modifier::BOLD),
            )));
            last = p.group;
        }
        lines.push(TLine::from(vec![
            Span::styled(format!("  {:<12}", p.name), Style::default().fg(C_DIM)),
            Span::styled(p.value.as_str().to_owned(), Style::default().fg(Color::White)),
        ]));
        if !p.help.is_empty() {
            lines.push(TLine::from(Span::styled(
                format!("  {:<12} {}", "", p.help),
                Style::default().fg(Color::Rgb(70, 70, 85)),
            )));
        }
    }
    f.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" launch parameters ")
                    .border_style(Style::default().fg(C_ACCENT)),
            )
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub(super) fn draw_help(
    f: &mut Frame,
    state: &impl super::app::Presentation,
    offset: usize,
    area: Rect,
) {
    let mut lines = vec![];
    for (k, v, _) in super::help_rows(state)
        .skip(offset)
        .take(area.height.saturating_sub(2) as usize)
    {
        lines.push(TLine::from(vec![
            Span::styled(format!("{k:<12}"), Style::default().fg(C_USER)),
            Span::raw(v),
        ]));
    }
    f.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" help · ↑ ↓ PgUp PgDn "),
        ),
        area,
    );
}
