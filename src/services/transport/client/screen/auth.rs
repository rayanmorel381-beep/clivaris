use super::Store;
use crate::runtime::platform::Result;
use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
};

fn keygen(cmd: &mut Command, message: &str) -> Result<Vec<u8>> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .env_remove("SSH_AUTH_SOCK")
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = child.stdin.take().unwrap().write_all(message.as_bytes());
    let out = child.wait_with_output()?;
    sent?;
    if !(out.status.success()) {
        return Err(std::io::Error::other(format!(
            "Screen authentication failed. Check the pairing cards and requested mode. {}",
            String::from_utf8_lossy(&out.stderr)
        ))
        .into());
    }
    Ok(out.stdout)
}

// Both peers sign the same fresh challenges, with distinct roles to prevent reflection.
pub(in crate::services::transport::client) fn verify(
    s: &mut (impl Read + Write),
    store: &Store,
    key: &str,
    sharing: bool,
    control: bool,
) -> Result<()> {
    let mut local = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut local)?;
    s.write_all(&local)?;
    let mut remote = [0; 32];
    s.read_exact(&mut remote)?;
    let (host, viewer) = if sharing {
        (local, remote)
    } else {
        (remote, local)
    };
    let message = |role: bool| format!("{role}:{control}:{host:?}:{viewer:?}");
    let mut cmd = Command::new("ssh-keygen");
    let sig = keygen(
        cmd.args(["-q", "-Y", "sign", "-n", "clivaris-screen-v1", "-f"])
            .arg(store.key()),
        &message(sharing),
    )?;
    s.write_all(&u16::try_from(sig.len())?.to_be_bytes())?;
    s.write_all(&sig)?;
    let mut size = [0; 2];
    s.read_exact(&mut size)?;
    let n = u16::from_be_bytes(size) as usize;
    if !((1..=2048).contains(&n)) {
        return Err(std::io::Error::other("Invalid signature").into());
    }
    let mut bytes = vec![0; n];
    s.read_exact(&mut bytes)?;
    let mut signers = crate::runtime::platform::TemporaryFile::new()?;
    writeln!(signers, "peer {key}")?;
    let mut proof = crate::runtime::platform::TemporaryFile::new()?;
    proof.write_all(&bytes)?;
    keygen(
        Command::new("ssh-keygen")
            .args([
                "-q",
                "-Y",
                "verify",
                "-n",
                "clivaris-screen-v1",
                "-I",
                "peer",
                "-f",
            ])
            .arg(signers.path())
            .arg("-s")
            .arg(proof.path()),
        &message(!sharing),
    )?;
    Ok(())
}
