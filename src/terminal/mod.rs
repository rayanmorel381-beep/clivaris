pub(crate) mod console;

pub mod background;
pub(crate) mod graphics;
pub mod screen;
pub mod theme;
pub mod ui;

/// The selected profile supplies its own terminal loop.
pub(crate) trait Launch {
    fn start() -> std::io::Result<()>;
}
