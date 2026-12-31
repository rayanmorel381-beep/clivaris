use super::{pairing::Card, screen, store::Store, sync};
use crate::runtime::platform::{Context, Result};
use crate::services::transport::client::{ssh, tailscale};
use std::{env, fs, path::Path, process::Command};

const HELP: &str = "Clivaris • Remote access over Tailscale and OpenSSH
  mobile ALIAS TAILSCALE_IP                     Register a phone
  usb [screen|control] [SERIAL]                 View or control a phone via USB
  phone [ALIAS] [pair|PAIRING_PORT]             Reconnect or pair a phone
  screen|control [ALIAS] [ADB_PORT]               View or control a paired device
  share ALIAS screen|control                    Share this computer with a phone
  devices                                       List visible devices
  rename ALIAS NEW_NAME                         Rename a disconnected device
  diagnose [ALIAS]                              Check Tailscale and device profile
  transfers [ALIAS]                             Show local transfer history
  key                                           Show public key
  invite FILE [--host-key KEY] [--port N]       Export a pairing card
  pair ALIAS FILE [--fingerprint FINGERPRINT]   Verify a device
  peers                                         List registered aliases
  grant ALIAS read|write|terminal|full           Authorize a peer
  grant ALIAS screen|control                     Allow screen access with consent
  revoke ALIAS screen                            Remove screen permissions
  share ALIAS CODE                               Share my screen
  revoke ALIAS                                   Revoke incoming access
  unpair ALIAS                                   Forget a peer
  status | permissions [ALIAS]                   Show mounts and incoming access
  connect ALIAS                                  Mount files
  disconnect [ALIAS]                             Unmount files
  usr [ALIAS]                                    Open files
  dev | terminal [ALIAS]                         Open remote terminal
  root [ALIAS]                                   Request sudo on remote device
  projects [ALIAS]                               List subfolders
  open [FOLDER] [--device ALIAS]                 Select a folder
  pull | push [FOLDER] [--device ALIAS] [--dry-run]
  desktop                                        Desktop menu";

#[derive(Default)]
struct Args {
    pos: Vec<String>,
    port: Option<u16>,
    host: Option<String>,
    code: Option<String>,
    device: Option<String>,
    preview: bool,
}
impl Args {
    fn parse(cmd: &str, args: impl Iterator<Item = String>) -> Result<Self> {
        let mut a = Self::default();
        let mut iter = args.peekable();
        while let Some(word) = iter.next() {
            if word == "--" {
                a.pos.extend(iter);
                break;
            }
            if !word.starts_with('-') {
                a.pos.push(word);
                continue;
            }
            let (flag, inline) = word
                .split_once('=')
                .map_or((word.as_str(), None), |(f, v)| (f, Some(v)));
            let mut value = || {
                inline
                    .map(String::from)
                    .or_else(|| iter.next())
                    .context("Missing option value")
            };
            match (cmd, flag) {
                ("invite", "--port") => a.port = Some(value()?.parse()?),
                ("invite", "--host-key") => a.host = Some(value()?),
                ("pair", "--fingerprint") => a.code = Some(value()?),
                ("open" | "pull" | "push", "--device") => a.device = Some(value()?),
                ("pull" | "push", "--dry-run") if inline.is_none() => a.preview = true,
                _ => {
                    return Err(std::io::Error::other(format!("Invalid option · {word}")).into());
                }
            }
        }
        let count = match cmd {
            "devices" | "key" | "peers" => 0..=0,
            "invite" | "connect" | "unpair" => 1..=1,
            "usb" | "phone" => 0..=2,
            "screen" | "control" => 0..=2,
            "revoke" => 1..=2,
            "mobile" | "share" | "grant" | "pair" | "rename" => 2..=2,
            "diagnose" | "transfers" | "status" | "permissions" | "disconnect" | "dev" | "usr"
            | "terminal" | "root" | "projects" | "open" | "pull" | "push" => 0..=1,
            _ => {
                return Err(std::io::Error::other(format!(
                    "Unknown command · {cmd}. Run clivaris remote --help."
                ))
                .into());
            }
        };
        if !(count.contains(&a.pos.len())) {
            return Err(std::io::Error::other(format!(
                "Invalid arguments for {cmd}. Run clivaris remote --help."
            ))
            .into());
        }
        Ok(a)
    }
}
pub(super) fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut cmd = args.next().unwrap_or_default();
    if cmd == "remote" {
        cmd = args.next().unwrap_or_default();
    }
    if cmd == "--version" || cmd == "-V" {
        println!("Clivaris {}", crate::VERSION);
        return Ok(());
    }
    let args: Vec<_> = args.collect();
    if matches!(cmd.as_str(), "" | "-h" | "--help")
        || args
            .iter()
            .take_while(|s| *s != "--")
            .any(|s| s == "-h" || s == "--help")
    {
        println!("{HELP}");
        return Ok(());
    }
    let mut a = Args::parse(&cmd, args.into_iter())?;
    let store = Store::new(env::home_dir().context("Home directory unavailable")?);
    if matches!(cmd.as_str(), "phone" | "usb") {
        return screen::mobile::wizard(&store, &cmd, &a.pos);
    }
    if cmd == "mobile" {
        return screen::mobile::pair(&store, &a.pos[0], a.pos[1].parse()?);
    }
    if matches!(cmd.as_str(), "screen" | "control" | "share") {
        if a.pos.is_empty() {
            a.pos.push(screen::select_device(&store, &cmd)?);
        }
        return screen::run(&store, &cmd, &a.pos);
    }
    let _lock = store.lock()?;
    dispatch(&store, &cmd, a)
}
fn dispatch(store: &Store, cmd: &str, a: Args) -> Result<()> {
    let first = a.pos.first().map(String::as_str);
    match cmd {
        "rename" => store.rename(&a.pos[0], &a.pos[1])?,
        "diagnose" => {
            let network = tailscale::network()?;
            println!(
                "Tailscale active · {} visible device(s)",
                tailscale::peers(&network).count()
            );
            if let Some(alias) = first {
                let card = store.profile(alias)?;
                let peer = tailscale::verify(&card, &network)?;
                println!(
                    "{alias} · identity verified · {} · incoming access {} · {}",
                    if matches!(
                        peer.get("Online"),
                        Some(omnifile::desktop::json::document::Value::Bool(true))
                    ) {
                        "online"
                    } else {
                        "offline"
                    },
                    store.permission(&card)?,
                    if ssh::mounted(&store.folder(alias)?.join("files"))? {
                        "mounted"
                    } else {
                        "not mounted"
                    }
                );
            }
        }
        "transfers" => {
            let names = if let Some(alias) = first {
                vec![store.selected(Some(alias))?]
            } else {
                store.names()?
            };
            let mut rows = vec![];
            for name in names {
                let path = store.folder(&name)?.join("transfers.jsonl");
                if path.try_exists()? {
                    for line in fs::read_to_string(path)?.lines() {
                        use omnifile::desktop::json::document::{self, Decode, Value};
                        let row: [Value<_>; 4] = document::from_str(line, std::alloc::System)?;
                        let [time, action, path, ok] = row;
                        let (time, action, path, ok) = (
                            u64::decode(time, std::alloc::System)?,
                            primaris::scratch::string::Utf8String::decode(
                                action,
                                std::alloc::System,
                            )?,
                            primaris::scratch::string::Utf8String::decode(
                                path,
                                std::alloc::System,
                            )?,
                            bool::decode(ok, std::alloc::System)?,
                        );
                        rows.push((
                            time,
                            format!(
                                "{name} · {action} · {path:?} · {}",
                                if ok { "completed" } else { "failed" }
                            ),
                        ));
                    }
                }
            }
            rows.sort_by_key(|r| r.0);
            if rows.is_empty() {
                println!("No transfers recorded");
            } else {
                for (time, row) in rows.iter().rev().take(100) {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs();
                    let age = now.saturating_sub(*time);
                    println!(
                        "{}d {:02}h {:02}m ago · {row}",
                        age / 86400,
                        (age / 3600) % 24,
                        (age / 60) % 60
                    );
                }
            }
        }
        "devices" => {
            for p in tailscale::peers(&tailscale::network()?) {
                println!(
                    "{} {} {}",
                    p.get("HostName").and_then(|v| v.as_str()).unwrap_or("?"),
                    tailscale::address(p)?,
                    if matches!(
                        p.get("Online"),
                        Some(omnifile::desktop::json::document::Value::Bool(true))
                    ) {
                        "online"
                    } else {
                        "offline"
                    }
                );
            }
        }
        "key" => println!("{}", store.public_key()?),
        "invite" => store.invite(
            Path::new(&a.pos[0]),
            a.port.unwrap_or(22),
            Path::new(
                a.host
                    .as_deref()
                    .unwrap_or("/etc/ssh/ssh_host_ed25519_key.pub"),
            ),
        )?,
        "pair" => store.pair(
            &a.pos[0],
            &Card::read(Path::new(&a.pos[1]))?,
            &tailscale::network()?,
            a.code.as_deref(),
        )?,
        "peers" => {
            for name in store.names()? {
                println!("{name}");
            }
        }
        "status" | "permissions" => {
            let names = if first.is_some() {
                vec![store.selected(first)?]
            } else {
                store.names()?
            };
            for name in names {
                let card = store.profile(&name)?;
                let mounted = ssh::mounted(&store.folder(&name)?.join("files"))?;
                println!(
                    "{name} {} {} {} screen={}",
                    card.target(),
                    store.permission(&card)?,
                    if mounted { "mounted" } else { "not mounted" },
                    screen::status(store, &name, &card)?
                );
            }
        }
        _ => {
            let paths = matches!(cmd, "open" | "pull" | "push");
            let name = store.selected(if paths { a.device.as_deref() } else { first })?;
            let folder = store.folder(&name)?;
            if cmd == "disconnect" {
                return ssh::disconnect(store, &name);
            }
            let card = store.profile(&name)?;
            if !(!card.mobile
                || matches!(cmd, "revoke" | "unpair")
                || (cmd == "grant" && matches!(a.pos[1].as_str(), "screen" | "control")))
            {
                return Err(
                    std::io::Error::other("Phone profiles only support screen sharing").into(),
                );
            }
            match cmd {
                "grant" if matches!(a.pos[1].as_str(), "screen" | "control") => {
                    screen::grant(store, &name, &card, &a.pos[1])?
                }
                "grant" => {
                    tailscale::verify(&card, &tailscale::network()?)?;
                    eprintln!(
                        "This permission covers the entire local account, including sensitive files."
                    );
                    store.authorize(&card, Some(&a.pos[1]))?;
                }
                "revoke" | "unpair" => {
                    if !(a.pos.len() == 1 || a.pos[1] == "screen") {
                        return Err(std::io::Error::other("Unknown permission to revoke").into());
                    }
                    screen::revoke(store, &name)?;
                    if a.pos.len() == 2 {
                        return Ok(());
                    }
                    if !card.mobile {
                        store.authorize(&card, None)?;
                    }
                    if cmd == "unpair" {
                        ssh::disconnect(store, &name)?;
                        for file in [
                            "phone.json",
                            "peer.json",
                            "known_hosts",
                            "selection",
                            "transfers.jsonl",
                        ] {
                            let path = folder.join(file);
                            if path.try_exists()? {
                                fs::remove_file(path)?;
                            }
                        }
                    }
                }
                "dev" | "terminal" | "root" => ssh::terminal(store, &name, &card, cmd == "root")?,
                _ => {
                    let mount = ssh::connect(store, &name, &card)?;
                    if cmd == "connect" {
                        println!("{}", mount.display());
                        return Ok(());
                    }
                    if cmd == "usr" {
                        if !(Command::new("xdg-open").arg(mount).status()?.success()) {
                            return Err(std::io::Error::other("Could not open").into());
                        }
                        return Ok(());
                    }
                    let selection = folder.join("selection");
                    let path = match first.filter(|_| paths) {
                        Some(path) => path.to_owned(),
                        None if cmd != "open" && selection.try_exists()? => {
                            fs::read_to_string(&selection)?
                        }
                        _ => "/".into(),
                    };
                    let remote = sync::safe_path(&mount, &path)?;
                    let rel = remote.strip_prefix(&mount)?;
                    match cmd {
                        "open" => {
                            super::store::write(&selection, format!("/{}", rel.display()))?;
                            println!("{}", remote.display());
                        }
                        "projects" => {
                            let mut dirs = vec![];
                            for p in fs::read_dir(remote)? {
                                let p = p?;
                                if p.file_type()?.is_dir() {
                                    dirs.push(p.file_name())
                                }
                            }
                            dirs.sort();
                            for dir in dirs {
                                println!("{}", dir.to_string_lossy());
                            }
                        }
                        "pull" | "push" => {
                            let result =
                                sync::sync(store, &name, &remote, rel, cmd == "pull", a.preview);
                            if !a.preview {
                                if let Err(e) =
                                    store.record_transfer(&name, cmd, rel, result.is_ok())
                                {
                                    eprintln!("History unavailable · {e}");
                                }
                            }
                            result?
                        }
                        _ => {
                            return Err(std::io::Error::other("Invalid command").into());
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
