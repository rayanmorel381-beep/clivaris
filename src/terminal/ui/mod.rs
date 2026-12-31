pub mod app;
pub mod event;
pub mod sidebar;

use crate::screen::*;
mod brand;
mod chat;
mod confirm;
mod dialogs;
mod pointer;
mod runtime;
mod views;
use app::{App, Modal, Presentation, View};
use chat::{draw_chat, draw_input, draw_status};
use dialogs::{draw_picker, draw_prompt, draw_yesno};
pub use runtime::run;
pub use sidebar::{C_ACCENT, C_ADD, C_ASSISTANT, C_DEL, C_DIM, C_USER, C_WARN};
use views::{draw_changes, draw_help, draw_params_view, draw_sessions};
// One ordered list for both displayed shortcuts and clickable rows.
use crate::input::KeyCode;
use pointer::Action;
type HelpRow = (&'static str, &'static str, Option<Action>);
const HELP_ROWS: &[HelpRow] = &[
    ("Enter", "send message", Some(Action::Back)),
    (
        "F9",
        "toggle the left panel",
        Some(Action::Shortcut(KeyCode::F(9))),
    ),
    ("F5", "toggle log auto-scroll", Some(Action::Logs)),
    (
        "F8 / F6",
        "scroll log",
        Some(Action::Shortcut(KeyCode::F(8))),
    ),
    (
        "F7",
        "log level · all → debug → info → warn → errors",
        Some(Action::Shortcut(KeyCode::F(7))),
    ),
    (
        "Tab",
        "switch between chat, files, sessions and help",
        Some(Action::Next),
    ),
    (
        "↑ ↓",
        "browse prompt history",
        Some(Action::Shortcut(KeyCode::Up)),
    ),
    (
        "F2",
        "toggle terminal text selection and mouse clicks",
        None,
    ),
    ("Ctrl+Q", "quit", Some(Action::Draft("/quit"))),
    ("", "", None),
];
fn help_rows(state: &impl Presentation) -> impl Iterator<Item = HelpRow> {
    HELP_ROWS.iter().copied().chain(
        crate::commands::entries(state).map(|(cmd, label)| (cmd, label, Some(Action::Draft(cmd)))),
    )
}

pub fn draw(
    f: &mut Frame,
    app: &mut App<impl Presentation>,
    patch_summary: &[(std::path::PathBuf, crate::patch::PatchKind, usize, usize)],
    patches: &[crate::patch::Patch],
    params: &crate::params::ParamSet<std::alloc::System>,
    bus: &crate::telemetry::LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>,
) {
    app.targets.clear();
    draw_content(f, app, patch_summary, patches, params, bus);
    if !matches!(app.modal, Modal::None) {
        f.logo = None;
    }
    if let Some(theme) = &app.theme {
        let area = f.area();
        if f.pixels.is_some() {
            f.image = app.background.selected(theme).cloned();
        } else {
            f.paint_background(app.background.colors(theme, (area.width, area.height)));
        }
    }
}

fn draw_content(
    f: &mut Frame,
    app: &mut App<impl Presentation>,
    patch_summary: &[(std::path::PathBuf, crate::patch::PatchKind, usize, usize)],
    patches: &[crate::patch::Patch],
    params: &crate::params::ParamSet<std::alloc::System>,
    bus: &crate::telemetry::LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>,
) {
    let area = f.area();
    if let Some(theme) = &app.theme {
        let mut active = theme.clone();
        if app.background.black() {
            active.black_background();
        }
        f.theme = Some(active);
    }

    if area.width < 24 || area.height < 7 {
        let title = if app.plain_console() {
            app.model.clone()
        } else {
            format!("{} · Clivaris", app.model)
        };
        f.render_widget(Paragraph::new(title), area);
        return;
    }
    let sidebar_width = if area.width >= 86 && area.height >= 15 {
        app.sidebar_width()
    } else {
        0
    };
    // Left column mirrors the opencode shell: log + parameters, always visible.
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(sidebar_width), Constraint::Min(40)])
        .split(area);

    if sidebar_width > 0 {
        sidebar::draw_sidebar(f, columns[0], params, bus, app.log_scroll, app.follow_log);
    }

    let content = match &app.theme {
        Some(theme) => brand::banner(f, theme, columns[1]),
        None => columns[1],
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(3),
        ])
        .split(content);

    if app.view == View::Help {
        app.help_scroll = app.help_scroll.min(
            help_rows(&app.state)
                .count()
                .saturating_sub(chunks[0].height.saturating_sub(2) as usize),
        );
    }
    if matches!(app.modal, Modal::None) {
        app.panel_targets(columns[0], columns[1], &chunks, params, patch_summary.len());
    }
    match app.view {
        View::Chat => draw_chat(f, app, chunks[0]),
        View::Changes => draw_changes(f, app, patch_summary, patches, chunks[0]),
        View::Sessions => draw_sessions(f, app, chunks[0]),
        View::Params => draw_params_view(f, params, chunks[0]),
        View::Help => draw_help(f, &app.state, app.help_scroll, chunks[0]),
    }

    draw_status(f, app, chunks[1]);
    if matches!(app.modal, Modal::None) {
        app.command_targets(f, chunks[0]);
    }

    if matches!(app.view, View::Chat) && !app.busy {
        draw_input(f, app, chunks[2]);
    } else {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(if app.plain_console() {
                " Running · Ctrl+Q to quit "
            } else {
                app.state.busy_title()
            });
        f.render_widget(Paragraph::new("").block(block), chunks[2]);
    }

    match &app.modal {
        Modal::None => {}
        Modal::Device { flow, input } => {
            dialogs::draw_device(f, &mut app.targets, flow.question(), input)
        }
        modal @ Modal::Confirm { .. } => {
            confirm::draw_confirm(f, app.diff_scroll, &mut app.targets, modal)
        }
        Modal::YesNo { title, body } => draw_yesno(f, &mut app.targets, title, body),
        Modal::Prompt { title, value } => draw_prompt(f, title, value),
        Modal::Picker {
            items,
            cursor,
            filter,
        } => draw_picker(f, &mut app.targets, items, *cursor, filter),
    }
}
