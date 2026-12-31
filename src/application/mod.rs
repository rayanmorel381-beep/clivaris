//! Select an installed front end without taking input away from a pipeline.
use std::{
    env,
    fs::File,
    io::{self, IsTerminal},
    os::{fd::AsFd, unix::fs::FileTypeExt},
    path::Path,
};

pub(crate) mod desktop;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceField {
    Pairing,
    #[cfg(feature = "remote")]
    Port,
    Secret,
    Confirm,
}

pub trait DeviceFlow: Send + Sync {
    fn question(&self) -> (String, &'static str, DeviceField);
    fn submit(&mut self, value: &str) -> crate::runtime::platform::Result<bool>;
}
pub(crate) type DeviceStart =
    fn(&str, &[String]) -> crate::runtime::platform::Result<Option<Box<dyn DeviceFlow>>>;

pub(crate) struct Remote {
    pub device: DeviceStart,
    pub run: fn() -> io::Result<()>,
    pub actions: &'static [&'static str],
    pub handle: fn(&str) -> crate::runtime::platform::Result<()>,
}

pub(crate) type Navigate = fn(
    &mut std::path::PathBuf,
    &str,
    &str,
    &crate::permissions::PermissionEngine<std::alloc::System>,
) -> io::Result<String>;

pub(crate) struct Services {
    pub remote: Option<Remote>,
    pub navigate: Option<Navigate>,
}

pub(crate) const SERVICES: Services = Services {
    #[cfg(feature = "remote")]
    remote: Some(crate::services::transport::client::REMOTE),
    navigate: Some(crate::tools::navigate),
    #[cfg(not(feature = "remote"))]
    remote: None,
};

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Desktop,
    Remote,
    Ai,
    Terminal,
}

fn select(
    arg: Option<&str>,
    launcher: bool,
    graphical: bool,
    detached: bool,
    remote: bool,
) -> Mode {
    if arg == Some("desktop") {
        return Mode::Desktop;
    }
    if remote {
        return Mode::Remote;
    }
    if arg == Some("ai") {
        return Mode::Ai;
    }
    if arg.is_none() && (launcher || graphical && detached) {
        return Mode::Desktop;
    }
    Mode::Terminal
}

fn detached() -> bool {
    // A desktop launcher normally supplies /dev/null. Pipes and regular files
    // are still input, even when the process inherits DISPLAY.
    let input = io::stdin();
    !input.is_terminal()
        && !io::stdout().is_terminal()
        && input
            .as_fd()
            .try_clone_to_owned()
            .and_then(|fd| File::from(fd).metadata())
            .is_ok_and(|m| m.file_type().is_char_device())
}

pub fn start() -> io::Result<()> {
    let mut args = env::args_os();
    let launcher = args
        .next()
        .is_some_and(|p| Path::new(&p).ends_with("clivaris-projets"));
    let arg = args.next();
    let graphical = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|k| env::var_os(k).is_some_and(|v| !v.is_empty()));
    match select(
        arg.as_deref().map(|s| s.to_str().unwrap_or("")),
        launcher,
        graphical,
        detached(),
        crate::remote::requested(),
    ) {
        Mode::Desktop => desktop::run(),
        Mode::Remote => crate::remote::run(),
        Mode::Ai => <crate::services::ai::presentation::State as crate::terminal::Launch>::start(),
        Mode::Terminal => <() as crate::terminal::Launch>::start(),
    }
}

#[test]
fn explicit_commands_and_pipes_win_over_desktop_detection() {
    assert_eq!(select(None, false, true, true, false), Mode::Desktop);
    assert_eq!(select(None, false, true, false, false), Mode::Terminal);
    assert_eq!(select(None, false, false, true, false), Mode::Terminal);
    assert_eq!(select(None, true, false, false, false), Mode::Desktop);
    assert_eq!(
        select(Some("desktop"), false, false, false, false),
        Mode::Desktop
    );
    for arg in ["--help", "--version", "./project"] {
        assert_eq!(select(Some(arg), false, true, true, false), Mode::Terminal);
    }
    for arg in ["remote", "terminal", "projects"] {
        assert_eq!(select(Some(arg), true, true, true, true), Mode::Remote);
    }
}
