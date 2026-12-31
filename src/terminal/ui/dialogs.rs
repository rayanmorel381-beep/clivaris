use super::{C_ACCENT, C_ADD, C_DEL, C_DIM, C_USER, C_WARN};
use crate::patch::{DiffStyle, Hunk};
use crate::screen::*;

pub(super) fn draw_diff(f: &mut Frame, area: Rect, title: &str, hunks: &[Hunk], scroll: u16) {
    let mut lines = vec![];
    for h in hunks {
        lines.push(TLine::from(Span::styled(
            format!(
                "@@ -{},{} +{},{} @@",
                h.old_start, h.old_len, h.new_start, h.new_len
            ),
            Style::default().fg(C_ACCENT),
        )));
        for l in &h.lines {
            let color = match l.style() {
                DiffStyle::Add => C_ADD,
                DiffStyle::Remove => C_DEL,
                DiffStyle::Header => C_ACCENT,
                DiffStyle::Context => C_DIM,
            };
            let (old, _new) = match (l.old_no, l.new_no) {
                (Some(o), Some(n)) => (format!("{o:>5} {n:>5}"), String::new()),
                (Some(o), None) => (format!("{o:>5}     "), String::new()),
                (None, Some(n)) => (format!("    {n:>5}"), String::new()),
                (None, None) => (String::from("          "), String::new()),
            };
            lines.push(TLine::from(vec![
                Span::styled(old, Style::default().fg(Color::Rgb(90, 90, 110))),
                Span::styled(
                    format!(" {} ", l.marker),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(l.text.clone(), Style::default().fg(color)),
            ]));
        }
        lines.push(TLine::from(""));
    }
    let total = lines.len() as u16;
    let height = area.height.saturating_sub(2);
    let start = scroll.min(total.saturating_sub(height));
    let visible: Vec<TLine> = lines
        .iter()
        .skip(start as usize)
        .take(height as usize)
        .cloned()
        .collect();
    f.render_widget(
        Paragraph::new(visible).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {title} ")),
        ),
        area,
    );
}

pub(super) fn draw_yesno(
    f: &mut Frame,
    targets: &mut super::pointer::Targets,
    title: &str,
    body: &str,
) {
    let w = 60.min(f.area().width.saturating_sub(6));
    let area = centered(f.area(), w, 8);
    for (offset, key) in [(1, 'y'), (11, 'n')] {
        if offset + 7 < w {
            targets.push((
                Rect {
                    x: area.x + offset,
                    y: area.y + 5,
                    width: 7,
                    height: 1,
                },
                super::pointer::Action::Button(key),
            ));
        }
    }
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(vec![
            TLine::from(Span::styled(
                title,
                Style::default().fg(C_WARN).add_modifier(Modifier::BOLD),
            )),
            TLine::from(Span::raw("")),
            TLine::from(Span::raw(body)),
            TLine::from(Span::raw("")),
            TLine::from(Span::styled("[y] yes   [n] no", Style::default().fg(C_DIM))),
        ])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(C_WARN)),
        ),
        area,
    );
}

pub(super) fn draw_prompt(f: &mut Frame, title: &str, value: &str) {
    let w = 70.min(f.area().width.saturating_sub(6));
    let area = centered(f.area(), w, 5);
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(Span::styled(value.to_string(), Style::default())).block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {title} "))
                .border_style(Style::default().fg(C_USER)),
        ),
        area,
    );
}

pub(super) fn picker_items<'a>(
    items: &'a [(String, String)],
    filter: &str,
) -> impl Iterator<Item = (usize, &'a (String, String))> {
    let filter = filter.to_lowercase();
    items.iter().enumerate().filter(move |(_, (title, detail))| {
        filter.is_empty()
            || title.to_lowercase().contains(&filter)
            || detail.to_lowercase().contains(&filter)
    })
}

pub(super) fn draw_picker(
    f: &mut Frame,
    targets: &mut super::pointer::Targets,
    items: &[(String, String)],
    cursor: usize,
    filter: &str,
) {
    let w = 70.min(f.area().width.saturating_sub(6));
    let h = 14.min(f.area().height.saturating_sub(4));
    let area = centered(f.area(), w, h);
    f.render_widget(Clear, area);

    let filtered: Vec<_> = picker_items(items, filter).collect();

    let visible = area.height.saturating_sub(2) as usize;
    let start = (cursor.saturating_add(1).min(filtered.len())).saturating_sub(visible);
    for (row, (index, _)) in filtered.iter().skip(start).take(visible).enumerate() {
        targets.push((
            Rect {
                x: area.x + 1,
                y: area.y + 1 + row as u16,
                width: area.width.saturating_sub(2),
                height: 1,
            },
            super::pointer::Action::Pick(*index),
        ));
    }
    let list: Vec<ListItem> = filtered
        .iter()
        .map(|(_, (a, b))| {
            ListItem::new(TLine::from(vec![
                Span::raw(a.clone()),
                Span::styled(format!("  {b}"), Style::default().fg(C_DIM)),
            ]))
        })
        .collect();
    let mut state = ListState::default();
    state.select(Some(cursor.min(filtered.len().saturating_sub(1))));
    f.render_stateful_widget(
        List::new(list)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" search: {filter} "))
                    .border_style(Style::default().fg(C_USER)),
            )
            .highlight_style(Style::default().bg(Color::Rgb(45, 40, 60)))
            .highlight_symbol("▸ "),
        area,
        &mut state,
    );
}

pub(super) fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect {
        x,
        y,
        width: w,
        height: h,
    }
}

pub(super) fn draw_device(
    f: &mut Frame,
    targets: &mut super::pointer::Targets,
    (title, help, field): (String, &str, crate::application::DeviceField),
    input: &super::app::DeviceInput,
) {
    use super::pointer::Action;
    use crate::{application::DeviceField, input::KeyCode};
    let pairing = field == DeviceField::Pairing;
    let confirm = field == DeviceField::Confirm;
    let area = centered(
        f.area(),
        78.min(f.area().width.saturating_sub(2)),
        15.min(f.area().height),
    );
    targets.clear();
    f.render_widget(Clear, area);
    f.render_widget(
        Block::default()
            .borders(Borders::ALL)
            .title(" Clivaris · Phone ")
            .border_style(Style::default().fg(C_USER)),
        area,
    );
    let r = area.inner(Margin::new(1, 1));
    let row = |i: u16| Rect {
        y: r.y + i,
        height: 1,
        ..r
    };
    let text = |f: &mut Frame, rect: Rect, label: &str, color| {
        f.render_widget(
            Paragraph::new(label).style(Style::default().fg(color)),
            rect,
        )
    };
    text(f, row(0), &title, C_USER);
    let bottom = r.height.saturating_sub(1);
    let first = bottom.saturating_sub(7).clamp(1, 5);
    for (i, line) in help
        .lines()
        .take(first.saturating_sub(1) as usize)
        .enumerate()
    {
        text(f, row(i as u16 + 1), line, C_DIM);
    }
    let mut y = first;
    if !confirm {
        for secret in [false, true] {
            if !pairing && secret != (field == DeviceField::Secret) {
                continue;
            }
            let active = !pairing || input.secret == secret;
            let name = if secret {
                "Pairing code"
            } else if pairing {
                "Pairing port"
            } else {
                "Connection port"
            };
            let shown = if secret {
                input.masked()
            } else {
                input.port.clone()
            };
            let hint = if shown.is_empty() {
                if secret {
                    "6 digits"
                } else {
                    "4–5 digits"
                }
            } else {
                ""
            };
            let cursor = if active { "▏" } else { "" };
            let label = format!(
                " {} {name:<16}  {shown}{cursor}{hint}",
                if active { "›" } else { " " }
            );
            let rect = row(y);
            let style = if active && input.selected {
                Style::default().fg(Color::Black).bg(C_ADD)
            } else if active {
                Style::default().fg(C_ADD).bg(Color::Rgb(22, 51, 58))
            } else {
                Style::default().fg(C_USER).bg(Color::Rgb(22, 30, 44))
            };
            f.render_widget(
                Paragraph::new(format!("{label:<width$}", width = r.width as usize)).style(style),
                rect,
            );
            targets.push((rect, Action::DeviceField(secret)));
            y += 1;
        }
    }
    if bottom > y + 2 {
        text(
            f,
            row(y),
            if pairing {
                "Tab switch fields · Ctrl+A select · F2 select terminal text"
            } else {
                "F2 select terminal text"
            },
            C_DIM,
        );
        y += 1;
    }
    if bottom > y {
        f.render_widget(
            Paragraph::new(input.error.as_str())
                .wrap(Wrap { trim: false })
                .style(Style::default().fg(C_DEL)),
            Rect {
                height: bottom - y,
                ..row(y)
            },
        );
    }
    let mut buttons = vec![if confirm {
        ("[Y] Allow", KeyCode::Char('y'))
    } else {
        ("[Enter] Continue", KeyCode::Enter)
    }];
    if pairing {
        buttons.push(("[S] Already paired", KeyCode::Char('s')))
    }
    buttons.push(("[Esc] Cancel", KeyCode::Esc));
    let n = buttons.len() as u16;
    for (i, (label, key)) in buttons.into_iter().enumerate() {
        let start = r.width * i as u16 / n;
        let width = r.width * (i as u16 + 1) / n - start;
        let rect = Rect {
            x: r.x + start,
            width,
            ..row(bottom)
        };
        let short = match key {
            KeyCode::Enter => "Enter",
            KeyCode::Esc => "Esc",
            KeyCode::Char('s') => "S Skip",
            _ => "Y Yes",
        };
        let label = if label.len() > width as usize {
            short
        } else {
            label
        };
        let bg = if i == 0 {
            C_ACCENT
        } else if key == KeyCode::Esc {
            C_WARN
        } else {
            C_USER
        };
        f.render_widget(
            Paragraph::new(format!("{label:^width$}", width = width as usize))
                .style(Style::default().fg(Color::Black).bg(bg)),
            rect,
        );
        targets.push((rect, Action::Shortcut(key)));
    }
}
