// Android owns ADB authorization. Never enable debugging or fall back to another device.
use super::{backend, reconnect, tailscale, Card, Store};
use crate::runtime::platform::{Context, Result};
use crate::services::transport::client::store::{mkdir, output, write};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    process::Command,
    thread,
    time::Duration,
};

pub(crate) fn pair(store: &Store, name: &str, ip: Ipv4Addr) -> Result<()> {
    let state = tailscale::network()?;
    let node = tailscale::peers(&state)
        .find(|p| {
            tailscale::address(p).ok() == Some(ip)
                && p.get("OS").and_then(|v| v.as_str()) == Some("android")
        })
        .context("Phone not found on Tailscale")?;
    let id = node
        .get("ID")
        .and_then(|v| v.as_str())
        .context("Missing Tailscale identity")?;
    let card = Card {
        host: String::new(),
        key: String::new(),
        id: id.to_owned(),
        ip,
        user: "android".into(),
        port: 0,
        mobile: true,
    };
    card.validate()?;
    let _guard = store.lock()?;
    let dir = store.folder(name)?;
    if dir.join("peer.json").try_exists()? {
        return Err(std::io::Error::other("Alias already in use").into());
    }
    for other in store.names()? {
        if store.profile(&other)?.id == id {
            return Err(std::io::Error::other("Device already registered").into());
        }
    }
    mkdir(&dir)?;
    write(
        &dir.join("peer.json"),
        omnifile::desktop::json::document::to_vec(&card, std::alloc::System)?.as_slice(),
    )?;
    println!("Registered {name} without screen or SSH access.");
    Ok(())
}

pub(crate) fn authorized(devices: &str, ip: Ipv4Addr, port: Option<u16>) -> Result<SocketAddrV4> {
    let mut matches = devices.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let target = fields.next()?.parse::<SocketAddrV4>().ok()?;
        (fields.next()? == "device"
            && *target.ip() == ip
            && target.port() > 0
            && port.is_none_or(|p| target.port() == p))
        .then_some(target)
    });
    let target=matches.next().context("No authorized connection for this phone IP. Pair this computer under Wireless debugging, then enter the connection port.")?;
    if matches.next().is_some() {
        return Err(std::io::Error::other("Specify the phone connection port").into());
    }
    Ok(target)
}

pub(super) fn open(
    store: &Store,
    card: &Card,
    name: &str,
    control: bool,
    port: Option<&String>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    let port = port.map(|s| s.parse::<u16>()).transpose()?;
    let mode = if control {
        "Control the phone with the keyboard and mouse"
    } else {
        "View the phone screen without controlling it"
    };
    let prompt=format!("{mode} · {name} ({})? The phone must authorize this computer. Debugging grants broader access than this window.",card.ip);
    crate::application::desktop::dialog(&[
        "--question",
        "--default-cancel",
        "--no-markup",
        "--text",
        &prompt,
    ])?;
    launch(store, card, name, control, port, check)
}

fn launch(
    store: &Store,
    card: &Card,
    name: &str,
    control: bool,
    port: Option<u16>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    check()?;
    tailscale::verify(card, &tailscale::network()?)?;
    let active = output(Command::new("adb").arg("devices"))?;
    if let Some(p) = port.filter(|p| authorized(&active, card.ip, Some(*p)).is_err()) {
        if p < 1024 {
            return Err(std::io::Error::other("Invalid phone connection port").into());
        }
        output(Command::new("timeout").args([
            "10",
            "adb",
            "connect",
            &format!("{}:{p}", card.ip),
        ]))?;
    }
    let target = authorized(&output(Command::new("adb").arg("devices"))?, card.ip, port)?;
    check()?;
    reconnect::save(store, name, card, Some(target.port()), None)?;
    project(&target.to_string(), name, control, check)
}

pub(super) fn project(
    target: &str,
    name: &str,
    control: bool,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    let mode = if control { "Control" } else { "View only" };
    let bundled = std::env::current_exe()?
        .parent()
        .context("Installation directory not found")?
        .join("../lib/clivaris/android/scrcpy");
    let mut cmd = if bundled.is_file() {
        Command::new(bundled)
    } else {
        Command::new("scrcpy")
    };
    cmd.args([
        "--serial",
        target,
        "--no-audio",
        "--no-clipboard-autosync",
        "--window-title",
        &format!("Clivaris · {name} · {mode}"),
    ]);
    if !control {
        cmd.arg("--no-control");
    }
    check()?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = backend::Process(
        cmd.spawn()
            .context("Install a recent version of scrcpy on this computer")?,
    );
    while child.running()? {
        check()?;
        thread::sleep(Duration::from_millis(250));
    }
    if !(child.0.wait()?.success()) {
        return Err(std::io::Error::other("Phone session failed").into());
    }
    Ok(())
}

use crate::application::{DeviceField, DeviceFlow};
use std::{io::Write, process::Stdio};

enum Step {
    PairPort,
    Code(u16),
    Connect,
    Confirm(Option<u16>),
}
struct Session {
    store: Store,
    name: String,
    card: Card,
    control: bool,
    step: Step,
}
fn port(value: &str) -> Result<u16> {
    let number = value
        .parse::<u16>()
        .ok()
        .filter(|_| value.len() <= 5)
        .context("Use the port after the colon, not the six-digit code.")?;
    if number < 1024 {
        return Err(std::io::Error::other("Enter a port between 1024 and 65535").into());
    }
    Ok(number)
}
pub(crate) fn start(action: &str, args: &[String]) -> Result<Option<Box<dyn DeviceFlow>>> {
    let store = Store::new(std::env::home_dir().context("Home directory unavailable")?);
    begin(store, action, args, reconnect::discover)
}
pub(crate) fn begin(
    store: Store,
    action: &str,
    args: &[String],
    discover: impl FnOnce(&Store, &str, &Card) -> Result<Option<u16>>,
) -> Result<Option<Box<dyn DeviceFlow>>> {
    if action == "usb" {
        return Ok(Some(super::usb::start(args)?));
    }
    if args.len() > 2 {
        return Err(
            std::io::Error::other("Use /phone ALIAS. Enter the code in the masked field.").into(),
        );
    }
    let name = if let Some(name) = args.first() {
        name.clone()
    } else if action == "phone" {
        let mut phones = Vec::new();
        for n in store.names()? {
            if store.profile(&n)?.mobile {
                phones.push(n)
            }
        }
        if phones.is_empty() {
            return Err(std::io::Error::other(
                "Register the phone with /mobile ALIAS TAILSCALE_IP",
            )
            .into());
        }
        if phones.len() != 1 {
            return Err(std::io::Error::other(format!(
                "Use /phone ALIAS to select one of {}",
                phones.join(", ")
            ))
            .into());
        }
        phones.remove(0)
    } else {
        super::select_device(&store, action)?
    };
    let card = store.profile(&name)?;
    if !card.mobile {
        if action == "phone" {
            return Err(std::io::Error::other("Select a phone profile").into());
        }
        return Ok(None);
    }
    let step = match (action, args.get(1).map(String::as_str)) {
        ("phone", Some("pair")) => Step::PairPort,
        ("phone", Some(p)) => Step::Code(port(p)?),
        (_, None) => match discover(&store, &name, &card)? {
            Some(port) => Step::Confirm(Some(port)),
            None if action != "phone" || reconnect::known(&store, &name, &card) => Step::Connect,
            None => Step::PairPort,
        },
        (_, p) => Step::Confirm(p.map(port).transpose()?),
    };
    Ok(Some(Box::new(Session {
        store,
        name,
        card,
        control: action != "screen",
        step,
    })))
}

impl Session {
    fn check(&self) -> Result<()> {
        if self.store.profile(&self.name)?.fingerprint() != self.card.fingerprint() {
            return Err(std::io::Error::other("Profile changed").into());
        }
        Ok(())
    }
    fn associate(&self, p: u16, code: &str) -> Result<()> {
        if !(code.len() == 6 && code.bytes().all(|c| c.is_ascii_digit())) {
            return Err(std::io::Error::other("The pairing code must contain six digits").into());
        }
        self.check()?;
        tailscale::verify(&self.card, &tailscale::network()?)?;
        let mut adb = Command::new("timeout")
            .args(["20", "adb", "pair", &format!("{}:{p}", self.card.ip)])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = adb.stdin.take().context("ADB input unavailable")?;
        let sent = writeln!(input, "{code}");
        drop(input);
        let out = adb.wait_with_output()?;
        sent?;
        if !(out.status.success()
            && String::from_utf8_lossy(&out.stdout).contains("Successfully paired"))
        {
            return Err(std::io::Error::other(
                "Pairing failed or expired. Request a new port and code on the phone.",
            )
            .into());
        }
        reconnect::save(
            &self.store,
            &self.name,
            &self.card,
            None,
            Some(&String::from_utf8_lossy(&out.stdout)),
        )
    }
}
impl DeviceFlow for Session {
    fn question(&self) -> (String, &'static str, DeviceField) {
        let who = format!("{} · {}", self.name, self.card.ip);
        match self.step{
            Step::PairPort=>(format!("Pair phone · {who}"),"Wireless debugging → Pair device with pairing code.\nUse the port after the colon, e.g. 192.168.1.5:37123 → 37123.\nOnly pair a trusted computer. Debugging grants data access.",DeviceField::Pairing),
            Step::Code(_)=>(format!("Pairing code · {who}"),"Enter the six digits shown on your phone.\nDebugging also allows access to phone data.\nOnly pair a computer you trust.",DeviceField::Secret),
            Step::Connect=>(format!("Connection port · {who}"),"Return to Wireless debugging.\nEnter the port shown under IP address and port.\nTo pair again, press Esc and run /phone ALIAS pair.",DeviceField::Port),
            Step::Confirm(_)=>(format!("Permission · {who}"),if self.control{"View and control the phone with the keyboard and mouse?\nClose the screen window to end the session."}else{"View the phone screen without controlling it?\nDebugging permissions still apply."},DeviceField::Confirm),
        }
    }
    fn submit(&mut self, value: &str) -> Result<bool> {
        self.step = match self.step {
            Step::PairPort if value.is_empty() => Step::Connect,
            Step::PairPort => Step::Code(port(value)?),
            Step::Code(p) => {
                if let Err(e) = self.associate(p, value) {
                    if value.len() == 6 {
                        self.step = Step::PairPort;
                    }
                    return Err(e);
                }
                match reconnect::discover(&self.store, &self.name, &self.card) {
                    Ok(Some(p)) => Step::Confirm(Some(p)),
                    _ => Step::Connect,
                }
            }
            Step::Connect => Step::Confirm(Some(port(value)?)),
            Step::Confirm(p) => {
                if let Err(e) = launch(&self.store, &self.card, &self.name, self.control, p, || {
                    self.check()
                }) {
                    self.step = Step::Connect;
                    return Err(e);
                }
                return Ok(true);
            }
        };
        Ok(false)
    }
}

pub(crate) fn wizard(store: &Store, action: &str, args: &[String]) -> Result<()> {
    use crate::application::desktop::dialog;
    let mut flow = begin(
        Store::new(store.home.clone()),
        action,
        args,
        reconnect::discover,
    )?
    .context("Expected a phone profile")?;
    loop {
        let (title, help, kind) = flow.question();
        let value = match kind {
            DeviceField::Confirm => dialog(&[
                "--question",
                "--default-cancel",
                "--no-markup",
                "--title",
                &title,
                "--text",
                help,
            ])?,
            DeviceField::Secret => dialog(&[
                "--entry",
                "--hide-text",
                "--no-markup",
                "--title",
                &title,
                "--text",
                help,
            ])?,
            DeviceField::Pairing | DeviceField::Port => {
                let hint = if kind == DeviceField::Pairing {
                    format!("{help}\nEnter the pairing port. Leave blank if already paired.")
                } else {
                    help.to_owned()
                };
                dialog(&["--entry", "--no-markup", "--title", &title, "--text", &hint])?
            }
        };
        if flow.submit(value.trim())? {
            return Ok(());
        }
    }
}
