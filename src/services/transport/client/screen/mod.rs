use super::{
    pairing::Card,
    store::{self, Store},
    tailscale,
};
use crate::runtime::platform::{Context, Result};
use std::{
    fs,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
pub(super) mod auth;
pub(super) mod backend;
pub(super) mod browser;
pub(crate) mod mobile;
pub(super) mod reconnect;
pub(super) mod usb;

#[derive(PartialEq, Eq)]
struct Grant {
    fingerprint: String,
    mode: String,
    generation: String,
}

fn read(store: &Store, name: &str, card: &Card) -> Result<Option<Grant>> {
    let path = store.folder(name)?.join("screen.json");
    if path.is_symlink() {
        return Err(std::io::Error::other("Link rejected").into());
    }
    if !path.try_exists()? {
        return Ok(None);
    }
    let g: Grant =
        omnifile::desktop::json::document::from_slice(&fs::read(path)?, std::alloc::System)?;
    Ok(
        (g.fingerprint == card.fingerprint() && matches!(g.mode.as_str(), "screen" | "control"))
            .then_some(g),
    )
}
pub(super) fn status(store: &Store, name: &str, card: &Card) -> Result<String> {
    Ok(read(store, name, card)?.map_or_else(|| "none".into(), |g| g.mode))
}
pub(super) fn grant(store: &Store, name: &str, card: &Card, mode: &str) -> Result<()> {
    if !(matches!(mode, "screen" | "control")) {
        return Err(std::io::Error::other("Unknown screen permission").into());
    }
    let g = Grant {
        fingerprint: card.fingerprint(),
        mode: mode.into(),
        generation: crate::platform::id(),
    };
    store::write(
        &store.folder(name)?.join("screen.json"),
        omnifile::desktop::json::document::to_vec(&g, std::alloc::System)?.as_slice(),
    )
}
pub(super) fn revoke(store: &Store, name: &str) -> Result<()> {
    let path = store.folder(name)?.join("screen.json");
    if path.is_symlink() || path.try_exists()? {
        fs::remove_file(path)?
    }
    Ok(())
}
pub(super) fn parse(code: &str) -> Result<(bool, u16)> {
    let (mode, port) = code.split_once('-').context("Invalid screen code")?;
    let port = port.parse::<u16>()?;
    if !(matches!(mode, "S" | "C") && port >= 1024) {
        return Err(std::io::Error::other("Invalid screen code").into());
    }
    Ok((mode == "C", port))
}
pub(super) fn allowed(mode: &str, control: bool) -> bool {
    mode == "control" || (mode == "screen" && !control)
}
pub(super) fn select_device(store: &Store, cmd: &str) -> Result<String> {
    let names = store.names()?;
    match names.as_slice() {
        [name] => Ok(name.clone()),
        [] => {
            Err(std::io::Error::other("No devices registered. Use /mobile or /pair first.").into())
        }
        _ => Err(std::io::Error::other(format!(
            "Use /{cmd} ALIAS to select one of {}",
            names.join(", ")
        ))
        .into()),
    }
}
const WAIT: Duration = Duration::from_secs(120);
pub(super) fn run(store: &Store, cmd: &str, args: &[String]) -> Result<()> {
    let name = &args[0];
    let sharing = cmd == "share";
    let card = store.profile(name)?;
    if card.mobile && !sharing && args.len() == 1 {
        return mobile::wizard(store, cmd, args);
    }
    if !(sharing || card.mobile || args.len() == 1) {
        return Err(std::io::Error::other("Port reserved for phone connections").into());
    }
    let (control, port) = if sharing && card.mobile {
        if !(matches!(args[1].as_str(), "control" | "screen")) {
            return Err(std::io::Error::other("Use share ALIAS screen or control").into());
        }
        (args[1] == "control", 0)
    } else if sharing {
        parse(&args[1])?
    } else {
        (cmd == "control", 0)
    };

    let grant = if sharing {
        let g = read(store, name, &card)?.context("This device has no screen access")?;
        if !(allowed(&g.mode, control)) {
            return Err(std::io::Error::other("Control not authorized").into());
        }
        Some(g)
    } else {
        None
    };
    let check = || -> Result<()> {
        if store.profile(name)?.fingerprint() != card.fingerprint() {
            return Err(std::io::Error::other("Pairing changed").into());
        }
        if sharing && read(store, name, &card)? != grant {
            return Err(std::io::Error::other("Screen permission changed").into());
        }
        Ok(())
    };
    let state = tailscale::network()?;
    tailscale::verify(&card, &state)?;
    let mode = if control {
        "view and control (keyboard and mouse)"
    } else {
        "view only"
    };
    if sharing {
        let prompt = format!(
            "Allow {name} to {mode} your screen for this session? Visible content can be recorded."
        );
        crate::application::desktop::dialog(&[
            "--question",
            "--no-markup",
            "--default-cancel",
            "--title=Clivaris · Screen sharing",
            "--text",
            &prompt,
        ])?;
        check()?;
        tailscale::verify(&card, &tailscale::network()?)?;
    }
    if card.mobile {
        if sharing {
            return browser::serve(
                tailscale::address(state.get("Self").context("Missing local identity")?)?,
                &card,
                name,
                control,
                check,
            );
        }
        return mobile::open(store, &card, name, control, args.get(1), check);
    }
    let mut stream = if sharing {
        TcpStream::connect_timeout(&(card.ip, port).into(), Duration::from_secs(8))
            .context("Code expired or Tailscale connection refused")?
    } else {
        let listener = TcpListener::bind((
            tailscale::address(state.get("Self").context("Missing local identity")?)?,
            0,
        ))?;
        listener.set_nonblocking(true)?;
        let code = format!(
            "{}-{}",
            if control { "C" } else { "S" },
            listener.local_addr()?.port()
        );
        println!("{code}");
        io::stdout().flush()?;
        let message=format!("{name} · {mode}\nEnter this session code on the other device\n{code}\nValid for two minutes");
        let mut notice = backend::notice(&message, "Cancel")?;
        let start = Instant::now();
        loop {
            if start.elapsed() >= WAIT {
                return Err(std::io::Error::other("Code expired").into());
            }
            check()?;
            if !notice.running()? {
                return Ok(());
            }
            match listener.accept() {
                Ok((s, addr)) if addr.ip() == card.ip => break s,
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(150))
                }
                Err(e) => return Err(e.into()),
            }
        }
    };
    stream.set_nodelay(true)?;
    let timeout = Some(Duration::from_secs(6));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    auth::verify(&mut stream, store, &card.key, sharing, control)?;
    stream.set_read_timeout(None)?;
    stream.set_write_timeout(None)?;
    check()?;
    backend::session(
        stream,
        sharing,
        control,
        &format!("{name} can {mode} your screen."),
        check,
    )
}

use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::scratch::string::Utf8String;
impl<A: GlobalAlloc + Copy> Encode<A> for Grant {
    fn encode(&self, allocator: A) -> core::result::Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert(
            "fingerprint",
            self.fingerprint.as_str().encode(allocator)?,
            allocator,
        )?;
        v.try_insert("mode", self.mode.as_str().encode(allocator)?, allocator)?;
        v.try_insert(
            "generation",
            self.generation.as_str().encode(allocator)?,
            allocator,
        )?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Grant {
    fn decode(value: Value<A>, allocator: A) -> core::result::Result<Self, ConvertError> {
        use clivaris::runtime::files::{json_field, json_object};
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            fingerprint: json_field::<Utf8String<A>, _>(&mut f, "fingerprint", allocator)?
                .as_str()
                .to_owned(),
            mode: json_field::<Utf8String<A>, _>(&mut f, "mode", allocator)?
                .as_str()
                .to_owned(),
            generation: json_field::<Utf8String<A>, _>(&mut f, "generation", allocator)?
                .as_str()
                .to_owned(),
        })
    }
}
