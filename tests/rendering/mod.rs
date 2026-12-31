use crate::render_fixture::ctx;
use crate::{
    config::Config,
    input::KeyCode,
    patch::PatchStore,
    ui::app::{App, LineKind, Modal, Presentation, View},
};
fn key(code: crate::input::KeyCode) -> crate::input::KeyEvent {
    crate::input::KeyEvent::new(code, crate::input::KeyModifiers::NONE)
}

mod brand;
mod common;
mod pointer;

#[test]
fn streaming_output_is_visible_while_generating() {
    let mut c = ctx::<()>(120, 30);
    c.app.busy = true;
    c.app.streaming = "je analyse le fichier".into();
    let out = c.buffer();
    assert!(out.contains("je analyse le fichier"));
    if !Presentation::plain_console(&c.app.state) {
        assert!(out.contains("AI working"), "busy placeholder shown");
    } else {
        assert!(out.contains("Running") && !out.contains("AI working"));
    }
}
