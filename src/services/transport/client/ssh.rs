use super::tailscale;
use crate::runtime::platform::Result;
use crate::services::transport::client::{
    pairing::Card,
    store::{mkdir, output, write, Store},
};
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn mounted(path: &Path) -> Result<bool> {
    Ok(path.try_exists()?
        && Command::new("mountpoint")
            .arg("-q")
            .arg(path)
            .status()?
            .success())
}
pub(crate) fn options(store: &Store, card: &Card, folder: &Path) -> Result<Vec<String>> {
    let key = store.key();
    if !(key.is_file()) {
        return Err(
            std::io::Error::other("Create a card with invite and send it to the peer.").into(),
        );
    }
    let known = folder.join("known_hosts");
    let index = if card.port == 22 {
        card.ip.to_string()
    } else {
        format!("[{}]:{}", card.ip, card.port)
    };
    write(&known, format!("{index} {}\n", card.host))?;
    let mut opts = vec![
        "ServerAliveInterval=10",
        "ServerAliveCountMax=2",
        "ConnectTimeout=8",
        "BatchMode=yes",
        "IdentitiesOnly=yes",
        "IdentityAgent=none",
        "GlobalKnownHostsFile=/dev/null",
        "StrictHostKeyChecking=yes",
        "HostKeyAlgorithms=ssh-ed25519",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    opts.extend([
        format!("IdentityFile={}", key.display()),
        format!("UserKnownHostsFile={}", known.display()),
        format!("Port={}", card.port),
    ]);
    Ok(opts)
}
pub(crate) fn connect(store: &Store, name: &str, card: &Card) -> Result<PathBuf> {
    tailscale::verify(card, &tailscale::network()?)?;
    let folder = store.folder(name)?;
    let path = folder.join("files");
    let source = format!("{}:/", card.target());
    if path.is_symlink() {
        return Err(std::io::Error::other("Symlink mount point rejected").into());
    }
    if !mounted(&path)? {
        mkdir(&path)?;
        if fs::read_dir(&path)?.next().is_some() {
            return Err(std::io::Error::other("Mount directory is not empty").into());
        }
        let mut opts = options(store, card, &folder)?;
        if opts.iter().any(|s| s.contains(',')) {
            return Err(std::io::Error::other("SSHFS paths cannot contain commas").into());
        }
        opts.extend(
            [
                "reconnect",
                "nosuid",
                "nodev",
                "noexec",
                "transform_symlinks",
            ]
            .map(String::from),
        );
        let status = Command::new("sshfs")
            .arg(&source)
            .arg(&path)
            .args(["-F", "/dev/null", "-o"])
            .arg(opts.join(","))
            .status()?;
        if !(status.success()) {
            return Err(std::io::Error::other("SSHFS mount failed").into());
        }
    }
    if !(mounted(&path)?
        && output(
            Command::new("findmnt")
                .args(["-nro", "SOURCE", "-M"])
                .arg(&path),
        )? == source)
    {
        return Err(std::io::Error::other("Unexpected SSHFS mount").into());
    }
    write(&store.base.join("active"), name)?;
    Ok(path)
}
pub(crate) fn disconnect(store: &Store, name: &str) -> Result<()> {
    let path = store.folder(name)?.join("files");
    if mounted(&path)? {
        output(Command::new("fusermount3").arg("-u").arg(path))?;
    }
    let active = store.base.join("active");
    if active.try_exists()? && fs::read_to_string(&active)? == name {
        fs::remove_file(active)?;
    }
    Ok(())
}
pub(crate) fn shell(card: &Card, opts: &[String], admin: bool) -> Command {
    let mut cmd = Command::new("ssh");
    cmd.args(["-F", "/dev/null", "-t"]);
    for opt in opts {
        cmd.arg("-o").arg(opt);
    }
    cmd.arg(card.target());
    if admin {
        cmd.arg("sudo -i");
    }
    cmd
}
pub(crate) fn terminal(store: &Store, name: &str, card: &Card, admin: bool) -> Result<()> {
    tailscale::verify(card, &tailscale::network()?)?;
    let opts = options(store, card, &store.folder(name)?)?;
    Err(shell(card, &opts, admin).exec().into())
}
