//! Local desktop actions are available with or without the remote service.
use crate::runtime::platform::{Context, Result};
use std::{
    io::{self, Write},
    process::Command,
};

#[derive(Debug)]
struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cancelled")
    }
}
impl std::error::Error for Cancelled {}

pub(crate) fn dialog(args: &[&str]) -> Result<String> {
    let out = Command::new("zenity")
        .args(args)
        .output()
        .context("Could not start Zenity")?;
    if out.status.code() == Some(1) {
        return Err(Cancelled.into());
    }
    if !(out.status.success()) {
        return Err(
            std::io::Error::other(format!("{}", String::from_utf8_lossy(&out.stderr))).into(),
        );
    }
    Ok(String::from_utf8(out.stdout)?
        .trim_end_matches('\n')
        .to_owned())
}
pub(crate) fn choose(label: &str, items: &[&str]) -> Result<String> {
    let mut args = vec![
        "--list",
        "--title=Clivaris",
        "--width=510",
        "--height=530",
        "--column",
        label,
    ];
    args.extend(items);
    let value = dialog(&args)?;
    if value.is_empty() {
        return Err(Cancelled.into());
    }
    Ok(value)
}
pub(crate) fn show(title: &str, text: &str, preview: bool) -> Result<()> {
    let mut file = crate::runtime::platform::TemporaryFile::new()?;
    file.write_all(text.as_bytes())?;
    let filename = file.path().to_string_lossy();
    let mut args = vec![
        "--text-info",
        "--title",
        title,
        "--filename",
        &filename,
        "--width=680",
        "--height=360",
    ];
    if preview {
        args.extend(["--ok-label=Confirm", "--cancel-label=Cancel"]);
    }
    dialog(&args)?;
    Ok(())
}

fn actions() -> Vec<&'static str> {
    let mut items = vec![
        "Open terminal",
        "Available commands",
        "Choose theme",
        "Choose background",
        "About",
    ];
    if let Some(remote) = super::SERVICES.remote {
        items.extend_from_slice(remote.actions);
    }
    items
}

fn menu() -> Result<()> {
    use crate::terminal::theme::Theme;
    let action = choose("Clivaris", &actions())?;
    match action.as_str() {
        "Open terminal" => {
            Command::new("x-terminal-emulator")
                .arg("-e")
                .arg(std::env::current_exe()?)
                .spawn()
                .context("Could not open terminal")?;
            Ok(())
        }
        "Available commands" => {
            let list = crate::commands::entries(&())
                .map(|(cmd, label)| format!("{cmd}    {label}"))
                .collect::<Vec<_>>()
                .join("\n");
            show(&action, &list, false)
        }
        "Choose theme" | "Choose background" => {
            let background = action == "Choose background";
            let mut items = if background {
                vec!["auto", "black", "solid"]
            } else {
                vec!["Spectre Nocturne"]
            };
            items.extend(Theme::names().filter(|&n| n != "Spectre Nocturne"));
            let selected = choose(&action, &items)?;
            if !(items.contains(&selected.as_str())) {
                return Err(std::io::Error::other("Invalid choice").into());
            }
            Theme::remember(if background { "background" } else { "theme" }, &selected)?;
            Ok(())
        }
        "About" => show(
            "Clivaris",
            &format!("Clivaris {}\nTerminal and desktop app", crate::VERSION),
            false,
        ),
        other => {
            let remote = super::SERVICES
                .remote
                .filter(|service| service.actions.contains(&other))
                .context("Command unavailable")?;
            (remote.handle)(other)
        }
    }
}

#[test]
fn local_actions_are_always_available() {
    let items = actions();
    assert!(items.contains(&"Open terminal") && items.contains(&"Choose theme"));
    assert_eq!(
        items.contains(&"Pair a device"),
        super::SERVICES.remote.is_some()
    );
}

pub(crate) fn run() -> io::Result<()> {
    match menu() {
        Ok(()) => Ok(()),
        Err(e) if e.is::<Cancelled>() => Ok(()),
        Err(e) => {
            let text = format!("{e:#}");
            let _ = dialog(&[
                "--error",
                "--no-markup",
                "--title=Clivaris",
                "--text",
                &text,
            ]);
            Err(io::Error::other(text))
        }
    }
}
