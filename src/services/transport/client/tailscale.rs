use crate::runtime::platform::{Context, Result};
use crate::services::transport::client::{pairing::Card, store::output};
use core::alloc::GlobalAlloc;
use omnifile::desktop::json::document::{self, Value};
use std::{net::Ipv4Addr, process::Command};

pub(crate) fn valid(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}
pub(crate) fn address(node: &Value<impl GlobalAlloc>) -> Result<Ipv4Addr> {
    node.get("TailscaleIPs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str()?.parse().ok())
        .find(|ip| valid(*ip))
        .context("Tailscale IPv4 address unavailable")
}
pub(crate) fn network() -> Result<Value<std::alloc::System>> {
    let state: Value<_> = document::from_str(
        &output(Command::new("timeout").args(["10", "tailscale", "status", "--json"]))?,
        std::alloc::System,
    )?;
    if state.get("BackendState").and_then(Value::as_str) != Some("Running") {
        return Err(std::io::Error::other("Connect Tailscale on this computer").into());
    }
    Ok(state)
}
pub(crate) fn peers<A: GlobalAlloc>(state: &Value<A>) -> impl Iterator<Item = &Value<A>> {
    state
        .get("Peer")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|map| map.iter().map(|(_, value)| value))
}
pub(crate) fn verify<'a, A: GlobalAlloc>(card: &Card, state: &'a Value<A>) -> Result<&'a Value<A>> {
    peers(state)
        .find(|node| {
            node.get("ID").and_then(Value::as_str) == Some(card.id.as_str())
                && address(node).ok() == Some(card.ip)
        })
        .context("Tailscale peer missing or address changed. Verify its identity.")
}
