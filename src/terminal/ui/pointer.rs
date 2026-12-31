use super::app::{App, KeyOutcome, Modal, View};
use crate::input::{KeyCode, KeyEvent, KeyModifiers};
use crate::screen::{width, Constraint, Direction, Layout, Rect};

pub(super) type Targets = Vec<(Rect, Action)>;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Input,
    DeviceField(bool),
    Params,
    Logs,
    Help,
    Back,
    Next,
    Change(usize),
    Pick(usize),
    Button(char),
    Draft(&'static str),
    Shortcut(KeyCode),
}

impl<S: super::app::Presentation> App<S> {
    pub(super) fn panel_targets(
        &mut self,
        side: Rect,
        main: Rect,
        chunks: &[Rect],
        params: &crate::params::ParamSet<std::alloc::System>,
        changes: usize,
    ) {
        use Action::*;
        let panels = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(super::sidebar::params_height(params)),
                Constraint::Min(3),
            ])
            .split(side);
        self.targets
            .extend([(panels[0], Params), (panels[1], Logs)]);
        let content = chunks[0];
        if content.y > main.y {
            self.targets.push((
                Rect {
                    height: content.y - main.y,
                    ..main
                },
                Draft("/theme "),
            ));
        }
        let status = chunks[1];
        self.targets
            .push((status, if self.view == View::Chat { Next } else { Back }));
        if self.view == View::Chat {
            let suffix = if self.command_mode {
                "/help · Ctrl+Q quit "
            } else {
                "Ctrl+/ help "
            };
            let w = suffix.chars().count() as u16;
            if status.width >= w {
                let x = status.x + status.width - w;
                self.targets.push((
                    Rect {
                        x,
                        width: w,
                        ..status
                    },
                    Help,
                ));
                if self.command_mode {
                    self.targets.push((
                        Rect {
                            x: x + 8,
                            width: w - 8,
                            ..status
                        },
                        Draft("/quit"),
                    ));
                }
            }
        }
        if !self.busy {
            self.targets.push((chunks[2], Input));
        }
        if self.view == View::Changes {
            let list = Layout::default()
                .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
                .split(content)[0];
            for index in 0..changes.min(list.height.saturating_sub(2) as usize) {
                self.targets.push((
                    Rect {
                        x: list.x + 1,
                        y: list.y + 1 + index as u16,
                        width: list.width.saturating_sub(2),
                        height: 1,
                    },
                    Change(index),
                ));
            }
        }
        if self.view == View::Help {
            for (i, (_, _, action)) in super::help_rows(&self.state)
                .skip(self.help_scroll)
                .enumerate()
                .take(content.height.saturating_sub(2) as usize)
            {
                if let Some(action) = action {
                    self.targets.push((
                        Rect {
                            x: content.x + 1,
                            y: content.y + 1 + i as u16,
                            width: content.width.saturating_sub(2),
                            height: 1,
                        },
                        action,
                    ));
                }
            }
        }
    }

    // Use rendered cells so shortcuts remain aligned after wrapping or resizing.
    pub(super) fn command_targets(&mut self, frame: &crate::screen::Frame, area: Rect) {
        if !matches!(self.view, View::Chat | View::Sessions) || area.width < 3 {
            return;
        }
        let stride = frame.area().width as usize;
        for y in area.y + 1..(area.y + area.height).saturating_sub(1) {
            let start = y as usize * stride + area.x as usize + 1;
            let cells = &frame.cells()[start..start + area.width as usize - 2];
            let line: String = cells
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
                .collect();
            for (cmd, _) in crate::commands::entries(&self.state) {
                for (i, _) in line.match_indices(cmd) {
                    if !line[..i].ends_with(char::is_whitespace) && i != 0 {
                        continue;
                    }
                    let rest = &line[i + cmd.len()..];
                    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
                        continue;
                    }
                    let (cmd, rest) = if cmd == "/sessions" && rest.starts_with(" list") {
                        ("/sessions list", &rest[5..])
                    } else {
                        (cmd, rest)
                    };
                    let pad = rest.chars().take_while(|c| *c == ' ').count().min(2);
                    self.targets.push((
                        Rect {
                            x: area.x + 1 + line[..i].chars().count() as u16,
                            y,
                            width: (cmd.chars().count() + pad) as u16,
                            height: 1,
                        },
                        Action::Draft(cmd),
                    ));
                }
            }
        }
    }

    pub(super) fn click(&mut self, x: u16, y: u16) -> KeyOutcome {
        use Action::*;
        let Some(&(r, action)) = self
            .targets
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x - r.x < r.width && y >= r.y && y - r.y < r.height)
        else {
            return KeyOutcome::None;
        };
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        if let (Modal::Device { input, .. }, DeviceField(secret)) = (&mut self.modal, action) {
            input.focus(secret);
            return KeyOutcome::None;
        }
        match (&self.modal, action) {
            (Modal::Device { .. }, Shortcut(k)) => return self.handle_key(key(k)),
            (Modal::Picker { .. }, Pick(i)) => return KeyOutcome::PickerPick(i),
            (Modal::None, _) => (),
            (Modal::Prompt { .. } | Modal::Picker { .. }, _) => return KeyOutcome::None,
            (_, Button(c)) => return self.handle_key(key(KeyCode::Char(c))),
            _ => return KeyOutcome::None,
        }
        match action {
            Input => {
                self.view = View::Chat;
                let prefix = if self.command_mode { 2 } else { 1 };
                let caret = self.input[..self.cursor].chars().count();
                let inner = r.width.saturating_sub(2) as usize;
                let start = caret.saturating_sub(inner.saturating_sub(if self.command_mode {
                    3
                } else {
                    1
                }));
                let mut column = (x - r.x).saturating_sub(1 + prefix);
                self.cursor = self
                    .input
                    .char_indices()
                    .skip(start)
                    .find_map(|(i, c)| {
                        let cells = width(c);
                        if column < cells {
                            Some(i)
                        } else {
                            column -= cells;
                            None
                        }
                    })
                    .unwrap_or(self.input.len());
            }
            Params => {
                self.view = if self.view == View::Params {
                    View::Chat
                } else {
                    View::Params
                }
            }
            Logs => return self.handle_key(key(KeyCode::F(5))),
            Help => self.view = View::Help,
            Back => self.view = View::Chat,
            Next => return self.handle_key(key(KeyCode::Tab)),
            Change(i) => {
                self.selected_change = i;
                self.diff_scroll = 0;
            }
            Draft(s) if !self.busy => {
                self.view = View::Chat;
                if self.input.is_empty() {
                    self.input.push_str(s);
                    self.cursor = self.input.len();
                }
            }
            Shortcut(code) => {
                if code == KeyCode::Up {
                    self.view = View::Chat;
                }
                return self.handle_key(key(code));
            }
            _ => {}
        }
        KeyOutcome::None
    }
}
