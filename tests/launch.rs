//! Exercise the real executable without opening a window or accessing a peer.
mod util;
use std::{
    io::Write,
    os::unix::fs::symlink,
    process::{Command, Stdio},
};

fn app(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_clivaris"));
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("PATH", home)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[test]
fn desktop_detection_respects_pipes_and_explicit_commands() {
    let home = util::TempDir::new();
    // An empty PATH makes an accidental Zenity launch fail deterministically.
    let mut child = app(home.path())
        .env("DISPLAY", ":42")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/version\n/quit\n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(String::from_utf8_lossy(&result.stdout).contains(clivaris::api::VERSION));
    for args in [&["--version"][..], &["--help"]] {
        let out = app(home.path())
            .env("WAYLAND_DISPLAY", "wayland-test")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success() && !out.stdout.is_empty(), "{args:?}");
    }
    assert!(app(home.path()).output().unwrap().status.success());
}

#[test]
fn detached_session_uses_the_same_menu_as_desktop() {
    let home = util::TempDir::new();
    // Zenity is intentionally absent. Verify the same failure for both paths.
    let expected = app(home.path()).arg("desktop").output().unwrap();
    assert!(!expected.status.success());
    assert!(String::from_utf8_lossy(&expected.stderr).contains("Zenity"));
    for name in ["DISPLAY", "WAYLAND_DISPLAY"] {
        let out = app(home.path()).env(name, "test").output().unwrap();
        assert_eq!(out.status, expected.status);
        assert_eq!(out.stderr, expected.stderr);
    }
    let alias = home.path().join("clivaris-projets");
    symlink(env!("CARGO_BIN_EXE_clivaris"), &alias).unwrap();
    let out = Command::new(alias)
        .env("PATH", home.path())
        .output()
        .unwrap();
    assert_eq!(out.status, expected.status);
    assert_eq!(out.stderr, expected.stderr);
}

#[test]
fn desktop_command_and_local_settings_are_always_present() {
    let home = util::TempDir::new();
    let output = app(home.path()).arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for command in [
        "/desktop",
        "/theme",
        "/background",
        "/commands",
        "/sessions",
    ] {
        assert!(
            help.split_whitespace().any(|entry| entry == command),
            "{command}"
        );
    }
    let mut child = app(home.path()).stdin(Stdio::piped()).spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/desktop\n/quit\n")
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("Zenity"));
}
