use super::WAIT;
use crate::runtime::platform::{Context, Result};
use std::{
    env,
    fs::{self, Permissions},
    io,
    net::{Shutdown, TcpStream},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Process(pub(super) Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Process {
    pub(super) fn running(&mut self) -> Result<bool> {
        Ok(self.0.try_wait()?.is_none())
    }
}
pub(super) fn notice(text: &str, button: &str) -> Result<Process> {
    Ok(Process(
        Command::new("zenity")
            .args([
                "--info",
                "--no-markup",
                "--title=Clivaris · Screen",
                "--ok-label",
                button,
                "--text",
                text,
            ])
            .spawn()?,
    ))
}
fn executable(names: &[&str]) -> Result<Command> {
    let paths = env::var_os("PATH").unwrap_or_default();
    let name = names
        .iter()
        .find(|n| env::split_paths(&paths).any(|p| p.join(n).is_file()))
        .with_context(|| format!("Missing TigerVNC component · {}", names.join(" ou ")))?;
    Ok(Command::new(name))
}
fn launch(path: &Path, sharing: bool, control: bool) -> Result<Process> {
    let mut cmd = if sharing {
        let wayland = env::var_os("WAYLAND_DISPLAY").is_some()
            || env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland");
        let mut cmd = if wayland {
            let mut w = executable(&["/usr/lib/clivaris/w0vncserver", "w0vncserver"])?;
            w.arg("-RememberDisplayChoice=Never");
            w
        } else {
            let mut x =
                executable(&["/usr/lib/clivaris/x0vncserver", "x0vncserver", "X0tigervnc"])?;
            x.args([
                "-AcceptCutText=0",
                "-SendCutText=0",
                "-AcceptSetDesktopSize=0",
            ]);
            x
        };
        cmd.args([
            "-rfbport",
            "-1",
            "-rfbunixmode",
            "384",
            "-NeverShared=1",
            "-DisconnectClients=0",
            "-rfbunixpath",
        ])
        .arg(path)
        .arg(format!("-AcceptKeyEvents={}", u8::from(control)))
        .arg(format!("-AcceptPointerEvents={}", u8::from(control)));
        cmd
    } else {
        let mut cmd = executable(&["xtigervncviewer", "vncviewer"])?;
        cmd.args([
            "-ReconnectOnError=0",
            "-AcceptClipboard=0",
            "-SendClipboard=0",
            "-RemoteResize=0",
        ])
        .arg(format!("-ViewOnly={}", u8::from(!control)))
        .arg(path);
        cmd
    };
    // RFB stays inside a private directory. Only the authenticated stream leaves the machine.
    Ok(Process(
        cmd.arg("-SecurityTypes=None")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?,
    ))
}
pub(in crate::services::transport::client) fn session(
    net: TcpStream,
    sharing: bool,
    control: bool,
    text: &str,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    with_display(sharing, control, text, check, |local, active| {
        thread::scope(|scope| {
            let a = scope.spawn(|| io::copy(&mut &net, &mut &local));
            let b = scope.spawn(|| io::copy(&mut &local, &mut &net));
            let result = (|| -> Result<()> {
                while !a.is_finished() && !b.is_finished() && active()? {
                    thread::sleep(Duration::from_millis(150));
                }
                Ok(())
            })();
            let _ = net.shutdown(Shutdown::Both);
            let _ = local.shutdown(Shutdown::Both);
            result
        })
    })
}
pub(super) fn with_display(
    sharing: bool,
    control: bool,
    text: &str,
    check: impl Fn() -> Result<()>,
    bridge: impl FnOnce(UnixStream, &mut dyn FnMut() -> Result<bool>) -> Result<()>,
) -> Result<()> {
    let dir = crate::runtime::platform::TemporaryDirectory::new()?;
    let path = dir.path().join("rfb");
    let listener = if sharing {
        None
    } else {
        let l = UnixListener::bind(&path)?;
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        l.set_nonblocking(true)?;
        Some(l)
    };
    let mut stop = if sharing {
        Some(notice(text, "Stop sharing")?)
    } else {
        None
    };
    let mut app = launch(&path, sharing, control)?;
    let mut active = || -> Result<bool> {
        check()?;
        if let Some(window) = &mut stop {
            if !window.running()? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let start = Instant::now();
    let local = loop {
        if !active()? {
            return Ok(());
        }
        if !(app.running()?) {
            return Err(std::io::Error::other(
                "TigerVNC stopped before sharing began. Check the desktop session and permissions.",
            )
            .into());
        }
        if start.elapsed() >= WAIT {
            return Err(std::io::Error::other("Startup timed out").into());
        }
        let result = match &listener {
            Some(l) => l.accept().map(|(s, _)| s),
            None => UnixStream::connect(&path),
        };
        match result {
            Ok(s) => break s,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::NotFound
                        | io::ErrorKind::ConnectionRefused
                ) =>
            {
                thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.into()),
        }
    };
    drop(listener);
    fs::remove_file(path)?;
    bridge(local, &mut || Ok(active()? && app.running()?))
}
