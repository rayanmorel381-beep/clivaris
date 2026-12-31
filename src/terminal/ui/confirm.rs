use crate::ui::{
    dialogs::{centered, draw_diff},
    C_ADD, C_DEL, C_DIM, C_WARN,
};
use crate::{patch::Hunk, screen::*, ui::app::Modal};

pub(super) fn draw_confirm(
    f: &mut Frame,
    scroll: u16,
    targets: &mut crate::ui::pointer::Targets,
    modal: &Modal,
) {
    let Modal::Confirm {
        title,
        reason,
        target,
        hunks,
        pending,
    } = modal
    else {
        return;
    };
    let w = 90.min(f.area().width.saturating_sub(6));
    let h = (area_h(hunks) + 9).min(f.area().height.saturating_sub(4));
    let area = centered(f.area(), w, h);
    f.render_widget(Clear, area);

    let outer = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(C_WARN).add_modifier(Modifier::BOLD))
        .title(format!(" ⚠ {title} "))
        .title_alignment(Alignment::Center);
    f.render_widget(outer, area);

    let inner = area.inner(Margin::new(2, 1));
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .split(inner);

    let header = vec![
        TLine::from(Span::styled(reason.as_str(), Style::default())),
        TLine::from(""),
        TLine::from(Span::styled(target.as_str(), Style::default().fg(C_DIM))),
    ];
    f.render_widget(Paragraph::new(header), rows[0]);

    if pending.is_some() {
        draw_diff(f, rows[1], "diff", hunks, scroll);
    } else {
        f.render_widget(
            Paragraph::new(Span::styled(
                "y: allow once    a: always allow    n/Esc: deny",
                Style::default().fg(C_DIM),
            ))
            .wrap(Wrap { trim: false }),
            rows[1],
        );
    }

    let mut offset = 0;
    for (text, key) in [
        (" y  allow once   ", 'y'),
        (" a  always   ", 'a'),
        (" n  deny   ", 'n'),
    ] {
        let width = text.chars().count() as u16;
        if offset + width <= rows[2].width && rows[2].height > 0 {
            targets.push((
                Rect {
                    x: rows[2].x + offset,
                    y: rows[2].y,
                    width,
                    height: 1,
                },
                crate::ui::pointer::Action::Button(key),
            ));
        }
        offset += width;
    }
    let footer = TLine::from(vec![
        Span::styled(
            " y ",
            Style::default()
                .fg(Color::Black)
                .bg(C_ADD)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" allow once   "),
        Span::styled(
            " a ",
            Style::default()
                .fg(Color::Black)
                .bg(C_WARN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" always   "),
        Span::styled(
            " n ",
            Style::default()
                .fg(Color::White)
                .bg(C_DEL)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" deny   "),
        Span::styled(" ↑↓ ", Style::default().fg(C_DIM)),
        Span::raw(" scroll"),
    ]);
    f.render_widget(Paragraph::new(footer), rows[2]);
}

fn area_h(hunks: &[Hunk]) -> u16 {
    let n: usize = hunks.iter().map(|h| h.lines.len() + 2).sum();
    n.min(26) as u16
}
