use crate::session::ToolCall;

#[derive(Debug)]
pub enum AgentEvent {
    /// Streaming text from the model.
    Delta(String),
    Progress(String),
    ToolStarted {
        name: String,
        summary: String,
    },
    ToolFinished {
        name: String,
        summary: String,
    },
    ToolFailed {
        name: String,
        reason: String,
    },
    ToolDenied {
        name: String,
        reason: String,
    },
    ApprovalNeeded {
        call: ToolCall<std::alloc::System>,
        target: String,
        reason: String,
    },
    DiffPreview {
        call: ToolCall<std::alloc::System>,
        pending: crate::preview::PendingChange,
        hunks: Vec<crate::patch::Hunk>,
        max_lines: usize,
    },
    FilesChanged {
        paths: Vec<std::path::PathBuf>,
    },
    Error(String),
    Finished,
}
