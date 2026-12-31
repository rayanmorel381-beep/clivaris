// Only use an authorized ADB endpoint on the selected Tailscale peer.
// A matching mDNS service can supply a port, never a replacement IP.
use super::{
    mobile::authorized,
    store::{output, write},
    tailscale, Card, Store,
};
use crate::runtime::platform::Result;
use std::{
    fs,
    net::{Ipv4Addr, SocketAddrV4},
    process::Command,
};

struct Saved {
    fingerprint: String,
    port: Option<u16>,
    guid: Option<String>,
}
fn load(store: &Store, name: &str, card: &Card) -> Option<Saved> {
    let file = store.folder(name).ok()?.join("phone.json");
    if file.is_symlink() || !file.is_file() {
        return None;
    }
    let saved: Saved =
        omnifile::desktop::json::document::from_slice(&fs::read(file).ok()?, std::alloc::System)
            .ok()?;
    (saved.fingerprint == card.fingerprint() && saved.port.is_none_or(|p| p >= 1024))
        .then_some(saved)
}
pub(super) fn known(store: &Store, name: &str, card: &Card) -> bool {
    load(store, name, card).is_some()
}
pub(in crate::services::transport::client) fn save(
    store: &Store,
    name: &str,
    card: &Card,
    port: Option<u16>,
    pair_reply: Option<&str>,
) -> Result<()> {
    let _guard = store.lock()?;
    let fingerprint = card.fingerprint();
    if !(card.mobile && store.profile(name)?.fingerprint() == fingerprint) {
        return Err(std::io::Error::other("Phone profile changed").into());
    }
    let guid = match pair_reply {
        Some(reply) => reply
            .split_once("[guid=")
            .and_then(|(_, part)| part.split_once(']'))
            .map(|(guid, _)| guid)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 255
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            })
            .map(str::to_owned),
        None => load(store, name, card).and_then(|s| s.guid),
    };
    write(
        &store.folder(name)?.join("phone.json"),
        omnifile::desktop::json::document::to_vec(
            &Saved {
                fingerprint,
                port,
                guid,
            },
            std::alloc::System,
        )?
        .as_slice(),
    )
}
pub(in crate::services::transport::client) fn announced(
    services: &str,
    ip: Ipv4Addr,
    guid: Option<&str>,
) -> Option<u16> {
    let mut found = None;
    for line in services.lines() {
        let mut fields = line.split_whitespace();
        let (Some(instance), Some(kind), Some(address)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if kind.trim_end_matches('.') != "_adb-tls-connect._tcp" {
            continue;
        }
        let Ok(addr) = address.parse::<SocketAddrV4>() else {
            continue;
        };
        if addr.port() < 1024 || (*addr.ip() != ip && guid != Some(instance)) {
            continue;
        }
        if found.is_some_and(|p| p != addr.port()) {
            return None;
        }
        found = Some(addr.port());
    }
    found
}
fn adb(args: &[&str]) -> Result<String> {
    output(Command::new("timeout").args(["4", "adb"]).args(args))
}
fn connect(ip: Ipv4Addr, port: u16) -> Option<u16> {
    let addr = SocketAddrV4::new(ip, port);
    adb(&["connect", &addr.to_string()]).ok()?;
    // adb connect may exit successfully even if the device refused access.
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(180));
        }
        if authorized(&adb(&["devices"]).ok()?, ip, Some(port)).is_ok() {
            return Some(port);
        }
    }
    None
}
pub(super) fn discover(store: &Store, name: &str, card: &Card) -> Result<Option<u16>> {
    tailscale::verify(card, &tailscale::network()?)?;
    if store.profile(name)?.fingerprint() != card.fingerprint() {
        return Err(std::io::Error::other("Phone profile changed").into());
    }
    let saved = load(store, name, card);
    let last = saved.as_ref().and_then(|s| s.port);
    let active = adb(&["devices"])?;
    let hosts = fs::read(store.home.join(".android/adb_known_hosts.pb")).unwrap_or_default();
    let guid = saved
        .as_ref()
        .and_then(|s| s.guid.as_deref())
        .or_else(|| single_host(&hosts));
    let port = resolve(
        card.ip,
        &active,
        last,
        || {
            let services = adb(&["mdns", "services"]).unwrap_or_default();
            announced(&services, card.ip, guid)
                .filter(|p| Some(*p) != last)
                .or_else(|| guid.and_then(avahi))
        },
        |port| connect(card.ip, port).is_some(),
    );
    if port.is_some() && port != last {
        save(store, name, card, port, None)?;
    }
    Ok(port)
}
pub(in crate::services::transport::client) fn resolve(
    ip: Ipv4Addr,
    active: &str,
    last: Option<u16>,
    advertised: impl FnOnce() -> Option<u16>,
    mut try_connect: impl FnMut(u16) -> bool,
) -> Option<u16> {
    if let Ok(addr) = authorized(active, ip, None) {
        return Some(addr.port());
    }
    if let Some(p) = last {
        if authorized(active, ip, Some(p)).is_ok() || try_connect(p) {
            return Some(p);
        }
    }
    advertised().filter(|p| Some(*p) != last && try_connect(*p))
}

// Older profiles may lack the GUID returned by adb pair. Only use a single
// unambiguous entry from ADB's known-hosts protobuf as a discovery hint.
pub(in crate::services::transport::client) fn single_host(bytes: &[u8]) -> Option<&str> {
    let [10, outer, 10, inner, rest @ ..] = bytes else {
        return None;
    };
    if rest.len() != usize::from(*inner) || rest.len() + 2 != usize::from(*outer) || *outer >= 128 {
        return None;
    }
    let guid = std::str::from_utf8(rest).ok()?;
    (guid.starts_with("adb-")
        && guid.len() > 4
        && guid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
    .then_some(guid)
}

const SERVICE: &str = "_adb-tls-connect._tcp";

pub(in crate::services::transport::client) fn avahi_port(reply: &str, guid: &str) -> Option<u16> {
    let json: omnifile::desktop::json::document::Value<_> =
        omnifile::desktop::json::document::from_str(reply, std::alloc::System).ok()?;
    let fields = json.get("data")?.as_array()?;
    if fields.get(2)?.as_str()? != guid
        || fields.get(3)?.as_str()? != SERVICE
        || fields.get(4)?.as_str()? != "local"
    {
        return None;
    }
    u16::try_from(fields.get(8)?.as_u64()?)
        .ok()
        .filter(|p| *p >= 1024)
}

fn avahi(guid: &str) -> Option<u16> {
    let reply = output(Command::new("busctl").args([
        "--timeout=4s",
        "--json=short",
        "call",
        "org.freedesktop.Avahi",
        "/",
        "org.freedesktop.Avahi.Server",
        "ResolveService",
        "iisssiu",
        "--",
        "-1",
        "0",
        guid,
        SERVICE,
        "local",
        "0",
        "0",
    ]))
    .ok()?;
    avahi_port(&reply, guid)
}

use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::scratch::string::Utf8String;
impl<A: GlobalAlloc + Copy> Encode<A> for Saved {
    fn encode(&self, allocator: A) -> core::result::Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert(
            "fingerprint",
            self.fingerprint.as_str().encode(allocator)?,
            allocator,
        )?;
        v.try_insert("port", self.port.encode(allocator)?, allocator)?;
        v.try_insert("guid", self.guid.as_deref().encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Saved {
    fn decode(value: Value<A>, allocator: A) -> core::result::Result<Self, ConvertError> {
        use clivaris::runtime::files::{json_field, json_object, json_optional};
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            fingerprint: json_field::<Utf8String<A>, _>(&mut f, "fingerprint", allocator)?
                .as_str()
                .to_owned(),
            port: json_optional(&mut f, "port", allocator)?,
            guid: json_optional::<Utf8String<A>, _>(&mut f, "guid", allocator)?
                .map(|v| v.as_str().to_owned()),
        })
    }
}
