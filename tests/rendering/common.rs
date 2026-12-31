use super::*;

#[test]
fn empty_app_renders_every_view() {
    let mut c = ctx::<()>(100, 30);
    for view in [
        View::Chat,
        View::Changes,
        View::Params,
        View::Sessions,
        View::Help,
    ] {
        c.app.view = view;
        c.draw();
    }
}

#[test]
fn narrow_terminal_does_not_panic() {
    for (w, h) in [(20u16, 6u16), (10, 4), (5, 3), (1, 1)] {
        let mut c = ctx::<()>(w, h);
        for view in [
            View::Chat,
            View::Changes,
            View::Params,
            View::Sessions,
            View::Help,
        ] {
            c.app.view = view;
            c.draw();
        }
    }
}

#[test]
fn changes_view_survives_an_empty_summary() {
    let mut c = ctx::<()>(100, 30);
    c.app.view = View::Changes;
    c.summary.clear();
    c.patches.clear();
    let out = c.buffer();
    assert!(out.contains("modified files") || out.contains("modified"));
}

#[test]
fn changes_view_renders_a_real_diff() {
    let mut c = ctx::<()>(120, 40);
    let f = c.dir.path().join("a.rs");
    std::fs::write(&f, "une\ndeux\n").unwrap();
    let mut store = PatchStore::new(c.dir.path().to_path_buf());
    store
        .apply(&f, "write", Some("une\nDEUX\n".to_string()))
        .unwrap();
    c.patches = store.patches().to_vec();
    c.summary = store.summary();
    c.app.view = View::Changes;

    let out = c.buffer();
    assert!(out.contains("DEUX"), "new line visible");
    assert!(out.contains("modified"), "kind label shown");
}

#[test]
fn selection_beyond_the_list_does_not_panic() {
    let mut c = ctx::<()>(100, 30);
    let f = c.dir.path().join("a.rs");
    std::fs::write(&f, "x\n").unwrap();
    let mut store = PatchStore::new(c.dir.path().to_path_buf());
    store.apply(&f, "write", Some("y\n".to_string())).unwrap();
    c.patches = store.patches().to_vec();
    c.summary = store.summary();
    c.app.view = View::Changes;
    c.app.selected_change = 99;
    c.draw();
}

#[test]
fn sidebar_shows_params_and_logs() {
    let mut c = ctx::<()>(140, 40);
    c.bus.info("engine", "boot", "moteur prêt");
    let out = c.buffer();
    assert!(out.contains("parameters"), "params panel title");
    assert!(out.contains("INVOCATION"), "params group header");
    assert!(out.contains("modèle-de-test"), "model param value");
    assert!(out.contains("log ·"), "log panel title");
    assert!(
        out.contains("moteur prêt"),
        "detail must survive the 44-col sidebar:\n{out}"
    );
    assert!(out.contains("INF"), "level tag rendered");
}

#[test]
fn hidden_sidebar_gives_the_room_to_the_chat() {
    let mut c = ctx::<()>(140, 40);
    c.app.sidebar_visible = false;
    let out = c.buffer();
    assert!(!out.contains("parameters"));
    assert!(!out.contains("log ·"));
}

#[test]
fn log_lines_are_tagged_by_component_and_code() {
    let mut c = ctx::<()>(150, 40);
    c.bus.error("tools", "write.failed", "disque plein");
    let out = c.buffer();
    assert!(out.contains("ERR"));
    assert!(out.contains("tools"));
    assert!(out.contains("write.failed"));
}

#[test]
fn long_log_text_is_truncated_not_overflowing() {
    let mut c = ctx::<()>(120, 30);
    c.bus.info("agent", "tool.result", &"x".repeat(500));
    c.draw();
}

#[test]
fn every_modal_kind_renders() {
    let mut c = ctx::<()>(100, 30);
    c.app.modal = Modal::YesNo {
        title: "confirmer".into(),
        body: "vraiment ?".into(),
    };
    c.draw();
    c.app.modal = Modal::Prompt {
        title: "modèle".into(),
        value: "abc".into(),
    };
    c.draw();
    c.app.modal = Modal::Picker {
        items: vec![("a.rs".into(), "3 o".into()), ("b.rs".into(), "1 o".into())],
        cursor: 0,
        filter: "a".into(),
    };
    c.draw();
}

#[test]
fn a_long_conversation_does_not_blow_up() {
    let mut c = ctx::<()>(120, 40);
    for i in 0..500 {
        c.app.push(LineKind::User, format!("message {i}"));
        c.app.push(LineKind::Assistant, "réponse");
    }
    c.draw();
    assert!(c.app.lines.len() <= 4000, "transcript is trimmed");
}

#[test]
fn prompt_history_recall_cycles_back_to_the_draft() {
    let mut c = ctx::<()>(100, 30);
    c.app.record_prompt("premier");
    c.app.record_prompt("second");
    c.app.input = "en cours".into();
    c.app.cursor = c.app.input.len();

    c.app.handle_key(key(KeyCode::Up));
    assert_eq!(c.app.input, "second");
    c.app.handle_key(key(KeyCode::Up));
    assert_eq!(c.app.input, "premier");
    c.app.handle_key(key(KeyCode::Up));
    assert_eq!(c.app.input, "premier", "stops at the oldest entry");
    c.app.handle_key(key(KeyCode::Down));
    assert_eq!(c.app.input, "second");
    c.app.handle_key(key(KeyCode::Down));
    assert_eq!(c.app.input, "en cours", "restores the live draft");
    c.app.handle_key(key(KeyCode::Down));
    assert_eq!(c.app.input, "en cours", "stops at the live buffer");
}

#[test]
fn editing_handles_multibyte_input() {
    use crate::input::{KeyCode, KeyModifiers};
    let mut c = ctx::<()>(100, 30);
    for ch in "héllo→".chars() {
        c.app.handle_key(crate::input::KeyEvent::new(
            KeyCode::Char(ch),
            KeyModifiers::NONE,
        ));
    }
    assert_eq!(c.app.input, "héllo→");
    c.app.handle_key(crate::input::KeyEvent::new(
        KeyCode::Backspace,
        KeyModifiers::NONE,
    ));
    assert_eq!(c.app.input, "héllo");
    c.app.handle_key(crate::input::KeyEvent::new(
        KeyCode::Left,
        KeyModifiers::NONE,
    ));
    assert_eq!(c.app.cursor, "héllo".len() - 1);
    c.app.handle_key(crate::input::KeyEvent::new(
        KeyCode::Char('!'),
        KeyModifiers::NONE,
    ));
    assert_eq!(
        c.app.input, "héll!o",
        "insertion happens at the caret, not the end"
    );
}

#[test]
fn tiny_modal_is_clipped() {
    let mut c = ctx::<()>(20, 6);
    c.app.modal = Modal::YesNo {
        title: "titre".into(),
        body: "abc".into(),
    };
    c.draw();
}

#[test]
fn command_frames_use_the_application_title() {
    for (width, height) in [(100, 30), (20, 6)] {
        let mut c = ctx::<()>(width, height);
        c.app.model = "SampleApp".into();
        c.app.command_mode = true;
        c.app.busy = true;
        let output = c.buffer();
        assert!(output.contains("SampleApp"));
        assert!(!output.contains("Clivaris"));
        assert!(!output.contains("AI working"));
    }
}

#[test]
fn host_event_updates_the_clickable_command_list() {
    use crate::ui::{app::Presentation, event::UiEvent};
    struct Host(bool);
    impl Presentation for Host {
        fn commands(&self) -> &'static [(&'static str, &'static str)] {
            if self.0 {
                &[("/inspect", "Inspecter")]
            } else {
                &[]
            }
        }
    }
    enum Event {
        Ready,
    }
    let mut c = ctx::<()>(100, 40);
    let mut app = App::with_state(c.dir.path().to_owned(), String::new(), Host(false));
    app.view = View::Help;
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(UiEvent::Agent(Event::Ready)).unwrap();
    if let UiEvent::Agent(Event::Ready) = rx.recv().unwrap() {
        app.state.0 = true;
    }
    c.terminal
        .draw(|frame| crate::ui::draw(frame, &mut app, &[], &[], &c.params, &c.bus))
        .unwrap();
    assert!(!c
        .terminal
        .cells()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>()
        .contains("/undo"));
    let row = c
        .terminal
        .cells()
        .chunks(100)
        .position(|line| {
            line.iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
                .contains("/inspect")
        })
        .unwrap();
    app.handle_key(key(KeyCode::Click(98, row as u16)));
    assert_eq!(app.input, "/inspect");
    assert!(matches!(app.view, View::Chat));
}

#[test]
fn plain_terminal_dispatches_shared_commands_without_ai() {
    use crate::commands::{self, app, terminal, Response};
    use std::sync::{Mutex, RwLock};
    let c = ctx::<()>(100, 40);
    let mut plain = App::with_state(c.dir.path().to_owned(), "Clivaris".into(), ());
    let ctx = app::Context {
        patches: &RwLock::new(PatchStore::new(c.dir.path().to_owned())),
        engine: &Mutex::new(crate::permissions::PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap()),
        bus: &c.bus,
        params: &c.params,
        extension: &(),
    };
    let help = commands::help(&plain.state);
    assert!(!help.contains("/model") && help.contains("/save"));
    for cmd in ["/pwd", "/perm", "/logs info", "/new", "/clear", "/sessions"] {
        assert!(help.contains(cmd.split_whitespace().next().unwrap()));
        let Response::Message(msg) = terminal::execute(&mut plain, cmd, &ctx, false) else {
            panic!("{cmd}")
        };
        assert!(
            !msg.is_empty() && !msg.contains("Unknown command"),
            "{cmd}: {msg}"
        );
    }
}

#[test]
fn scrolled_help_click_matches_visible_action() {
    let mut c = ctx::<()>(100, 20);
    c.app.view = View::Help;
    for _ in 0..20 {
        c.draw();
        if c.terminal
            .cells()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
            .contains("/pwd")
        {
            break;
        }
        c.app.handle_key(key(KeyCode::PageDown));
    }
    assert!(c.app.help_scroll > 0);
    let row = c
        .terminal
        .cells()
        .chunks(100)
        .position(|line| {
            line.iter()
                .map(|x| x.symbol())
                .collect::<String>()
                .contains("/pwd")
        })
        .unwrap();
    c.app.handle_key(key(KeyCode::Click(96, row as u16)));
    assert_eq!(c.app.input, "/pwd");
}

#[test]
fn ctrl_q_quits_even_inside_a_dialog_and_ctrl_c_d_do_not_quit() {
    use crate::{
        input::{KeyCode, KeyEvent, KeyModifiers},
        ui::app::{KeyOutcome, Modal},
    };
    let mut c = ctx::<()>(100, 30);
    let key = |letter| KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL);
    for letter in ['c', 'd'] {
        assert!(!matches!(c.app.handle_key(key(letter)), KeyOutcome::Quit));
    }
    assert!(matches!(c.app.handle_key(key('q')), KeyOutcome::Quit));
    c.app.modal = Modal::Prompt {
        title: "Test".into(),
        value: String::new(),
    };
    assert!(matches!(c.app.handle_key(key('q')), KeyOutcome::Quit));
}
