use super::{
    pairing::Card,
    store::{mkdir, write, Store},
};
use crate::runtime::platform::{Context, Result};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

fn marker(card: &Card) -> String {
    format!(" clivaris-{}:", card.fingerprint())
}
fn rule(card: &Card, role: &str) -> Result<String> {
    let mode = match role {
        "read" | "write" => {
            let server = [
                "/usr/lib/openssh/sftp-server",
                "/usr/libexec/openssh/sftp-server",
                "/usr/lib/ssh/sftp-server",
                "/usr/libexec/sftp-server",
            ]
            .into_iter()
            .find(|p| fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0))
            .context("Install the OpenSSH SFTP subsystem")?;
            format!(
                "command=\"{server}{}\"",
                if role == "read" { " -R" } else { "" }
            )
        }
        "terminal" => {
            r#"pty,command="test -z \"$SSH_ORIGINAL_COMMAND\" && exec \"$SHELL\" -l""#.into()
        }
        "full" => "pty".into(),
        _ => {
            return Err(std::io::Error::other("Invalid permission").into());
        }
    };
    Ok(format!(
        "from=\"{}\",restrict,{mode} {}{}{role}\n",
        card.ip,
        card.key,
        marker(card)
    ))
}
fn read(path: &Path) -> Result<Vec<u8>> {
    if !(!path.is_symlink() && !path.parent().unwrap().is_symlink()) {
        return Err(std::io::Error::other("SSH symlink rejected").into());
    }
    Ok(if path.try_exists()? {
        fs::read(path)?
    } else {
        vec![]
    })
}
impl Store {
    pub fn permission(&self, card: &Card) -> Result<String> {
        if card.mobile {
            return Ok("none".into());
        }
        let bytes = read(&self.home.join(".ssh/authorized_keys"))?;
        let tag = marker(card);
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .find_map(|s| s.split_once(&tag).map(|(_, role)| role.to_owned()))
            .unwrap_or("none".into()))
    }
    pub fn authorize(&self, card: &Card, role: Option<&str>) -> Result<()> {
        if card.mobile {
            return Err(std::io::Error::other("SSH access is disabled for phone profiles").into());
        }
        let path = self.home.join(".ssh/authorized_keys");
        let before = read(&path)?;
        let tag = marker(card);
        let mut after = Vec::new();
        for line in before.split_inclusive(|&b| b == b'\n') {
            let text = String::from_utf8_lossy(line);
            if text.contains(&tag) && text.contains(&card.key) {
                continue;
            }
            if role.is_some() && text.contains(&card.key) {
                return Err(
                    std::io::Error::other("Key already authorized outside this profile").into(),
                );
            }
            after.extend_from_slice(line);
        }
        if let Some(role) = role {
            let entry = rule(card, role)?;
            mkdir(path.parent().unwrap())?;
            if !after.is_empty() && !after.ends_with(b"\n") {
                after.push(b'\n');
            }
            after.extend_from_slice(entry.as_bytes());
        }
        if after != before {
            if read(&path)? != before {
                return Err(std::io::Error::other("Keys changed. Try again.").into());
            }
            write(&path, after)?;
        }
        println!(
            "Incoming access · {} · Existing connections remain active.",
            role.unwrap_or("revoked")
        );
        Ok(())
    }
}
