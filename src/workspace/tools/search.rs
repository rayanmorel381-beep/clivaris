use super::{arg_str, ToolContext, ToolResult, Value};
use std::path::Path;
pub(super) fn glob(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let pattern = match arg_str(args, "pattern") {
        Some(p) => p,
        None => {
            return ToolResult::err(
                "glob · missing pattern",
                "glob requires a `pattern` argument.",
            )
        }
    };
    let root = arg_str(args, "path").unwrap_or_else(|| ".".into());
    let abs_root = ctx.patches.absolute(Path::new(&root));
    let mut hits = vec![];
    walk(&abs_root, 0, &mut |p: &Path| {
        let rel = p
            .strip_prefix(&abs_root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        if crate::permissions::glob_match(&pattern, &rel, std::alloc::System).unwrap_or(false)
            || crate::permissions::glob_match(&pattern, &p.to_string_lossy(), std::alloc::System).unwrap_or(false)
        {
            hits.push(rel);
        }
        true
    });
    hits.sort();
    hits.truncate(500);
    if hits.is_empty() {
        return ToolResult::ok(
            format!("No results for {pattern}"),
            format!("No files match `{pattern}` under `{root}`."),
        );
    }
    ToolResult::ok(
        format!("{} result(s) for {}", hits.len(), pattern),
        hits.iter()
            .map(|h| format!("{root}/{h}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

pub(super) fn grep(args: &Value<impl core::alloc::GlobalAlloc>, ctx: &mut ToolContext<'_>) -> ToolResult {
    let pattern = match arg_str(args, "pattern") {
        Some(p) => p,
        None => {
            return ToolResult::err(
                "grep · missing pattern",
                "grep requires a `pattern` argument.",
            )
        }
    };
    let root = arg_str(args, "path").unwrap_or_else(|| ".".into());
    let filter = arg_str(args, "glob");
    let abs_root = ctx.patches.absolute(Path::new(&root));
    let mut hits = vec![];
    let needle = pattern.to_lowercase();
    walk(&abs_root, 0, &mut |p: &Path| {
        if let Some(g) = &filter {
            let fname = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !crate::permissions::glob_match(g, &fname, std::alloc::System).unwrap_or(false) {
                return true;
            }
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if matches!(name.as_str(), "target" | "node_modules" | ".git")
            || p.extension()
                .map(|e| e == "png" || e == "jpg" || e == "zip")
                .unwrap_or(false)
        {
            return true;
        }
        if let Ok(text) = std::fs::read_to_string(p) {
            let rel = p
                .strip_prefix(&abs_root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            for (i, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(&needle) && hits.len() < 300 {
                    hits.push(format!(
                        "{root}/{rel}:{}: {}",
                        i + 1,
                        line.trim().chars().take(200).collect::<String>()
                    ));
                }
            }
        }
        true
    });
    if hits.is_empty() {
        return ToolResult::ok(
            format!("no matches for {pattern}"),
            format!("No matches for `{pattern}` under `{root}`."),
        );
    }
    ToolResult::ok(
        format!("{} match(es) for {}", hits.len(), pattern),
        hits.join("\n"),
    )
}

const SKIP_DIRS: [&str; 8] = [
    "target",
    "node_modules",
    ".git",
    "dist",
    "build",
    ".venv",
    "__pycache__",
    ".next",
];

fn walk(dir: &Path, depth: usize, f: &mut impl FnMut(&Path) -> bool) {
    if depth > 24 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with('.') && name != "." {
                continue;
            }
            walk(&path, depth + 1, f);
        } else if !f(&path) {
            return;
        }
    }
}
