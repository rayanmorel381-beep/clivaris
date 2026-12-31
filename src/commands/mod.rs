//! Shared application commands and their terminal adapter.
pub mod ai;
pub mod app;
pub mod terminal;

pub type Entry = (&'static str, &'static str);
pub const STANDARD: &[Entry] = &[
    ("/help", "show commands"),
    ("/version", "Clivaris version"),
    ("/theme", "choose a theme"),
    ("/background", "choose a background"),
    ("/params", "launch parameters"),
    ("/logs", "filter logs · trace|debug|info|warn|error"),
    ("/diff", "view changes"),
    ("/undo", "undo the last change"),
    ("/revert", "restore modified files"),
    ("/perm", "show permissions"),
    ("/sessions", "show the session"),
    ("/new", "start a new session"),
    ("/clear", "clear the screen"),
    ("/commands", "list commands"),
    ("/config", "show loaded configuration"),
    ("/reload", "reload permissions and appearance"),
    ("/reset", "reset the session and display"),
    ("/history", "show input history"),
    ("/search", "search the session"),
    ("/status", "session status"),
    ("/about", "about Clivaris"),
    ("/save", "save session [file]"),
    ("/export", "export session <file>"),
    ("/import", "restore session <file>"),
    ("/pwd", "working directory"),
    ("/cd", "change directory <path>"),
    ("/ls", "list files [directory]"),
    ("/tree", "directory tree [directory]"),
    ("/open", "open a file or directory"),
    ("/find", "find a file by name"),
    ("/read", "read a file"),
    ("/changes", "view changes"),
    ("/redo", "redo the last undone change"),
    ("/quit", "quit"),
];

pub const REMOTE: &[Entry] = if crate::application::SERVICES.remote.is_some() {
    &[
        ("/remote", "remote commands and help"),
        ("/devices", "Tailscale devices"),
        ("/key", "public key"),
        ("/invite", "export a pairing card"),
        ("/pair", "pair using --fingerprint"),
        ("/peers", "registered devices"),
        ("/grant", "authorize a peer"),
        ("/revoke", "revoke access"),
        ("/unpair", "forget a device"),
        ("/connect", "mount files"),
        ("/disconnect", "unmount files"),
        ("/usr", "open remote files"),
        ("/dev", "remote terminal"),
        ("/terminal", "remote terminal"),
        ("/root", "remote administration"),
        ("/projects", "remote folders"),
        ("/pull", "download a folder"),
        ("/push", "upload a folder"),
        ("/rename", "rename a disconnected device"),
        ("/diagnose", "check network and peer"),
        ("/transfers", "transfer history"),
        ("/remote open", "choose a remote folder"),
        ("/remote status", "connection status"),
        ("/remote permissions", "incoming permissions"),
        ("/screen", "view remote screen"),
        ("/control", "control remote screen"),
        ("/share", "share my screen"),
        ("/mobile", "register a phone"),
        ("/phone", "reconnect or pair a phone"),
        ("/usb", "control by USB · /usb screen to view only"),
    ]
} else {
    &[]
};

pub(super) fn available(name: &str) -> bool {
    crate::application::SERVICES.navigate.is_some()
        || !matches!(
            name,
            "cd" | "ls"
                | "tree"
                | "open"
                | "find"
                | "read"
                | "undo"
                | "redo"
                | "revert"
                | "diff"
                | "changes"
        )
}

pub fn entries(state: &impl crate::ui::app::Presentation) -> impl Iterator<Item = Entry> {
    let standard = state.standard_commands();
    STANDARD
        .iter()
        .copied()
        .filter(move |(cmd, _)| standard && available(&cmd[1..]))
        .chain(REMOTE.iter().copied().filter(move |_| standard))
        .chain(
            [("/desktop", "desktop menu")]
                .into_iter()
                .filter(move |_| standard),
        )
        .chain(state.commands().iter().copied())
        .filter(|(cmd, _)| !cmd.is_empty())
}

pub fn help(state: &impl crate::ui::app::Presentation) -> String {
    format!(
        "Clivaris · {}",
        entries(state)
            .map(|(cmd, _)| cmd)
            .collect::<Vec<_>>()
            .join("  ")
    )
}

pub enum Response {
    Quit,
    Message(String),
    View,
}
