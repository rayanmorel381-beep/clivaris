mod desktop;
pub(crate) const REMOTE: crate::application::Remote = crate::application::Remote {
    run,
    device: screen::mobile::start,
    actions: desktop::ACTIONS,
    handle: desktop::handle,
};
pub(crate) mod ssh;
pub(crate) mod tailscale;

mod cli;
pub(crate) mod pairing;
mod permissions;
mod screen;
pub(crate) mod store;
mod sync;

pub fn run() -> std::io::Result<()> {
    cli::run().map_err(|e| std::io::Error::other(format!("{e:#}")))
}

#[cfg(test)]
mod tests;
