use clivaris::services::ai::session::Message;
use super::{
    agent::{AgentEvent, Verdict},
    // Session data is provided by Clivaris core.
};
use crate::ui::app::{App, LineKind, Modal, Presentation, ToolEntry};

#[derive(Default)]
pub struct State {
    pub history: Vec<Message<std::alloc::System>>,
}

impl Presentation for State {
    fn standard_commands(&self) -> bool {
        true
    }
    fn commands(&self) -> &'static [(&'static str, &'static str)] {
        crate::commands::ai::COMMANDS
    }
    fn message_count(&self, _: usize) -> usize {
        self.history.len()
    }
    fn plain_console(&self) -> bool {
        false
    }
    fn busy_title(&self) -> &'static str {
        " ⏳ AI working · Ctrl+W to cancel "
    }
}

// Preserve app.history access for callers using the original AI application.
impl std::ops::Deref for App<State> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}
impl std::ops::DerefMut for App<State> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl App<State> {
    pub fn apply_agent_event(&mut self, ev: AgentEvent) -> Option<Verdict> {
        match ev {
            AgentEvent::Progress(message) => self.status = message,
            AgentEvent::Delta(d) => {
                self.streaming.push_str(&d);
                self.status = "generating…".into();
            }
            AgentEvent::ToolStarted { name, summary } => {
                self.flush_stream();
                self.tools.push(ToolEntry {
                    name: name.clone(),
                    summary,
                    ok: true,
                });
                self.status = format!("tool · {name}");
            }
            AgentEvent::ToolFinished { name, summary } => {
                if let Some(last) = self.tools.iter_mut().rev().find(|t| t.name == name) {
                    last.summary = summary;
                }
            }
            AgentEvent::ToolFailed { name, reason } => {
                if let Some(last) = self.tools.iter_mut().rev().find(|t| t.name == name) {
                    last.ok = false;
                }
                self.push(LineKind::ToolErr, format!("✗ {name}: {reason}"));
            }
            AgentEvent::ToolDenied { name, reason } => {
                if let Some(last) = self.tools.iter_mut().rev().find(|t| t.name == name) {
                    last.ok = false;
                }
                self.push(LineKind::ToolDenied, format!("⨯ {name} denied · {reason}"));
            }
            AgentEvent::ApprovalNeeded {
                call,
                target,
                reason,
            } => {
                self.flush_stream();
                self.status = "waiting for confirmation".into();
                self.modal = Modal::Confirm {
                    title: format!("allow {}", call.name),
                    reason: format!("The AI wants to use `{}`. {reason}", call.name),
                    target,
                    hunks: vec![],
                    pending: None,
                };
            }
            AgentEvent::DiffPreview {
                call,
                pending,
                hunks,
                max_lines,
            } => {
                self.flush_stream();
                let target = pending.display.clone();
                self.status = "waiting for diff approval".into();
                self.modal = Modal::Confirm {
                    title: format!("apply {}", call.name),
                    reason: format!(
                        "`{}` → {} (+{} / -{})",
                        target,
                        pending.tool,
                        count_style(&hunks, true),
                        count_style(&hunks, false)
                    ),
                    target,
                    hunks: hunks.into_iter().take(8).collect(),
                    pending: Some(pending),
                };
                self.diff_scroll = 0;
                let _ = max_lines;
            }
            AgentEvent::FilesChanged { paths } => {
                for p in paths {
                    self.push(
                        LineKind::System,
                        format!("\u{1f7e1} modified file · {}", p.display()),
                    );
                }
            }
            AgentEvent::Error(e) => {
                self.flush_stream();
                self.push(LineKind::ToolErr, format!("Error · {e}"));
            }
            AgentEvent::Finished => {
                self.flush_stream();
                self.busy = false;
                self.status = format!("ready · {} tools · Ctrl+N new", self.tools.len());
            }
        }
        None
    }
}

fn count_style(hunks: &[crate::patch::Hunk], add: bool) -> usize {
    let target = if add {
        crate::patch::DiffStyle::Add
    } else {
        crate::patch::DiffStyle::Remove
    };
    hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == target)
        .count()
}
