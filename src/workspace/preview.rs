use omnifile::desktop::json::document;
use std::path::PathBuf;

use crate::patch::diff;

/// A mutation computed but not yet written to disk.
#[derive(Debug, Clone)]
pub struct PendingChange {
    pub path: PathBuf,
    pub display: String,
    pub tool: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Non-fatal note, e.g. "old was not found verbatim".
    pub problem: Option<String>,
}

impl PendingChange {
    pub fn hunks(&self) -> Vec<crate::patch::Hunk> {
        diff(
            self.before.as_deref().unwrap_or(""),
            self.after.as_deref().unwrap_or(""),
        )
    }

    pub fn is_valid(&self) -> bool {
        self.problem.is_none()
    }
}

/// Dry-run a mutating tool so the diff can be shown before anything is written.
pub fn preview_mutation(
    name: &str,
    args: &document::Value<impl core::alloc::GlobalAlloc>,
    cwd: &std::path::Path,
) -> Option<PendingChange> {
    let path = args.get("path")?.as_str()?.to_string();
    let abs = if std::path::Path::new(&path).is_absolute() {
        PathBuf::from(&path)
    } else {
        cwd.join(&path)
    };
    let display = abs
        .strip_prefix(cwd)
        .unwrap_or(&abs)
        .to_string_lossy()
        .replace('\\', "/");
    let before = std::fs::read_to_string(&abs).ok();

    match name {
        "write" => {
            let content = args
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some(PendingChange {
                path: abs,
                display,
                tool: name.into(),
                before,
                after: Some(content),
                problem: None,
            })
        }
        "edit" => {
            let old = args
                .get("old")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let new = args
                .get("new")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let Some(current) = before.clone() else {
                return Some(PendingChange {
                    path: abs,
                    display,
                    tool: name.into(),
                    before: None,
                    after: Some(new),
                    problem: Some(format!(
                        "`{path}` does not exist. Use `write` to create it."
                    )),
                });
            };
            if old.is_empty() {
                return Some(PendingChange {
                    path: abs,
                    display,
                    tool: name.into(),
                    before,
                    after: None,
                    problem: Some("`old` is empty. Use `write` to create a file.".into()),
                });
            }
            let count = current.matches(&old).count();
            let problem = match count {
                0 => Some(format!("`old` was not found verbatim in `{path}`. Read the file and copy the exact text, including indentation.")),
                1 => None,
                n => Some(format!("`old` occurs {n} times in `{path}`. Add enough context to make it unique.")),
            };
            let after = if count == 1 {
                Some(current.replacen(&old, &new, 1))
            } else {
                None
            };
            Some(PendingChange {
                path: abs,
                display,
                tool: name.into(),
                before,
                after,
                problem,
            })
        }
        _ => None,
    }
}
