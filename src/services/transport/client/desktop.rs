use crate::application::desktop::{choose, dialog, show};
use crate::runtime::platform::Result;
use std::process::Command;

fn confirm(text: &str) -> Result<()> {
    dialog(&[
        "--question",
        "--no-markup",
        "--title=Clivaris",
        "--text",
        text,
    ])?;
    Ok(())
}

fn cli(args: &[&str]) -> Result<String> {
    let out = Command::new(std::env::current_exe()?)
        .arg("remote")
        .args(args)
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    if !(out.status.success()) {
        return Err(std::io::Error::other(format!(
            "{}{}",
            text,
            String::from_utf8_lossy(&out.stderr)
        ))
        .into());
    }
    Ok(text.trim_end_matches('\n').to_owned())
}
pub(super) const ACTIONS: &[&str] = &[
    "Tailscale devices",
    "Export my pairing card",
    "Pair a device",
    "Register phone",
    "Phone via USB",
    "Pair and control phone",
    "Share this computer with a phone",
    "Permissions and connections",
    "Grant access",
    "Revoke access",
    "Open files",
    "Remote terminal",
    "Remote administration",
    "Download a folder",
    "Upload a folder",
    "Disconnect",
    "Forget device",
    "Screen permissions",
    "View screen",
    "Control screen",
    "Share my screen",
];
pub(super) fn handle(action: &str) -> Result<()> {
    match action {
        "Tailscale devices" => return show(action, &cli(&["devices"])?, false),
        "Permissions and connections" => return show(action, &cli(&["status"])?, false),
        "Phone via USB" => {
            let mode = choose("Phone via USB", &["View only", "View and control"])?;
            cli(&[
                "usb",
                if mode == "View only" {
                    "screen"
                } else {
                    "control"
                },
            ])?;
            return Ok(());
        }
        "Register phone" => {
            let name = dialog(&["--entry", "--text=Phone alias"])?;
            let ip = dialog(&["--entry", "--text=Phone Tailscale IPv4 address"])?;
            cli(&["mobile", &name, ip.trim()])?;
            return Ok(());
        }
        "Export my pairing card" => {
            let file = dialog(&[
                "--file-selection",
                "--save",
                "--title=New public file",
                "--filename=clivaris.json",
            ])?;
            let port = dialog(&[
                "--entry",
                "--text=OpenSSH port on this computer",
                "--entry-text=22",
            ])?;
            return show(
                "Send the pairing card and share this fingerprint separately",
                &cli(&["invite", &file, "--port", &port])?,
                false,
            );
        }
        "Pair a device" => {
            let file = dialog(&["--file-selection", "--title=Peer pairing card"])?;
            let peer = dialog(&["--entry", "--text=Local alias without spaces"])?;
            let code = dialog(&[
                "--entry",
                "--text=Fingerprint received separately from the owner",
            ])?;
            if code.is_empty() {
                return Err(std::io::Error::other("Fingerprint required").into());
            }
            return show(
                action,
                &cli(&["pair", &peer, &file, "--fingerprint", &code])?,
                false,
            );
        }
        _ => (),
    }
    let peers = cli(&["peers"])?;
    if peers.is_empty() {
        return Err(std::io::Error::other("Pair a device first.").into());
    }
    let peer = choose("Device", &peers.lines().collect::<Vec<_>>())?;
    let result = match action {
        "Pair and control phone" => {
            cli(&["phone", &peer])?;
            return Ok(());
        }
        "Share this computer with a phone" => {
            let role = choose(
                "Permission for this session",
                &["View only", "View and control"],
            )?;
            cli(&[
                "share",
                &peer,
                if role == "View only" {
                    "screen"
                } else {
                    "control"
                },
            ])?;
            return Ok(());
        }
        "Screen permissions" => {
            let choice = choose(
                "Access to my screen",
                &["None", "View only", "View and control"],
            )?;
            confirm(&format!("Grant {peer} this screen permission · {choice}?"))?;
            match choice.as_str() {
                "View only" => cli(&["grant", &peer, "screen"])?,
                "View and control" => cli(&["grant", &peer, "control"])?,
                _ => cli(&["revoke", &peer, "screen"])?,
            }
        }
        "View screen" | "Control screen" => cli(&[
            if action == "View screen" {
                "screen"
            } else {
                "control"
            },
            &peer,
        ])?,
        "Share my screen" => {
            let code = dialog(&["--entry", "--text=Code shown on the other device"])?;
            cli(&["share", &peer, code.trim()])?
        }
        "Grant access" => {
            let role = dialog(&[
                "--list",
                "--width=620",
                "--height=340",
                "--title=Incoming access",
                "--column=Mode",
                "--column=Access",
                "read",
                "Read account files",
                "write",
                "Read, write and delete",
                "terminal",
                "Interactive shell",
                "full",
                "Account files and commands",
            ])?;
            confirm(&format!("Grant {peer} {role} access to this computer? This can expose all files accessible to the account, including secrets. Only grant write or terminal access to trusted peers."))?;
            cli(&["grant", &peer, &role])?
        }
        "Revoke access" => cli(&["revoke", &peer])?,
        "Forget device" => {
            confirm(&format!("Revoke access and forget {peer}?"))?;
            cli(&["unpair", &peer])?
        }
        "Remote terminal" | "Remote administration" => {
            let cmd = if action == "Remote administration" {
                confirm(&format!("Request sudo on {peer}?"))?;
                "root"
            } else {
                "dev"
            };
            Command::new("x-terminal-emulator")
                .arg("-e")
                .arg(std::env::current_exe()?)
                .args(["remote", cmd, &peer])
                .spawn()?;
            return Ok(());
        }
        "Open files" => {
            cli(&["usr", &peer])?;
            return Ok(());
        }
        "Disconnect" => {
            cli(&["disconnect", &peer])?;
            return Ok(());
        }
        "Download a folder" | "Upload a folder" => {
            let mount = cli(&["connect", &peer])?;
            let path = dialog(&[
                "--file-selection",
                "--directory",
                "--title=Remote folder",
                &format!("--filename={mount}/"),
            ])?;
            let relative = path
                .strip_prefix(&mount)
                .filter(|s| s.starts_with('/'))
                .ok_or_else(|| std::io::Error::other("Select a folder on the peer."))?;
            let mode = if action == "Upload a folder" {
                "push"
            } else {
                "pull"
            };
            let preview = cli(&[mode, "--device", &peer, "--dry-run", "--", relative])?;
            show(&format!("{action} · {peer}"), &preview, true)?;
            cli(&[mode, "--device", &peer, "--", relative])?
        }
        _ => return Ok(()),
    };
    if matches!(action, "View screen" | "Control screen" | "Share my screen") {
        return Ok(());
    }
    show(action, &result, false)
}
