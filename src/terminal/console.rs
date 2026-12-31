use clivaris::terminal::input::Flow;
use crate::screen::{Color, Frame};
use crate::{
    commands::{self, app::Context, Response},
    input::{KeyCode, KeyEvent, KeyModifiers},
    patch::PatchStore,
    permissions::PermissionEngine,
    ui::{
        self,
        app::{App, KeyOutcome, LineKind},
        event::UiEvent,
    },
};
use clivaris::terminal::input::mouse_event;
use std::{
    io::{self, IsTerminal, Write},
    sync::mpsc::Sender,
};

impl crate::terminal::Launch for () {
    fn start() -> io::Result<()> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let cwd = match args.first().map(String::as_str) {
            Some("-h" | "--help") => {
                println!("{}", commands::help(&()));
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("Clivaris {}", crate::VERSION);
                return Ok(());
            }
            Some(path) => std::env::current_dir()?.join(path),
            None => std::env::current_dir()?,
        };
        let cfg = crate::platform::load_config()?;
        let params = crate::platform::parameters(&cfg, &args, &cwd, "Clivaris", false);
        let bus =
            crate::platform::log_bus(4000).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
        crate::platform::seed_params(&bus, &cfg, &args, &cwd, "Clivaris", &params);
        let patches = std::sync::RwLock::new(PatchStore::new(cwd.clone()));
        let engine = std::sync::Mutex::new(
            PermissionEngine::new(&cfg).map_err(|e| std::io::Error::other(format!("{e:?}")))?,
        );
        let ctx = Context {
            patches: &patches,
            engine: &engine,
            bus: &bus,
            params: &params,
            extension: &(),
        };
        let mut app = App::new(cwd,"Clivaris".into());
        app.theme = Some(crate::terminal::theme::Theme::startup()?);
        app.background = crate::terminal::background::Background::startup()?;
        app.command_mode = true;
        app.push(LineKind::System, "Clivaris · /help  /commands  /quit");
        let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
        ui::run(
            app,
            std::sync::mpsc::channel(),
            |app, frame| {
                let store = patches.read().unwrap();
                ui::draw(frame, app, &store.summary(), store.patches(), &params, &bus)
            },
            |app, event| {
                let cmd = match event {
                    UiEvent::Key(key) => match app.handle_key(key) {
                        KeyOutcome::CycleLogLevel => {
                            bus.cycle_min_level();
                            return Ok(Flow::Wait);
                        }
                        KeyOutcome::Quit => return Ok(Flow::Quit),
                        KeyOutcome::Submit(text) => text,
                        outcome @ (KeyOutcome::YesNoModal(_) | KeyOutcome::PromptSubmit(_) | KeyOutcome::PickerPick(_) | KeyOutcome::PickerCancel) => {
                            if let Response::Message(reply) = commands::terminal::resolve_modal(app, outcome, &ctx) {
                                app.push_reply(&reply);
                            }
                            return Ok(Flow::Wait);
                        }
                        _ => return Ok(Flow::Wait),
                    },
                    UiEvent::Paste(text) if !interactive => text,
                    UiEvent::Paste(text) => {
                        for c in text.chars().filter(|c| !c.is_control()) {
                            app.input_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                        }
                        return Ok(Flow::Wait);
                    }
                    _ => return Ok(Flow::Wait),
                };
                let reply = match commands::terminal::execute(app, &cmd, &ctx, interactive) {
                    Response::Quit => return Ok(Flow::Quit),
                    Response::View => return Ok(Flow::Wait),
                    Response::Message(reply) => reply,
                };
                if interactive {
                    app.push(LineKind::User, cmd);
                    app.push_reply(&reply);
                } else {
                    println!("{reply}");
                }
                Ok(Flow::Wait)
            },
        )
    }
}

// Linux termios via the system C ABI. Keep the saved attributes intact for Drop.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Termios {
    flags: [u32; 4],
    line: u8,
    controls: [u8; 32],
    speeds: [u32; 2],
}
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
unsafe extern "C" {
    fn tcgetattr(fd: i32, t: *mut Termios) -> i32;
    fn tcsetattr(fd: i32, action: i32, t: *const Termios) -> i32;
    fn cfmakeraw(t: *mut Termios);
    fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
    fn read(fd: i32, buffer: *mut u8, len: usize) -> isize;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}
fn size() -> io::Result<(u16, u16, u16, u16)> {
    let mut window = [0u16; 4];
    // SAFETY: TIOCGWINSZ writes four consecutive unsigned shorts.
    if unsafe { ioctl(1, 0x5413, window.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((window[1].max(1), window[0].max(1), window[2], window[3]))
}
pub struct Terminal {
    theme: Option<super::theme::Theme>,
    saved: Termios,
    previous: Option<Frame>,
}
impl Terminal {
    pub fn open() -> io::Result<Self> {
        let theme = super::theme::Theme::selected()?;
        let mut saved = Termios::default();
        // SAFETY: both termios buffers live throughout each call.
        unsafe {
            if tcgetattr(0, &mut saved) < 0 {
                return Err(io::Error::last_os_error());
            }
            let mut raw = saved;
            cfmakeraw(&mut raw);
            if tcsetattr(0, 0, &raw) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let terminal = Self {
            theme,
            saved,
            previous: None,
        };
        let mut out = io::stdout().lock();
        out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[?1002h\x1b[?1006h\x1b[2J")?;
        out.flush()?;
        Ok(terminal)
    }
    pub(crate) fn mouse_capture(&self, enabled: bool) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(if enabled {
            b"\x1b[?1002h\x1b[?1006h"
        } else {
            b"\x1b[?1006l\x1b[?1002l"
        })?;
        out.flush()
    }
    pub fn draw(&mut self, render: impl FnOnce(&mut Frame)) -> io::Result<()> {
        let (w, h, px, py) = size()?;
        let mut frame = Frame::new(w, h);
        frame.theme = self.theme.clone();
        frame.pixels = super::graphics::resolution(w, h, px, py);
        frame.draw(render)?;
        let mut bytes = Vec::new();
        let previous = self
            .previous
            .as_ref()
            .filter(|p| p.area().width == w && p.area().height == h);
        let mut out = io::stdout().lock();
        if previous.is_none() {
            out.write_all(b"\x1b[2J")?;
        }
        super::graphics::update(&mut out, self.previous.as_ref(), &frame)?;
        let mut cursor = None;
        let mut style = None;
        for (index, c) in frame.cells().iter().enumerate() {
            if c.continuation || previous.is_some_and(|p| p.cells()[index] == *c) {
                continue;
            }
            let x = index % w as usize;
            if cursor != Some(index) || x == 0 {
                write!(bytes, "\x1b[{};{}H", index / w as usize + 1, x + 1)?;
            }
            let (fg, bg, symbol) = (c.fg, c.bg, c.symbol());
            let next = (fg, bg, c.bold);
            if style != Some(next) {
                bytes.extend_from_slice(b"\x1b[0");
                if c.bold {
                    bytes.extend_from_slice(b";1");
                }
                color(&mut bytes, fg, false)?;
                color(&mut bytes, bg, true)?;
                bytes.push(b'm');
                style = Some(next);
            }
            bytes.extend_from_slice(symbol.as_bytes());
            cursor = Some(index + 1);
        }
        out.write_all(&bytes)?;
        out.flush()?;
        self.previous = Some(frame);
        Ok(())
    }
}
fn color(bytes: &mut Vec<u8>, color: Color, bg: bool) -> io::Result<()> {
    let code = match color {
        Color::Reset => return Ok(()),
        Color::Black => 30,
        Color::White => 97,
        Color::Cyan => 36,
        Color::Magenta => 35,
        Color::Green => 32,
        Color::DarkGray => 90,
        Color::Rgb(r, g, b) => return write!(bytes, ";{};2;{r};{g};{b}", if bg { 48 } else { 38 }),
    };
    write!(bytes, ";{}", code + if bg { 10 } else { 0 })
}
impl Drop for Terminal {
    fn drop(&mut self) {
        // SAFETY: saved was obtained from this descriptor by tcgetattr.
        unsafe {
            tcsetattr(0, 0, &self.saved);
        }
        let mut out = io::stdout().lock();
        if self.previous.as_ref().is_some_and(|p| p.logo.is_some()) {
            drop(out.write_all(super::graphics::DELETE_LOGO));
        }
        if self.previous.as_ref().is_some_and(|p| p.image.is_some()) {
            drop(out.write_all(super::graphics::DELETE));
        }
        drop(out.write_all(b"\x1b[0m\x1b[?1006l\x1b[?1002l\x1b[?25h\x1b[?1049l"));
        drop(out.flush());
    }
}
fn ready(timeout: i32) -> io::Result<bool> {
    let mut fd = PollFd {
        fd: 0,
        events: 1,
        revents: 0,
    };
    // SAFETY: exactly one valid poll descriptor.
    match unsafe { poll(&mut fd, 1, timeout) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Ok(false),
        _ => Ok(true),
    }
}
fn byte() -> io::Result<u8> {
    let mut b = 0;
    // SAFETY: unbuffered input keeps poll and the escape decoder in sync.
    match unsafe { read(0, &mut b, 1) } {
        1 => Ok(b),
        0 => Err(io::ErrorKind::UnexpectedEof.into()),
        _ => Err(io::Error::last_os_error()),
    }
}
fn key() -> io::Result<Option<KeyEvent>> {
    use KeyCode::*;
    let mut modifiers = KeyModifiers::NONE;
    let mut b = byte()?;
    if b == 27 {
        if !ready(35)? {
            return Ok(Some(KeyEvent::new(Esc, modifiers)));
        }
        b = byte()?;
        if matches!(b, b'[' | b'O') {
            let mut seq = Vec::new();
            while seq.len() < 64 && ready(100)? {
                let x = byte()?;
                seq.push(x);
                if (0x40..=0x7e).contains(&x) {
                    break;
                }
            }
            let Some((&last, params)) = seq.split_last() else {
                return Ok(None);
            };
            if params.starts_with(b"<") {
                return Ok(mouse_event(params, last).map(|code| KeyEvent::new(code, modifiers)));
            }
            let text = String::from_utf8_lossy(params);
            let mut parts = text.split(';');
            let first = parts.next().unwrap_or("").parse::<u8>().unwrap_or(0);
            modifiers = KeyModifiers::from_bits(
                parts
                    .next()
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let code = match last {
                b'A' => Up,
                b'B' => Down,
                b'C' => Right,
                b'D' => Left,
                b'H' => Home,
                b'F' => End,
                b'P'..=b'S' => F(last - b'P' + 1),
                b'~' => match first {
                    1 | 7 => Home,
                    4 | 8 => End,
                    3 => Delete,
                    5 => PageUp,
                    6 => PageDown,
                    11..=15 => F(first - 10),
                    17..=21 => F(first - 11),
                    23..=24 => F(first - 12),
                    _ => return Ok(None),
                },
                _ => return Ok(None),
            };
            return Ok(Some(KeyEvent::new(code, modifiers)));
        }
        modifiers = KeyModifiers::ALT;
    }
    let code = match b {
        9 => Tab,
        10 | 13 => Enter,
        8 | 127 => Backspace,
        1..=26 => {
            modifiers = modifiers.union(KeyModifiers::CONTROL);
            Char((b + 96) as char)
        }
        32..=126 => Char(b as char),
        0xc2..=0xf4 => {
            let n = b.leading_ones() as usize;
            let mut bytes = [b; 4];
            for item in &mut bytes[1..n] {
                *item = byte()?;
            }
            let Ok(s) = std::str::from_utf8(&bytes[..n]) else {
                return Ok(None);
            };
            Char(s.chars().next().unwrap())
        }
        _ => return Ok(None),
    };
    Ok(Some(KeyEvent::new(code, modifiers)))
}
pub(crate) fn read_events_with<E>(tx: Sender<UiEvent<E>>) {
    let mut last = size().ok();
    loop {
        let now = size().ok();
        if last != now {
            last = now;
            if tx.send(UiEvent::Resize).is_err() {
                break;
            }
        }
        match ready(80).and_then(|has| if has { key() } else { Ok(None) }) {
            Ok(Some(k)) => {
                if tx.send(UiEvent::Key(k)).is_err() {
                    break;
                }
            }
            Ok(None) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                drop(tx.send(UiEvent::Closed));
                break;
            }
        }
    }
}
