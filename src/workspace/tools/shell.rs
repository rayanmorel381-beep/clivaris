use super::{arg_str, ToolResult, Value};
use std::path::Path;
pub(crate) fn bash(args: &Value<impl core::alloc::GlobalAlloc>, cwd: &Path) -> ToolResult {
    let command = match arg_str(args, "command") {
        Some(c) => c,
        None => {
            return ToolResult::err(
                "bash · missing command",
                "bash requires a `command` argument.",
            )
        }
    };
    let timeout = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(120);
    use std::os::unix::process::CommandExt;
    let child = std::process::Command::new("sh")
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .arg("-c")
        .arg(&command)
        .current_dir(cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();

    let child = match child {
        Ok(c) => c,
        Err(e) => return ToolResult::err("bash failed", format!("Could not run `{command}`: {e}")),
    };

    let group = child.id() as i32;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(tx.send(child.wait_with_output()));
    });
    let waited = rx.recv_timeout(std::time::Duration::from_secs(timeout.clamp(1, 3600)));
    let out = match waited {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return ToolResult::err("bash failed", format!("`{command}` failed: {e}")),
        Err(_) => {
            // A separate process group includes commands spawned by this shell.
            unsafe extern "C" {
                fn kill(pid: i32, signal: i32) -> i32;
            }
            // SAFETY: this PID came from the child started above in its own group.
            unsafe {
                kill(-group, 9);
            }
            drop(rx.recv_timeout(std::time::Duration::from_secs(1)));
            return ToolResult::err(
                "bash: timeout",
                format!("`{command}` exceeded {timeout}s and was killed."),
            );
        }
    };
    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(&out.stdout));
    if !out.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str("[stderr]\n");
        text.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    if text.is_empty() {
        text = "(no output)".into();
    }
    let code = out.status.code().unwrap_or(-1);
    ToolResult {
        summary: format!("$ {} -> {}", command.lines().next().unwrap_or(""), code),
        output: text,
        is_error: !out.status.success(),
        touched: vec![],
    }
}
