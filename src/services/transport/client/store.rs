use crate::runtime::platform::{Context, Result};
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) struct Store {
    pub home: PathBuf,
    pub base: PathBuf,
}
pub(crate) fn mkdir(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Err(std::io::Error::other(format!("Link rejected · {}", path.display())).into());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    Ok(())
}
pub(crate) fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    let mut tmp =
        crate::runtime::platform::TemporaryFile::new_in(path.parent().context("Directory missing")?)?;
    tmp.write_all(bytes.as_ref())?;
    tmp.persist(path)?;
    Ok(())
}
pub(crate) fn output(cmd: &mut Command) -> Result<String> {
    let out = cmd
        .output()
        .with_context(|| format!("Could not start {:?}", cmd.get_program()))?;
    if !(out.status.success()) {
        return Err(std::io::Error::other(format!(
            "{:?} : {} {}",
            cmd.get_program(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ))
        .into());
    }
    Ok(String::from_utf8(out.stdout)?.trim_end().to_owned())
}
pub(crate) fn check_alias(name: &str) -> Result<()> {
    if !((1..=63).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    {
        return Err(std::io::Error::other("Invalid alias").into());
    }
    Ok(())
}
impl Store {
    pub fn new(home: PathBuf) -> Self {
        Self {
            base: home.join(".local/share/clivaris/devices"),
            home,
        }
    }
    pub fn lock(&self) -> Result<File> {
        mkdir(&self.base)?;
        let f = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.base.join("lock"))?;
        f.try_lock()
            .context("Clivaris is already using the device registry")?;
        Ok(f)
    }
    pub fn key(&self) -> PathBuf {
        self.base.join("identity")
    }
    pub fn folder(&self, name: &str) -> Result<PathBuf> {
        check_alias(name)?;
        let path = self.base.join("peers").join(name);
        if path.is_symlink() {
            return Err(std::io::Error::other("Symlink profile rejected").into());
        }
        Ok(path)
    }
    pub fn names(&self) -> Result<Vec<String>> {
        let dir = self.base.join("peers");
        let mut names = vec![];
        if dir.try_exists()? {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() && entry.path().join("peer.json").is_file() {
                    let name = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| std::io::Error::other("Invalid alias"))?;
                    check_alias(&name)?;
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }
    pub fn selected(&self, name: Option<&str>) -> Result<String> {
        let name = match name {
            Some(n) => n.to_string(),
            None => fs::read_to_string(self.base.join("active"))
                .context("Specify a device or use connect")?,
        };
        if !(self.folder(&name)?.join("peer.json").is_file()) {
            return Err(std::io::Error::other("Device not paired").into());
        }
        Ok(name)
    }
}

impl Store {
    pub fn rename(&self, old: &str, new: &str) -> Result<()> {
        self.selected(Some(old))?;
        let from = self.folder(old)?;
        let to = self.folder(new)?;
        if to.try_exists()? {
            return Err(std::io::Error::other("Alias already in use").into());
        }
        if crate::services::transport::client::ssh::mounted(&from.join("files"))? {
            return Err(std::io::Error::other("Disconnect this device before renaming it").into());
        }
        let copies = self.home.join("Clivaris");
        let src = copies.join(old);
        let dst = copies.join(new);
        if !(!copies.is_symlink() && !src.is_symlink() && !dst.is_symlink() && !dst.try_exists()?) {
            return Err(
                std::io::Error::other("Local destination already exists or is a symlink").into(),
            );
        }
        let active = self.base.join("active");
        let selected = active.try_exists()? && fs::read_to_string(&active)? == old;
        let move_files = src.try_exists()?;
        if move_files {
            fs::rename(&src, &dst)?;
        }
        if let Err(e) = fs::rename(&from, &to) {
            if move_files {
                fs::rename(&dst, &src)?;
            }
            return Err(e.into());
        }
        if selected {
            if let Err(e) = write(&active, new) {
                fs::rename(&to, &from)?;
                if move_files {
                    fs::rename(&dst, &src)?;
                }
                return Err(e);
            }
        }
        println!("{old} → {new}");
        Ok(())
    }
    pub fn record_transfer(&self, name: &str, cmd: &str, path: &Path, ok: bool) -> Result<()> {
        let file = self.folder(name)?.join("transfers.jsonl");
        let mut rows = if file.try_exists()? {
            fs::read_to_string(&file)?
        } else {
            String::new()
        };
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        rows.push_str(&format!(
            "[{time},{},{},{ok}]\n",
            omnifile::desktop::json::document::Encode::encode(cmd, std::alloc::System)?,
            omnifile::desktop::json::document::Encode::encode(
                path.to_string_lossy().as_ref(),
                std::alloc::System
            )?
        ));
        let offset = rows.lines().count().saturating_sub(100);
        write(
            &file,
            rows.lines()
                .skip(offset)
                .map(|s| format!("{s}\n"))
                .collect::<String>(),
        )
    }
}
