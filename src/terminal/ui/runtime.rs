use crate::screen::Frame;
use crate::ui::event::UiEvent;
use std::io::{self, BufRead, IsTerminal};
use std::sync::mpsc;

use clivaris::terminal::input::Flow;

/// Run with the active profile's event type, keeping existing callers type-inferred.
pub fn run<S>(
    state: S,
    channel: (mpsc::Sender<UiEvent>, mpsc::Receiver<UiEvent>),
    draw_frame: impl FnMut(&mut S, &mut Frame),
    handle: impl FnMut(&mut S, UiEvent) -> io::Result<Flow>,
) -> io::Result<()> {
    run_with_events(state, channel, draw_frame, handle)
}

/// The host owns its state and sends its own events alongside keyboard input.
pub fn run_with_events<S, E: Send + 'static>(
    mut state: S,
    (tx, rx): (mpsc::Sender<UiEvent<E>>, mpsc::Receiver<UiEvent<E>>),
    mut draw_frame: impl FnMut(&mut S, &mut Frame),
    mut handle: impl FnMut(&mut S, UiEvent<E>) -> io::Result<Flow>,
) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        for line in io::stdin().lock().lines() {
            if matches!(handle(&mut state, UiEvent::Paste(line?))?, Flow::Quit) {
                break;
            }
        }
        return Ok(());
    }
    let mut terminal = crate::terminal::console::Terminal::open()?;
    std::thread::spawn(move || crate::terminal::console::read_events_with(tx));
    let mut flow = Flow::Wait;
    let mut selecting = false;
    let mut selection = Selection::default();
    loop {
        terminal.draw(|frame| {
            draw_frame(&mut state, frame);
            selection.draw(frame);
            if selecting {
                use crate::screen::{Color, Paragraph, Rect, Style};
                frame.render_widget(
                    Paragraph::new(" Text selection · F2 to restore clicks ")
                        .style(Style::default().fg(Color::Black).bg(Color::Green)),
                    Rect {
                        height: 1,
                        ..frame.area()
                    },
                );
            }
        })?;
        let mut event = match flow {
            Flow::Poll => match rx.recv_timeout(std::time::Duration::from_millis(32)) {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => UiEvent::Tick,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            },
            Flow::Wait => match rx.recv() {
                Ok(event) => event,
                Err(mpsc::RecvError) => return Ok(()),
            },
            Flow::Quit => return Ok(()),
        };
        if matches!(event, UiEvent::Resize | UiEvent::Paste(_)) {
            selection = Selection::default();
        }
        if let UiEvent::Key(ref mut key) = event {
            let Some(code) = selection.pointer(key.code) else {
                continue;
            };
            key.code = code;
            if selection.end.is_some()
                && code == KeyCode::Char('c')
                && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                selection.notice = Some(if copy_text(&selection.text) {
                    " Copied · Esc clear "
                } else {
                    " Copy unavailable · F2 for native selection "
                });
                continue;
            }
            let clear = selection.end.is_some() && code == KeyCode::Esc;
            selection = Selection::default();
            if clear {
                continue;
            }
        }
        if matches!(&event,UiEvent::Key(k) if k.code==crate::input::KeyCode::F(2)) {
            selecting = !selecting;
            terminal.mouse_capture(!selecting)?;
            continue;
        }
        if matches!(event, UiEvent::Closed) {
            return Ok(());
        }
        flow = handle(&mut state, event)?;
        if matches!(flow, Flow::Quit) {
            return Ok(());
        }
    }
}

use crate::input::{KeyCode, KeyModifiers};
#[derive(Default)]
struct Selection {
    anchor: Option<(u16, u16)>,
    end: Option<(u16, u16)>,
    pressed: bool,
    text: String,
    notice: Option<&'static str>,
}

impl Selection {
    fn pointer(&mut self, code: KeyCode) -> Option<KeyCode> {
        use KeyCode::*;
        match code {
            Press(x, y) => {
                *self = Self {
                    anchor: Some((x, y)),
                    pressed: true,
                    ..Self::default()
                };
            }
            Drag(x, y) | Release(x, y) if self.pressed => {
                let point = (x, y);
                self.pressed = matches!(code, Drag(..));
                if self.anchor != Some(point) || self.end.is_some() {
                    self.end = Some(point);
                } else if !self.pressed {
                    *self = Self::default();
                    return Some(Click(x, y));
                }
            }
            Release(..) | Drag(..) => (),
            _ => return Some(code),
        }
        None
    }
    fn draw(&mut self, frame: &mut Frame) {
        use crate::screen::{Color, Style};
        if let (Some(a), Some(b)) = (self.anchor, self.end) {
            self.text = frame.highlight(a, b);
            let last = frame.area().height.saturating_sub(1);
            let y = if a.1.min(b.1) > 0 {
                0
            } else if a.1.max(b.1) < last {
                last
            } else {
                return;
            };
            frame.render_widget(
                crate::screen::Paragraph::new(self.notice.unwrap_or(" Ctrl+C copy · Esc clear "))
                    .style(Style::default().fg(Color::Black).bg(Color::Green)),
                crate::screen::Rect {
                    y,
                    height: 1,
                    ..frame.area()
                },
            );
        }
    }
}

fn copy_text(text: &str) -> bool {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    if text.is_empty() {
        return false;
    }
    for (program, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard", "-in"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
    ] {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|s| s.success()) && written {
            return true;
        }
    }
    false
}

#[test]
fn dragging_selects_text_without_triggering_clicks() {
    use crate::screen::Style;
    use KeyCode::*;
    let mut s = Selection::default();
    assert_eq!(s.pointer(Press(3, 1)), None);
    assert_eq!(s.pointer(Release(3, 1)), Some(Click(3, 1)));
    assert_eq!(s.pointer(Press(2, 2)), None);
    assert_eq!(s.pointer(Drag(1, 1)), None);
    assert_eq!(s.pointer(Release(1, 1)), None);
    let mut frame = Frame::new(30, 4);
    for (y, line) in [(1, "/écran"), (2, "abcde")] {
        for (x, c) in line.chars().enumerate() {
            frame.put(x as u16, y, &c.to_string(), Style::default());
        }
    }
    s.draw(&mut frame);
    assert_eq!(s.text, "écran\nabc");
    assert_eq!(s.pointer(Press(1, 1)), None);
    assert_eq!(s.pointer(Drag(2, 1)), None);
    assert_eq!(s.pointer(Release(1, 1)), None);
    assert_eq!(s.pointer(Release(1, 1)), None);
}
