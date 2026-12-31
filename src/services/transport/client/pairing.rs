use clivaris::runtime::files::{json_field,json_object};
use super::store::{mkdir, output, write, Store};
use crate::runtime::platform::{Context, Result};
use crate::runtime::{
    platform::{decode_base64, hex},
};
use crate::services::transport::client::tailscale;
use core::alloc::GlobalAlloc;
use omnifile::api::ConvertError;
use omnifile::desktop::json::{
    document::{self, Decode, Encode, Value},
    writer::{write_json, JsonNode},
};
use primaris::scratch::Sha256;
use primaris::{scratch::string::Utf8String, Vector};
use std::{
    fs,
    io::{self, Write},
    net::Ipv4Addr,
    path::Path,
    process::Command,
};

// Field order is part of the existing canonical pairing fingerprint.
#[derive(Clone)]
pub(crate) struct Card {
    pub host: String,
    pub id: String,
    pub ip: Ipv4Addr,
    pub key: String,
    pub port: u16,
    pub user: String,
    pub mobile: bool,
}
pub(crate) fn pubkey(s: &str) -> Result<String> {
    let mut words = s.split_whitespace();
    if words.next() != Some("ssh-ed25519") {
        return Err(std::io::Error::other("Expected an Ed25519 key").into());
    }
    let encoded = words.next().context("Missing key")?;
    if encoded.len() != 68 {
        return Err(io::Error::other("Invalid Ed25519 encoding length").into());
    }
    let raw = decode_base64(encoded)?;
    if !(raw.len() == 51 && raw.starts_with(b"\0\0\0\x0bssh-ed25519\0\0\0\x20")) {
        return Err(std::io::Error::other("Invalid key").into());
    }
    Ok(format!("ssh-ed25519 {encoded}"))
}
impl Card {
    pub fn validate(&self) -> Result<()> {
        if self.id.is_empty()
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(std::io::Error::other("Invalid ID").into());
        }
        if !(self.user != "root"
            && self
                .user
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && self
                .user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        {
            return Err(std::io::Error::other("Use a non-root account").into());
        }
        if self.mobile {
            if !(self.port == 0
                && self.host.is_empty()
                && self.key.is_empty()
                && tailscale::valid(self.ip))
            {
                return Err(std::io::Error::other("Invalid mobile profile").into());
            }
            return Ok(());
        }
        if !(self.port > 0 && tailscale::valid(self.ip)) {
            return Err(std::io::Error::other("Invalid Tailscale address or port").into());
        }
        for key in [&self.host, &self.key] {
            if pubkey(key)? != *key {
                return Err(std::io::Error::other("Unexpected key format").into());
            }
        }
        Ok(())
    }
    pub fn read(path: &Path) -> Result<Self> {
        let card: Self = document::from_slice(&fs::read(path)?, std::alloc::System)?;
        card.validate()?;
        Ok(card)
    }
    pub fn fingerprint(&self) -> String {
        let ip = self.ip.to_string();
        let mut fields = Vector::new(std::alloc::System);
        for field in [
            ("host", JsonNode::String(&self.host)),
            ("id", JsonNode::String(&self.id)),
            ("ip", JsonNode::String(&ip)),
            ("key", JsonNode::String(&self.key)),
            ("port", JsonNode::Integer(i64::from(self.port))),
            ("user", JsonNode::String(&self.user)),
        ] {
            fields
                .try_push(field)
                .expect("pairing fingerprint allocation");
        }
        if self.mobile {
            fields
                .try_push(("mobile", JsonNode::Bool(true)))
                .expect("pairing fingerprint allocation");
        }
        let mut serialized = Utf8String::new(std::alloc::System);
        write_json(&JsonNode::Object(fields), &mut serialized)
            .expect("pairing fingerprint serialization");
        hex(&Sha256::digest(serialized.as_bytes()))
    }
    pub fn target(&self) -> String {
        if self.mobile {
            return format!("Phone@{}", self.ip);
        }
        format!("{}@{}", self.user, self.ip)
    }
}
impl Store {
    pub fn profile(&self, name: &str) -> Result<Card> {
        Card::read(&self.folder(name)?.join("peer.json"))
    }
    pub fn public_key(&self) -> Result<String> {
        let path = self.key();
        if !path.try_exists()? {
            output(
                Command::new("ssh-keygen")
                    .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                    .arg(&path),
            )?;
        }
        pubkey(&output(
            Command::new("ssh-keygen").args(["-y", "-f"]).arg(path),
        )?)
    }
    pub fn invite(&self, path: &Path, port: u16, host: &Path) -> Result<()> {
        let state = tailscale::network()?;
        let node = state
            .get("Self")
            .context("Missing local Tailscale identity")?;
        let card = Card {
            host: pubkey(&fs::read_to_string(host)?)?,
            key: self.public_key()?,
            id: node
                .get("ID")
                .and_then(Value::as_str)
                .context("Missing identity")?
                .into(),
            ip: tailscale::address(node)?,
            user: output(Command::new("id").arg("-un"))?,
            mobile: false,
            port,
        };
        card.validate()?;
        fs::File::create_new(path)?
            .write_all(&document::to_vec_pretty(&card, std::alloc::System)?)?;
        println!("Share this fingerprint separately · {}", card.fingerprint());
        Ok(())
    }
    pub fn pair(
        &self,
        name: &str,
        card: &Card,
        state: &Value<impl GlobalAlloc>,
        code: Option<&str>,
    ) -> Result<()> {
        let folder = self.folder(name)?;
        let peer = tailscale::verify(card, state)?;
        for other in self.names()? {
            if name == other {
                return Err(std::io::Error::other("Alias already in use").into());
            }
            let prior = self.profile(&other)?;
            if !(prior.id != card.id && (card.mobile || prior.key != card.key)) {
                return Err(std::io::Error::other("Device or key already registered").into());
            }
        }
        println!(
            "{} {} {}",
            peer.get("HostName").and_then(Value::as_str).unwrap_or("?"),
            card.ip,
            card.user
        );
        if card.mobile {
            return Err(std::io::Error::other("Use mobile to register a phone").into());
        }
        let mut input = String::new();
        let code = match code {
            Some(s) => s,
            None => {
                print!("Fingerprint received separately · ");
                io::stdout().flush()?;
                io::stdin().read_line(&mut input)?;
                input.trim()
            }
        };
        if code != card.fingerprint() {
            return Err(std::io::Error::other("Fingerprint mismatch. Pairing cancelled.").into());
        }
        mkdir(&folder)?;
        write(
            &folder.join("peer.json"),
            document::to_vec(card, std::alloc::System)?.as_slice(),
        )?;
        println!("Paired without incoming access. Use grant to authorize this device.");
        Ok(())
    }
}

impl<A: GlobalAlloc + Copy> Encode<A> for Card {
    fn encode(&self, allocator: A) -> core::result::Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        let ip = self.ip.to_string();
        for (key, value) in [
            ("host", self.host.as_str()),
            ("id", self.id.as_str()),
            ("ip", ip.as_str()),
            ("key", self.key.as_str()),
            ("user", self.user.as_str()),
        ] {
            v.try_insert(key, value.encode(allocator)?, allocator)?;
        }
        v.try_insert("port", self.port.encode(allocator)?, allocator)?;
        if self.mobile {
            v.try_insert("mobile", true.encode(allocator)?, allocator)?;
        }
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Card {
    fn decode(value: Value<A>, allocator: A) -> core::result::Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        let card = Self {
            host: json_field::<Utf8String<A>, _>(&mut fields, "host", allocator)?
                .as_str()
                .to_owned(),
            id: json_field::<Utf8String<A>, _>(&mut fields, "id", allocator)?
                .as_str()
                .to_owned(),
            ip: json_field::<Utf8String<A>, _>(&mut fields, "ip", allocator)?
                .as_str()
                .parse()
                .map_err(ConvertError::structure)?,
            key: json_field::<Utf8String<A>, _>(&mut fields, "key", allocator)?
                .as_str()
                .to_owned(),
            port: json_field(&mut fields, "port", allocator)?,
            user: json_field::<Utf8String<A>, _>(&mut fields, "user", allocator)?
                .as_str()
                .to_owned(),
            mobile: match fields.remove("mobile") {
                Some(v) => bool::decode(v, allocator)?,
                None => false,
            },
        };
        if !fields.is_empty() {
            return Err(ConvertError::structure("Unknown pairing card field"));
        }
        Ok(card)
    }
}
