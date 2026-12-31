use crate::{
    application::{DeviceField, DeviceFlow},
    input::{KeyCode, KeyEvent, KeyModifiers},
};

#[derive(Default)]
pub struct DeviceInput {
    pub(crate) port: String,
    code: String,
    pub(crate) secret: bool,
    pub(crate) selected: bool,
    pub(crate) error: String,
}

impl DeviceInput {
    pub(crate) fn masked(&self) -> String {
        "•".repeat(self.code.len())
    }
    pub(crate) fn focus(&mut self, secret: bool) {
        self.secret = secret;
        self.selected = if secret {
            !self.code.is_empty()
        } else {
            !self.port.is_empty()
        };
    }
    pub(super) fn handle(
        &mut self,
        flow: &mut dyn DeviceFlow,
        key: KeyEvent,
    ) -> Option<&'static str> {
        use KeyCode::*;
        let kind = flow.question().2;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let pairing = kind == DeviceField::Pairing;
        let confirm = kind == DeviceField::Confirm;
        if key.code == Esc
            || ctrl && matches!(key.code, Char('c' | 'd'))
            || confirm && matches!(key.code, Char('n' | 'N'))
        {
            return Some("Phone session cancelled");
        }
        if pairing && matches!(key.code, Tab | Up | Down) {
            self.focus(!self.secret);
            return None;
        }
        let skip = pairing && matches!(key.code, Char('s' | 'S')) && !ctrl;
        let submit = if confirm {
            matches!(key.code, Char('y' | 'Y'))
        } else {
            key.code == Enter || skip
        };
        if submit {
            self.error.clear();
            if pairing && !skip {
                if self.port.is_empty() {
                    self.focus(false);
                    self.error = "Enter the pairing port or choose Already paired.".into();
                    return None;
                }
                if self.code.len() != 6 {
                    self.focus(true);
                    if !self.code.is_empty() {
                        self.error = "Enter all six digits of the pairing code.".into();
                    }
                    return None;
                }
            }
            let result = if skip {
                flow.submit("")
            } else if kind == DeviceField::Secret {
                flow.submit(&self.code)
            } else if pairing {
                flow.submit(&self.port)
                    .and_then(|_| flow.submit(&self.code))
            } else {
                flow.submit(&self.port)
            };
            match result {
                Ok(true) => return Some("Phone session ended"),
                Ok(false) => *self = Self::default(),
                Err(e) => {
                    self.code.clear();
                    self.focus(flow.question().2 == DeviceField::Secret);
                    self.error = e.to_string();
                }
            }
            return None;
        }
        if confirm {
            return None;
        }
        let secret = kind == DeviceField::Secret || pairing && self.secret;
        let value = if secret {
            &mut self.code
        } else {
            &mut self.port
        };
        match key.code {
            Char('a') if ctrl => self.selected = true,
            Backspace | Delete => {
                if self.selected {
                    value.clear()
                } else {
                    value.pop();
                }
                self.selected = false;
                self.error.clear();
            }
            Char(c) if c.is_ascii_digit() && !ctrl => {
                if self.selected {
                    value.clear();
                    self.selected = false;
                }
                self.error.clear();
                if value.len() < 6 {
                    value.push(c)
                }
                if !secret && value.len() > 5 {
                    if pairing && self.code.is_empty() {
                        self.code = std::mem::take(&mut self.port);
                        self.error =
                            "Six digits moved to Pairing code. Enter the port after the colon."
                                .into();
                    } else {
                        self.port.clear();
                        self.error =
                            "A port has at most five digits. Use the number after the colon."
                                .into();
                    }
                }
            }
            _ => (),
        }
        None
    }
}

#[test]
fn pairing_keeps_six_digits_separate_from_ports() {
    struct Mock;
    impl DeviceFlow for Mock {
        fn question(&self) -> (String, &'static str, DeviceField) {
            (String::new(), "", DeviceField::Pairing)
        }
        fn submit(&mut self, _: &str) -> crate::runtime::platform::Result<bool> {
            panic!("no submission expected")
        }
    }
    let mut input = DeviceInput::default();
    for c in "012345".chars() {
        input.handle(
            &mut Mock,
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
        );
    }
    assert!(input.port.is_empty());
    assert_eq!(input.masked(), "••••••");
    input.focus(true);
    input.handle(
        &mut Mock,
        KeyEvent::new(KeyCode::Char('7'), KeyModifiers::NONE),
    );
    assert_eq!(input.masked(), "•");
    input.handle(&mut Mock, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert!(!input.secret);
}
