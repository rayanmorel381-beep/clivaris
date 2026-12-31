use std::path::PathBuf;

use crate::input::{KeyCode, KeyEvent, KeyModifiers};

/// Application-specific state and labels used by the shared terminal.
pub trait Presentation {
    /// Include the standard Clivaris command rows and transcript shortcuts.
    fn standard_commands(&self) -> bool {
        false
    }
    fn commands(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }
    fn message_count(&self, prompts: usize) -> usize {
        prompts
    }
    fn plain_console(&self) -> bool {
        true
    }
    fn busy_title(&self) -> &'static str {
        " Running · Ctrl+Q to quit "
    }
}
impl Presentation for () {
    fn standard_commands(&self) -> bool {
        true
    }
}

/// A rendered line in the transcript.
#[derive(Debug, Clone)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    User,
    Assistant,
    Reasoning,
    ToolOk,
    ToolErr,
    ToolDenied,
    System,
    /// Multi-line block rendered with a left gutter (diffs, command output).
    Block(String),
}

#[derive(Debug, Clone)]
pub struct ToolEntry {
    pub name: String,
    pub summary: String,
    pub ok: bool,
}

#[derive(PartialEq, Eq)]
pub enum View {
    Chat,
    /// Full-screen read-only dump of the launch parameters.
    Params,
    /// File list + diff viewer.
    Changes,
    /// Session history browser.
    Sessions,
    Help,
}

mod device;
pub use device::DeviceInput;
pub enum Modal {
    Device {
        flow: Box<dyn crate::application::DeviceFlow>,
        input: DeviceInput,
    },
    None,

    /// Permission prompt, or diff approval.
    Confirm {
        title: String,
        reason: String,
        target: String,
        hunks: Vec<crate::patch::Hunk>,
        pending: Option<crate::preview::PendingChange>,
    },
    YesNo {
        title: String,
        body: String,
    },
    /// Free-text input for the session search.
    Prompt {
        title: String,
        value: String,
    },
    /// Fuzzy session picker.
    Picker {
        items: Vec<(String, String)>,
        cursor: usize,
        filter: String,
    },
}

pub struct App<S = ()> {
    pub state: S,
    pub(super) targets: Vec<(crate::screen::Rect, super::pointer::Action)>,
    pub background: crate::terminal::background::Background,
    pub theme: Option<crate::terminal::theme::Theme>,
    pub command_mode: bool,
    pub input: String,
    /// Byte offset of the caret inside `input`.
    pub cursor: usize,
    pub lines: Vec<Line>,
    pub tools: Vec<ToolEntry>,
    pub view: View,
    pub modal: Modal,
    pub busy: bool,
    pub streaming: String,
    pub status: String,
    pub model: String,
    pub cwd: PathBuf,
    pub session_id: String,
    pub selected_change: usize,
    pub diff_scroll: u16,
    pub chat_scroll: u16,
    pub help_scroll: usize,
    /// Scrolling offset of the log column; 0 with `follow_log` set.
    pub log_scroll: u16,
    /// Auto-scroll the log column to the newest entry.
    pub follow_log: bool,
    pub sidebar_visible: bool,
    /// Prompts already sent this session, recalled with Up/Down.
    pub prompt_history: Vec<String>,
    /// Index into `prompt_history`; `len()` means the live buffer.
    pub prompt_cursor: usize,
    pub prompt_draft: String,
    pub messages_sent: usize,
    pub show_timestamps: bool,
}

impl App {
    pub fn new(cwd: PathBuf, model: String) -> Self {
        Self::with_state(cwd, model, ())
    }
}

impl<S: Presentation> App<S> {
    pub(super) fn plain_console(&self) -> bool {
        self.command_mode || self.state.plain_console()
    }

    pub(super) fn message_count(&self) -> usize {
        self.state.message_count(self.prompt_history.len())
    }

    pub fn with_state(cwd: PathBuf, model: String, state: S) -> Self {
        let input = String::new();
        Self {
            state,
            targets: Vec::new(),
            command_mode: false,
            background: Default::default(),
            theme: None,
            input,
            cursor: 0,
            lines: vec![],
            tools: vec![],
            view: View::Chat,
            modal: Modal::None,
            busy: false,
            streaming: String::new(),
            status: "ready · Ctrl+N new · Ctrl+Q quit".into(),
            model,
            cwd,
            session_id: crate::platform::id(),
            selected_change: 0,
            diff_scroll: 0,
            chat_scroll: 0,
            help_scroll: 0,
            log_scroll: 0,
            follow_log: true,
            sidebar_visible: true,
            prompt_history: vec![],
            prompt_cursor: 0,
            prompt_draft: String::new(),
            messages_sent: 0,
            show_timestamps: true,
        }
    }

    pub fn input_text(&self) -> String {
        self.input.clone()
    }

    pub fn input_empty(&self) -> bool {
        self.input.trim().is_empty()
    }

    pub fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
    }

    /// Delete the char before the caret. `cursor` is always on a char
    /// boundary, so the byte before it is the *last byte* of a multibyte
    /// char (e.g. the last byte of 'é' or '→') and must be walked back over.
    pub fn delete_input_char(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let mut i = self.cursor - 1;
        while i > 0 && !self.input.is_char_boundary(i) {
            i -= 1;
        }
        self.input.remove(i);
        self.cursor = i;
    }

    /// Character-wise editor. Keeps the buffer a valid UTF-8 string.
    pub fn input_key(&mut self, key: KeyEvent) {
        let len = self.input.len();
        if self.cursor > len {
            self.cursor = len;
        }
        match key.code {
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                {
                    self.input.insert(self.cursor, c);
                    self.cursor += c.len_utf8();
                }
            }
            KeyCode::Backspace => self.delete_input_char(),
            KeyCode::Delete => {
                if self.cursor < len {
                    self.input.remove(self.cursor);
                }
            }
            KeyCode::Left => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    while self.cursor > 0 && !self.input.is_char_boundary(self.cursor) {
                        self.cursor -= 1;
                    }
                }
            }
            KeyCode::Right => {
                if self.cursor < len {
                    self.cursor += 1;
                    while self.cursor < len && !self.input.is_char_boundary(self.cursor) {
                        self.cursor += 1;
                    }
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => {}
        }
    }

    /// Width of the left column; 0 hides it entirely.
    pub fn sidebar_width(&self) -> u16 {
        if self.sidebar_visible {
            46
        } else {
            0
        }
    }

    pub fn push(&mut self, kind: LineKind, text: impl Into<String>) {
        let text = text.into();
        self.lines.push(Line { kind, text });
        if self.lines.len() > 4000 {
            self.lines.drain(0..1000);
        }
    }

    pub fn push_reply(&mut self, text: &str) {
        self.chat_scroll = 0;
        for line in text.lines() {
            self.push(
                LineKind::System,
                line.chars()
                    .filter(|c| !c.is_control() || *c == '\t')
                    .collect::<String>(),
            );
        }
    }

    /// Returns a submit request when the user pressed Enter with a non-empty buffer.
    pub fn handle_key(&mut self, key: KeyEvent) -> KeyOutcome {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
            return KeyOutcome::Quit;
        }
        if let KeyCode::Click(x, y) = key.code {
            return self.click(x, y);
        }
        match &mut self.modal {
            Modal::Device { flow, input } => {
                if let Some(message) = input.handle(flow.as_mut(), key) {
                    self.modal = Modal::None;
                    self.push_reply(message);
                }
                return KeyOutcome::None;
            }
            Modal::Confirm { .. } => {
                use crate::permissions::Verdict;
                return match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => KeyOutcome::Verdict(Verdict::Yes),
                    KeyCode::Char('a') | KeyCode::Char('A') => {
                        KeyOutcome::Verdict(Verdict::YesAlways)
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                        KeyOutcome::Verdict(Verdict::No)
                    }
                    KeyCode::Up => {
                        self.scroll_diff(-1);
                        KeyOutcome::None
                    }
                    KeyCode::Down => {
                        self.scroll_diff(1);
                        KeyOutcome::None
                    }
                    KeyCode::PageUp => {
                        self.scroll_diff(-20);
                        KeyOutcome::None
                    }
                    KeyCode::PageDown => {
                        self.scroll_diff(20);
                        KeyOutcome::None
                    }
                    _ => KeyOutcome::None,
                };
            }
            Modal::YesNo { .. } => {
                return match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                        KeyOutcome::YesNoModal(true)
                    }
                    _ => KeyOutcome::YesNoModal(false),
                };
            }
            Modal::Prompt { value, .. } => {
                return match key.code {
                    KeyCode::Esc => {
                        self.modal = Modal::None;
                        KeyOutcome::None
                    }
                    KeyCode::Enter => KeyOutcome::PromptSubmit(std::mem::take(value)),
                    KeyCode::Backspace => {
                        value.pop();
                        KeyOutcome::None
                    }
                    KeyCode::Char(c) => {
                        value.push(c);
                        KeyOutcome::None
                    }
                    _ => KeyOutcome::None,
                };
            }
            Modal::Picker {
                items,
                cursor,
                filter,
            } => {
                return match key.code {
                    KeyCode::Esc => KeyOutcome::PickerCancel,
                    KeyCode::Enter => super::dialogs::picker_items(items, filter)
                        .nth(*cursor)
                        .map_or(KeyOutcome::None, |(index, _)| KeyOutcome::PickerPick(index)),
                    KeyCode::Up => {
                        *cursor = cursor.saturating_sub(1);
                        KeyOutcome::None
                    }
                    KeyCode::Down => {
                        *cursor = (*cursor + 1).min(super::dialogs::picker_items(items, filter).count().saturating_sub(1));
                        KeyOutcome::None
                    }
                    KeyCode::Backspace => {
                        filter.pop();
                        *cursor = 0;
                        KeyOutcome::None
                    }
                    KeyCode::Char(c) => {
                        filter.push(c);
                        *cursor = 0;
                        KeyOutcome::None
                    }
                    _ => KeyOutcome::None,
                };
            }
            Modal::None => {}
        }

        // Panel control stays live while the agent is working, so you can
        // follow the log stream as the IA runs.
        match key.code {
            KeyCode::PageUp | KeyCode::Up if self.view == View::Help => {
                self.help_scroll =
                    self.help_scroll
                        .saturating_sub(if key.code == KeyCode::Up { 1 } else { 8 });
                return KeyOutcome::None;
            }
            KeyCode::PageDown | KeyCode::Down if self.view == View::Help => {
                self.help_scroll = self
                    .help_scroll
                    .saturating_add(if key.code == KeyCode::Down { 1 } else { 8 });
                return KeyOutcome::None;
            }
            KeyCode::PageUp if self.view == View::Chat => {
                self.chat_scroll = self
                    .chat_scroll
                    .saturating_add(8)
                    .min(self.lines.len().saturating_sub(1) as u16);
                return KeyOutcome::None;
            }
            KeyCode::PageDown if self.view == View::Chat => {
                self.chat_scroll = self.chat_scroll.saturating_sub(8);
                return KeyOutcome::None;
            }
            KeyCode::F(7) => return KeyOutcome::CycleLogLevel,
            KeyCode::F(9) => {
                self.sidebar_visible = !self.sidebar_visible;
                return KeyOutcome::None;
            }
            KeyCode::F(5) => {
                self.follow_log = !self.follow_log;
                if self.follow_log {
                    self.log_scroll = 0;
                }
                return KeyOutcome::None;
            }
            KeyCode::F(8) => {
                self.log_scroll = self.log_scroll.saturating_sub(10);
                self.follow_log = false;
                return KeyOutcome::None;
            }
            KeyCode::F(6) => {
                self.log_scroll = self.log_scroll.saturating_add(10);
                self.follow_log = false;
                return KeyOutcome::None;
            }
            _ => {}
        }

        if self.busy {
            return KeyOutcome::None;
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('n') if ctrl && self.state.standard_commands() => {
                KeyOutcome::Submit("/new".into())
            }
            KeyCode::Char('c') if ctrl => {
                self.clear_input();
                KeyOutcome::None
            }
            KeyCode::Char('d') if ctrl => {
                if !self.input_empty() {
                    self.delete_input_char();
                }
                KeyOutcome::None
            }
            KeyCode::Esc if self.view != View::Chat => {
                self.view = View::Chat;
                KeyOutcome::None
            }
            KeyCode::Tab => {
                self.view = next_view(&self.view);
                KeyOutcome::None
            }
            KeyCode::Char('?') if self.input_empty() => {
                self.view = View::Help;
                KeyOutcome::None
            }
            _ => {
                if self.view != View::Chat {
                    return KeyOutcome::None;
                }
                match key.code {
                    KeyCode::Enter if !key.modifiers.contains(KeyModifiers::ALT) => {
                        let text = self.input_text().trim().to_string();
                        if text.is_empty() {
                            KeyOutcome::None
                        } else {
                            self.record_prompt(&text);
                            self.clear_input();
                            if let Some(reply) = self.theme_command(&text) {
                                self.push(LineKind::System, reply);
                                KeyOutcome::None
                            } else {
                                KeyOutcome::Submit(text)
                            }
                        }
                    }
                    // The prompt is a single line, so Up/Down have no other
                    // job than walking the history. Down is a no-op once we
                    // are back on the live buffer.
                    KeyCode::Up => {
                        self.recall(-1);
                        KeyOutcome::None
                    }
                    KeyCode::Down => {
                        self.recall(1);
                        KeyOutcome::None
                    }
                    _ => {
                        self.input_key(key);
                        KeyOutcome::None
                    }
                }
            }
        }
    }

    /// Walk the prompt history with Up/Down. `prompt_cursor == len` is the
    /// live buffer, so stepping past the newest entry restores what the user
    /// had typed.
    fn recall(&mut self, dir: i32) {
        if self.prompt_history.is_empty() {
            return;
        }
        match dir {
            -1 => {
                if self.prompt_cursor == 0 {
                    return;
                }
                if self.prompt_cursor == self.prompt_history.len() {
                    self.prompt_draft = self.input.clone();
                }
                self.prompt_cursor -= 1;
            }
            _ => {
                if self.prompt_cursor >= self.prompt_history.len() {
                    return;
                }
                self.prompt_cursor += 1;
            }
        }
        if self.prompt_cursor == self.prompt_history.len() {
            self.input = std::mem::take(&mut self.prompt_draft);
        } else {
            self.input = self.prompt_history[self.prompt_cursor].clone();
        }
        self.cursor = self.input.len();
    }

    /// Remember a submitted prompt. Consecutive duplicates collapse.
    pub fn record_prompt(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self
            .prompt_history
            .last()
            .map(|s| s == text)
            .unwrap_or(false)
        {
            self.prompt_cursor = self.prompt_history.len();
            self.prompt_draft.clear();
            return;
        }
        self.prompt_history.push(text.to_string());
        self.prompt_draft.clear();
        self.prompt_cursor = self.prompt_history.len();
    }

    pub fn scroll_diff(&mut self, delta: i32) {
        if delta < 0 {
            self.diff_scroll = self.diff_scroll.saturating_sub(delta.unsigned_abs() as u16);
        } else {
            self.diff_scroll = self.diff_scroll.saturating_add(delta as u16);
        }
    }

    pub fn flush_stream(&mut self) {
        if !self.streaming.trim().is_empty() {
            let text = std::mem::take(&mut self.streaming);
            for para in text.split("\n\n") {
                if para.trim().is_empty() {
                    continue;
                }
                self.push(LineKind::Assistant, para.trim());
            }
        }
    }


}

pub enum KeyOutcome {
    None,
    Submit(String),
    CycleLogLevel,

    Verdict(crate::permissions::Verdict),
    YesNoModal(bool),
    PromptSubmit(String),
    PickerPick(usize),
    PickerCancel,
    Quit,
}

fn next_view(v: &View) -> View {
    match v {
        View::Chat => View::Changes,
        View::Changes => View::Params,
        View::Params => View::Sessions,
        View::Sessions => View::Help,
        View::Help => View::Chat,
    }
}
