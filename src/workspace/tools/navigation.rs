use crate::{
    permissions::PermissionEngine,
    runtime::platform::{checked, read_text},
};
use std::{fs, io, path::PathBuf};
pub(crate) fn navigate(
    current: &mut PathBuf,
    name: &str,
    arg: &str,
    engine: &PermissionEngine<std::alloc::System>,
) -> io::Result<String> {
    if arg.is_empty() && !matches!(name, "ls" | "tree") {
        return Err(io::Error::other("Enter a path or name to search for"));
    }
    let cwd = current.canonicalize()?;
    let path = if name == "find" {
        cwd.clone()
    } else {
        cwd.join(arg).canonicalize()?
    };

    if name == "read" || (name == "open" && path.is_file()) {
        checked(engine, &cwd, &path, "read")?;
        return read_text(&path, 1024 * 1024);
    }
    checked(engine, &cwd, &path, "list")?;
    if !path.is_dir() {
        return Err(io::Error::other("Directory required"));
    }
    if matches!(name, "cd" | "open") {
        fs::read_dir(&path)?;
        *current = path.clone();
        return Ok(path.display().to_string());
    }
    let mut todo = vec![path.clone()];
    let mut out = vec![];
    let mut visited = 0;
    let needle = arg.to_lowercase();
    while let Some(dir) = todo.pop() {
        let mut children = vec![];
        for item in fs::read_dir(&dir)? {
            visited += 1;
            if visited > 10000 || out.len() >= 500 {
                out.push("… results truncated".into());
                return Ok(out.join("\n"));
            }
            let item = item?;
            let sub = item.path();
            let folder = item.file_type()?.is_dir();
            if checked(engine, &cwd, &sub, if folder { "list" } else { "read" }).is_err() {
                continue;
            }
            if folder && name != "ls" {
                children.push(sub.clone());
            }
            if name != "find"
                || item
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
            {
                out.push(format!(
                    "{}{}",
                    sub.strip_prefix(&path).unwrap_or(&sub).display(),
                    if folder { "/" } else { "" }
                ));
            }
        }
        todo.extend(children);
    }
    out.sort();
    if name == "tree" {
        for entry in &mut out {
            let short = entry.trim_end_matches('/');
            let depth = short.matches('/').count();
            *entry = format!(
                "{}├─ {}{}",
                "  ".repeat(depth),
                short.rsplit('/').next().unwrap_or(short),
                if entry.ends_with('/') { "/" } else { "" }
            );
        }
        out.insert(0, path.display().to_string());
    }
    Ok(if out.is_empty() {
        "No results".into()
    } else {
        out.join("\n")
    })
}
