use super::{arg_str, ToolContext, ToolResult, Value};
use std::path::Path;
pub(super) fn read(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let path = match arg_str(args, "path") {
        Some(p) => p,
        None => return ToolResult::err("read · missing path", "read requires a `path` argument."),
    };
    let abs = ctx.patches.absolute(Path::new(&path));
    match std::fs::read_to_string(&abs) {
        Ok(text) => {
            let lines: Vec<&str> = text.lines().collect();
            let total = lines.len();
            let offset = args
                .get("offset")
                .and_then(|v| v.as_u64())
                .unwrap_or(1)
                .max(1) as usize;
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(2000) as usize;
            let start = (offset - 1).min(total);
            let end = (start + limit).min(total);
            let numbered: String = lines[start..end]
                .iter()
                .enumerate()
                .map(|(i, l)| format!("{:>5}\t{}", start + i + 1, l))
                .collect::<Vec<_>>()
                .join("\n");
            ToolResult::ok(
                format!("read {} ({} lines)", ctx.patches.relative(&abs), total),
                format!(
                    "{numbered}\n\n[{} lines, offset {}, showing {}-{}]",
                    total,
                    offset,
                    start + 1,
                    end
                ),
            )
        }
        Err(e) => ToolResult::err(
            format!("Failed to read {path}"),
            format!("Cannot read `{path}`: {e}"),
        ),
    }
}

pub(super) fn list(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let path = arg_str(args, "path").unwrap_or_else(|| ".".into());
    let abs = ctx.patches.absolute(Path::new(&path));
    let entries = match std::fs::read_dir(&abs) {
        Ok(e) => e,
        Err(err) => {
            return ToolResult::err(
                format!("Failed to list {path}"),
                format!("Cannot list `{path}`: {err}"),
            )
        }
    };
    let mut rows: Vec<(String, String, String)> = vec![];
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            "target" | "node_modules" | ".git" | "dist" | "__pycache__"
        ) {
            continue;
        }
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => rows.push((name, "dir".into(), String::new())),
            Ok(ft) if ft.is_symlink() => rows.push((name, "link".into(), String::new())),
            Ok(_) => {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                rows.push((name, "file".into(), format!("{size} B")));
            }
            Err(_) => {}
        }
    }
    rows.sort_by(|a, b| (a.1 != "dir", &a.0).cmp(&(b.1 != "dir", &b.0)));
    let out = rows
        .iter()
        .map(|(n, t, s)| format!("{t:5} {n} {s}").trim_end().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    ToolResult::ok(format!("{} entries in {}", rows.len(), path), out)
}

pub(super) fn write(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let path = match arg_str(args, "path") {
        Some(p) => p,
        None => {
            return ToolResult::err(
                "write · missing path",
                "write requires `path` and `content`.",
            )
        }
    };
    let content = arg_str(args, "content").unwrap_or_default();
    let abs = ctx.patches.absolute(Path::new(&path));
    let existed = abs.exists();
    match ctx.patches.apply(Path::new(&path), "write", Some(content)) {
        Ok(p) => {
            let d = crate::patch::diff(
                p.before.as_deref().unwrap_or(""),
                p.after.as_deref().unwrap_or(""),
            );
            let (adds, rems) = count_changes(&d);
            ToolResult {
                summary: format!(
                    "{} {} (+{adds}/-{rems})",
                    p.kind().label(),
                    ctx.patches.relative(&abs)
                ),
                output: format!(
                    "{} `{}` ({} lines added, {} removed). A reversible patch has been saved.",
                    if existed { "Overwritten" } else { "Created" },
                    ctx.patches.relative(&abs),
                    adds,
                    rems
                ),
                is_error: false,
                touched: vec![abs],
            }
        }
        Err(e) => ToolResult::err(
            format!("Failed to write {path}"),
            format!("Cannot write `{path}`: {e}"),
        ),
    }
}

pub(super) fn edit(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let path = match arg_str(args, "path") {
        Some(p) => p,
        None => {
            return ToolResult::err(
                "edit · missing path",
                "edit requires `path`, `old` and `new`.",
            )
        }
    };
    let old = arg_str(args, "old").unwrap_or_default();
    let new = arg_str(args, "new").unwrap_or_default();
    if old.is_empty() {
        return ToolResult::err(
            "edit · empty old value",
            "`old` must not be empty. Use `write` to create a file.",
        );
    }
    let abs = ctx.patches.absolute(Path::new(&path));
    let current = match std::fs::read_to_string(&abs) {
        Ok(c) => c,
        Err(e) => {
            return ToolResult::err(
                format!("Failed to edit {path}"),
                format!("Cannot read `{path}`: {e}. Use `write` to create it."),
            )
        }
    };
    let count = current.matches(&old).count();
    if count == 0 {
        return ToolResult::err(format!("Pattern not found in {path}"), format!("`old` was not found verbatim in `{path}`. Read the file again and copy the exact text (including indentation)."));
    }
    if count > 1 {
        return ToolResult::err(format!("Ambiguous pattern in {path}"), format!("`old` appears {count} times in `{path}`. Include more surrounding context to make it unique."));
    }
    let updated = current.replacen(&old, &new, 1);
    match ctx.patches.apply(Path::new(&path), "edit", Some(updated)) {
        Ok(p) => {
            let d = crate::patch::diff(
                p.before.as_deref().unwrap_or(""),
                p.after.as_deref().unwrap_or(""),
            );
            let (adds, rems) = count_changes(&d);
            ToolResult {
                summary: format!(
                    "{} {} (+{adds}/-{rems})",
                    p.kind().label(),
                    ctx.patches.relative(&abs)
                ),
                output: format!(
                    "Edited {} ({} added, {} removed). Reversible patch saved.",
                    ctx.patches.relative(&abs),
                    adds,
                    rems
                ),
                is_error: false,
                touched: vec![abs],
            }
        }
        Err(e) => ToolResult::err(
            format!("Failed to edit {path}"),
            format!("Cannot write `{path}`: {e}"),
        ),
    }
}

fn count_changes(hunks: &[crate::patch::Hunk]) -> (usize, usize) {
    let mut adds = 0;
    let mut rems = 0;
    for h in hunks {
        for l in &h.lines {
            match l.style() {
                crate::patch::DiffStyle::Add => adds += 1,
                crate::patch::DiffStyle::Remove => rems += 1,
                _ => {}
            }
        }
    }
    (adds, rems)
}
