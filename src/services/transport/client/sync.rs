use super::store::{mkdir, write, Store};
use crate::runtime::platform::hex;
use crate::runtime::platform::{Context, Result};
use omnifile::desktop::json::document;
use primaris::scratch::Sha256;
use std::io::Read;
use std::{
    collections::BTreeMap,
    fs::{self, File, Permissions},
    io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

fn skip(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".ssh" | ".env" | ".aws" | "node_modules" | "target" | "__pycache__" | ".venv"
    ) || name.starts_with(".env.")
        || name.starts_with(".clivaris-tmp-")
        || name.ends_with(".pem")
        || name.ends_with(".key")
}
pub(super) fn safe_path(root: &Path, value: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for c in Path::new(value.trim_start_matches('/')).components() {
        if c == Component::CurDir {
            continue;
        }
        if !(matches!(c, Component::Normal(_))) {
            return Err(std::io::Error::other("Relative path not allowed").into());
        }
        path.push(c);
        if path.is_symlink() {
            return Err(std::io::Error::other("Symlink rejected").into());
        }
    }
    if !(path.is_dir()) {
        return Err(std::io::Error::other("Directory unavailable").into());
    }
    Ok(path)
}
fn digest(path: &Path) -> Result<Option<String>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !(meta.is_file()) {
        return Err(std::io::Error::other(format!("Unsupported type · {}", path.display())).into());
    }
    let mut hash = Sha256::new();
    let mut file = File::open(path)?;
    let mut bytes = [0u8; 65536];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        hash.update(&bytes[..n]);
    }
    Ok(Some(hex(&hash.finish())))
}
struct Transfer<'a> {
    root: &'a Path,
    dest: &'a Path,
    store: &'a Store,
    history: BTreeMap<String, String>,
    preview: bool,
    count: usize,
    conflicts: usize,
}
impl Transfer<'_> {
    fn walk(&mut self, dir: &Path) -> Result<()> {
        let dev = fs::metadata(dir)?.dev();
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            let kind = item.file_type()?;
            if skip(&item.file_name().to_string_lossy())
                || path.ends_with(".local/share/clivaris")
                || path == self.store.base
                || path == self.store.home.join("Clivaris")
            {
                continue;
            }
            if kind.is_symlink() {
                println!("Skipped link · {}", path.display());
            } else if kind.is_dir() && item.metadata()?.dev() == dev {
                self.walk(&path)?;
            } else if kind.is_file() {
                self.copy(&path)?;
            }
        }
        Ok(())
    }
    fn copy(&mut self, path: &Path) -> Result<()> {
        let rel = path.strip_prefix(self.root)?;
        let key = rel.to_str().context("File name is not UTF-8")?;
        let dest = self.dest.join(rel);
        let parent = dest.parent().unwrap();
        if parent.ancestors().any(Path::is_symlink) {
            return Err(
                std::io::Error::other(format!("Symlink directory rejected · {key}")).into(),
            );
        }
        let a = digest(path)?.context("Source disappeared")?;
        let b = digest(&dest)?;
        if Some(&a) != b.as_ref() {
            if b.as_ref() != self.history.get(key) {
                println!("Conflict, destination preserved · {key}");
                self.conflicts += 1;
                return Ok(());
            }
            println!(
                "{} : {key}",
                if self.preview { "Planned" } else { "Copied" }
            );
            self.count += 1;
            if self.preview {
                return Ok(());
            }
            mkdir(parent)?;
            let source = File::open(path)?;
            let executable = source.metadata()?.permissions().mode() & 0o111 != 0;
            replace(source, &dest, &a, b.as_deref(), executable)?;
        }
        self.history.insert(key.to_owned(), a);
        Ok(())
    }
}
// Stage beside the destination so commit is a single rename on the same filesystem.
pub(super) fn replace(
    mut source: impl io::Read,
    dest: &Path,
    expected: &str,
    previous: Option<&str>,
    executable: bool,
) -> Result<()> {
    let mut stage = crate::runtime::platform::TemporaryFile::new_in(
        dest.parent()
            .context("Destination has no parent directory")?,
    )?;
    io::copy(&mut source, stage.as_file_mut())?;
    if !(digest(stage.path())?.as_deref() == Some(expected) && digest(dest)?.as_deref() == previous)
    {
        return Err(
            std::io::Error::other(format!("Concurrent change · {}", dest.display())).into(),
        );
    }
    if executable {
        stage
            .as_file()
            .set_permissions(Permissions::from_mode(0o700))?;
    }
    stage.persist(dest)?;
    Ok(())
}
pub(super) fn transfer(
    store: &Store,
    src: &Path,
    dest: &Path,
    state: &Path,
    preview: bool,
) -> Result<()> {
    if !(src.is_dir() && !src.is_symlink() && !dest.is_symlink()) {
        return Err(std::io::Error::other("Missing source or symlink rejected").into());
    }
    let history = if state.try_exists()? {
        {
            let history: primaris::scratch::map::Map<
                primaris::scratch::string::Utf8String<std::alloc::System>,
                primaris::scratch::string::Utf8String<std::alloc::System>,
                std::alloc::System,
            > = document::from_slice(&fs::read(state)?, std::alloc::System)?;
            history
                .into_entries()
                .into_iter()
                .map(|(key, value)| (key.as_str().to_owned(), value.as_str().to_owned()))
                .collect()
        }
    } else {
        BTreeMap::new()
    };
    let mut task = Transfer {
        root: src,
        dest,
        store,
        history,
        preview,
        count: 0,
        conflicts: 0,
    };
    task.walk(src)?;
    if !preview {
        let mut history = omnifile::desktop::json::document::Value::Null;
        use omnifile::desktop::json::document::Encode;
        for (key, value) in &task.history {
            history.try_insert(
                key,
                value.as_str().encode(std::alloc::System)?,
                std::alloc::System,
            )?;
        }
        if matches!(history, omnifile::desktop::json::document::Value::Null) {
            history = omnifile::desktop::json::document::Value::Object(
                primaris::scratch::map::Map::new(0, std::alloc::System),
            );
        }
        write(
            state,
            document::to_vec(&history, std::alloc::System)?.as_slice(),
        )?;
    }
    println!("{} file(s), {} conflict(s).", task.count, task.conflicts);
    if task.conflicts != 0 {
        return Err(
            std::io::Error::other("Compare conflicting versions before trying again.").into(),
        );
    }
    Ok(())
}
pub(super) fn sync(
    store: &Store,
    name: &str,
    remote: &Path,
    rel: &Path,
    pull: bool,
    preview: bool,
) -> Result<()> {
    if rel
        .components()
        .next()
        .is_none_or(|c| matches!(c.as_os_str().to_str(), Some("proc" | "sys" | "dev" | "run")))
    {
        return Err(std::io::Error::other("Select a data directory").into());
    }
    if !(!rel.iter().any(|part| skip(&part.to_string_lossy()))
        && !rel.ends_with(".local/share/clivaris"))
    {
        return Err(std::io::Error::other("Sensitive directory or excluded from transfers").into());
    }
    let id = store.profile(name)?.fingerprint();
    let local = store
        .home
        .join("Clivaris")
        .join(name)
        .join(&id[..12])
        .join(rel);
    if local.ancestors().any(Path::is_symlink) {
        return Err(std::io::Error::other("Local symlinks are not allowed").into());
    }
    let state = store.folder(name)?.join(id);
    mkdir(&state)?;
    let index = state.join(format!(
        "{}.json",
        hex(&Sha256::digest(rel.as_os_str().as_encoded_bytes()))
    ));
    println!("Local copy · {}", local.display());
    let (src, dest) = if pull {
        (remote, local.as_path())
    } else {
        (local.as_path(), remote)
    };
    transfer(store, src, dest, &index, preview)
}
