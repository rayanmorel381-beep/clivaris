mod navigation;
pub(crate) use navigation::navigate;
mod files;
mod search;
mod shell;
use files::{edit, list, read, write};
use search::{glob, grep};
pub(crate) use shell::bash;
use std::path::PathBuf;

use omnifile::desktop::json::document::Value;

use crate::patch::PatchStore;

pub struct ToolContext<'a> {
    pub patches: &'a mut PatchStore,
    pub cwd: PathBuf,
}

pub struct ToolResult {
    /// Text fed back to the model.
    pub output: String,
    /// Human-readable one-liner for the TUI.
    pub summary: String,
    pub is_error: bool,
    /// Patches created by this call (for the "changed files" view).
    pub touched: Vec<PathBuf>,
}

impl ToolResult {
    fn ok(summary: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            output: output.into(),
            is_error: false,
            touched: vec![],
        }
    }
    fn err(summary: impl Into<String>, output: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            output: output.into(),
            is_error: true,
            touched: vec![],
        }
    }
}

/// Signature used by the permission engine: (tool, path it acts on).
pub fn permission_target(name: &str, args: &Value<impl core::alloc::GlobalAlloc>) -> String {
    match name {
        "read" | "write" | "edit" => args
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        "bash" => args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        "glob" | "grep" => args
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or(".")
            .to_string(),
        "list" => args
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or(".")
            .to_string(),
        _ => String::new(),
    }
}

pub const TOOL_SPECS: &str = r#"Available tools (emit exactly one JSON object to call one):

{"tool":"read","args":{"path":"relative/or/absolute.rs","offset":1,"limit":200}}
  Read a file. offset/limit are optional line numbers (1-based).

{"tool":"list","args":{"path":"src"}}
  List directory entries. Returns name + type (+ size for files).

{"tool":"glob","args":{"pattern":"src/**/*.rs","path":"."}}
  Find files by glob pattern.

{"tool":"grep","args":{"pattern":"fn main","path":"src","glob":"*.rs"}}
  Search file contents. Returns file:line matches with context.

{"tool":"write","args":{"path":"notes.md","content":"full file content"}}
  Create a file or replace it entirely. Shown as a diff before confirming.

{"tool":"edit","args":{"path":"src/main.rs","old":"exact existing text","new":"replacement"}}
  Replace one exact occurrence of `old` with `new`. Fails if `old` is not
  found verbatim or is ambiguous. Prefer this over write.

{"tool":"bash","args":{"command":"cargo test","timeout_secs":120}}
  Run a shell command in the working directory. Requires confirmation.
"#;

pub fn execute(name: &str, args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    match name {
        "read" => read(args, ctx),
        "list" => list(args, ctx),
        "glob" => glob(args, ctx),
        "grep" => grep(args, ctx),
        "write" => write(args, ctx),
        "edit" => edit(args, ctx),
        "bash" => bash(args, &ctx.cwd),
        other => ToolResult::err(
            format!("Unknown tool · {other}"),
            format!(
                "No tool named `{other}`. Available: read, list, glob, grep, write, edit, bash."
            ),
        ),
    }
}

fn arg_str(args: &Value<impl core::alloc::GlobalAlloc>, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}
