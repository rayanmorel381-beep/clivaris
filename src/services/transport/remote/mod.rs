//! Shared CLI and desktop client. Screen sessions use a temporary Tailscale listener.
pub const COMMANDS: &[&str] = &[
    "remote",
    "rename",
    "diagnose",
    "transfers",
    "devices",
    "invite",
    "pair",
    "peers",
    "grant",
    "permissions",
    "revoke",
    "unpair",
    "usr",
    "dev",
    "terminal",
    "root",
    "key",
    "connect",
    "projects",
    "open",
    "pull",
    "push",
    "status",
    "disconnect",
    "mobile",
    "phone",
    "usb",
    "screen",
    "control",
    "share",
];

pub fn requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| {
        arg == "remote"
            || crate::application::SERVICES.remote.is_some()
                && COMMANDS.iter().any(|&cmd| arg == cmd)
    })
}

pub fn run() -> std::io::Result<()> {
    let client = crate::application::SERVICES.remote.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Unsupported, "Enable the remote feature")
    })?;
    (client.run)()
}
