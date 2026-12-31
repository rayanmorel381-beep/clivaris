use primaris::{scratch::string::Utf8String, GateAllocError, Vector};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Char(char),
    Click(u16, u16),
    Press(u16, u16),
    Drag(u16, u16),
    Release(u16, u16),
    Enter,
    Esc,
    Tab,
    Backspace,
    Delete,
    Home,
    End,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    F(u8),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyModifiers(u8);
impl KeyModifiers {
    pub const NONE: Self = Self(0);
    pub const ALT: Self = Self(2);
    pub const CONTROL: Self = Self(4);
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}
#[derive(Debug, Clone, Copy)]
pub struct KeyEvent {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}
impl KeyEvent {
    pub fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { code, modifiers }
    }
}

pub fn mouse_event(params: &[u8], last: u8) -> Option<KeyCode> {
    let mut fields = core::str::from_utf8(params).ok()?.split(';');
    let kind = match (fields.next()?, last) {
        ("<0", b'M') => KeyCode::Press,
        ("<32", b'M') => KeyCode::Drag,
        ("<0", b'm') => KeyCode::Release,
        _ => return None,
    };
    let x = fields.next()?.parse::<u16>().ok()?.checked_sub(1)?;
    let y = fields.next()?.parse::<u16>().ok()?.checked_sub(1)?;
    fields.next().is_none().then_some(kind(x, y))
}

/// Result of handling one terminal event; the host decides how to wait.
pub enum Flow {
    Wait,
    Poll,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandError {
    UnclosedQuote,
    Allocation(GateAllocError),
}
impl From<GateAllocError> for CommandError {
    fn from(error: GateAllocError) -> Self {
        Self::Allocation(error)
    }
}
pub fn command_words<A: core::alloc::GlobalAlloc + Copy>(
    line: &str,
    allocator: A,
) -> Result<Vector<Utf8String<A>, A>, CommandError> {
    let mut args = Vector::new(allocator);
    let mut word = Utf8String::new(allocator);
    let mut quote = None;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if quote == Some(ch) {
            quote = None;
        } else if ch == '\\'
            && quote != Some('\'')
            && chars
                .peek()
                .is_some_and(|c| c.is_whitespace() || matches!(c, '\\' | '"' | '\''))
        {
            if let Some(next) = chars.next() {
                word.try_push(next)?;
            }
        } else if quote.is_none() && matches!(ch, '\'' | '"') {
            quote = Some(ch);
        } else if quote.is_none() && ch.is_whitespace() {
            if started {
                args.try_push(core::mem::replace(&mut word, Utf8String::new(allocator)))?;
            }
            started = false;
            continue;
        } else {
            word.try_push(ch)?;
        }
        started = true;
    }
    if quote.is_some() {
        return Err(CommandError::UnclosedQuote);
    }
    if started {
        args.try_push(word)?;
    }
    Ok(args)
}

#[test]
fn left_button_reports_press_drag_and_release() {
    assert_eq!(mouse_event(b"<0;1;2", b'M'), Some(KeyCode::Press(0, 1)));
    for packet in [b"<0;0;2", b"<2;1;2", b"<1;1;2"] {
        assert_eq!(mouse_event(packet, b'M'), None);
    }
    assert_eq!(mouse_event(b"<0;1;2", b'm'), Some(KeyCode::Release(0, 1)));
    assert_eq!(mouse_event(b"<32;3;2", b'M'), Some(KeyCode::Drag(2, 1)));
    assert_eq!(mouse_event(b"<64;1;2", b'M'), None);
}

#[test]
fn command_words_preserves_quoted_arguments() {
    let args = command_words(r#"read 'file name' "quoted""#, std::alloc::System).unwrap();
    assert_eq!(args[0].as_str(), "read");
    assert_eq!(args[1].as_str(), "file name");
    assert_eq!(args[2].as_str(), "quoted");
    assert!(matches!(
        command_words("read 'broken", std::alloc::System),
        Err(CommandError::UnclosedQuote)
    ));
}
