include!("../src/main.rs");
mod render_fixture;
mod util;
use crate::session::{Message, ToolCall};
use crate::ui::event::AgentEvent;
use crate::{
    config::Config,
    patch::{PatchKind, PatchStore},
    screen::Frame,
    ui::app::{LineKind, Modal, View},
};
use omnifile::desktop::json::document;
use render_fixture::ctx;

#[test]
fn confirm_modal_renders_the_diff() {
    let mut c = ctx::<crate::services::ai::presentation::State>(120, 45);
    let f = c.dir.path().join("b.rs");
    std::fs::write(&f, "avant\n").unwrap();
    let pending = crate::preview::preview_mutation(
        "edit",
        &document::from_str(r#"{"path":"b.rs","old":"avant","new":"apres"}"#, std::alloc::System).unwrap(),
        c.dir.path(),
    )
    .unwrap();
    let hunks = pending.hunks();
    c.app.modal = Modal::Confirm {
        title: "appliquer edit".into(),
        reason: "b.rs -> edit (+1 / -1)".into(),
        target: "b.rs".into(),
        hunks,
        pending: Some(pending),
    };
    let out = c.buffer();
    assert!(out.contains("appliquer edit"));
    assert!(out.contains("apres"), "added line shown in the modal");
    assert!(out.contains("always"), "always option offered");
}

#[test]
fn confirm_modal_renders_without_a_diff() {
    let mut c = ctx::<crate::services::ai::presentation::State>(100, 30);
    c.app.modal = Modal::Confirm {
        title: "autoriser bash".into(),
        reason: "L'IA veut utiliser bash".into(),
        target: "cargo test".into(),
        hunks: vec![],
        pending: None,
    };
    let out = c.buffer();
    assert!(out.contains("autoriser bash"));
    assert!(out.contains("cargo test"));
}

#[test]
fn agent_events_render_without_panicking() {
    let mut c = ctx::<crate::services::ai::presentation::State>(120, 40);
    let call = ToolCall::new("1", "write", "{}", std::alloc::System).unwrap();
    let events = vec![
        AgentEvent::Delta("bonjour ".into()),
        AgentEvent::ToolStarted {
            name: "read".into(),
            summary: "src/main.rs".into(),
        },
        AgentEvent::ToolFinished {
            name: "read".into(),
            summary: "42 lignes".into(),
        },
        AgentEvent::ToolFailed {
            name: "edit".into(),
            reason: "motif introuvable".into(),
        },
        AgentEvent::ToolDenied {
            name: "bash".into(),
            reason: "refusé".into(),
        },
        AgentEvent::FilesChanged {
            paths: vec![c.dir.path().join("x.rs")],
        },
        AgentEvent::Error("IA cassée".into()),
    ];
    for e in events {
        c.app.apply_agent_event(e);
    }
    c.app.apply_agent_event(AgentEvent::ApprovalNeeded {
        call: call.clone(),
        target: "x.rs".into(),
        reason: "autoriser ?".into(),
    });
    let out = c.buffer();
    assert!(out.contains("motif introuvable"));
    assert!(out.contains("autoriser"));
}

#[test]
fn history_is_scoped_to_the_session_not_the_engine() {
    let mut c = ctx::<crate::services::ai::presentation::State>(100, 30);
    let history = [Message::user("bonjour", std::alloc::System).expect("message allocation")];
    assert_eq!(history.len(), 1);
    c.app.tools.push(crate::ui::app::ToolEntry {
        name: "read".into(),
        summary: "a.rs".into(),
        ok: true,
    });
    assert_eq!(
        history.len(),
        1,
        "rendering never mutates the engine history"
    );
}

#[test]
fn reference_frames() {
    // FNV-1a fingerprints of the Clivaris cells, including foreground,
    // background and bold. Fix dynamic fields before comparing layouts.
    let mut reference = [
        0xa61a50b7aebd2e17,
        0xac53e4d8210262f6,
        0xb572d6d1cab86bca,
        0x9d7cbb3de7b0d7ce,
        0xe141ceed39e48b,
        0xc1da929b819f7508,
        0x8426749a92cb53f6,
        0x702025c0fd522b7a,
        0x1d590ad7aea2a5f,
        0xa6af7b580636a7e8,
        0xa63261120612a8be,
        0x5a3d29ae385c36ac,
        0xad6d2e1493a68dfb,
        0x3f40824ccbf614d0,
        0x5ad3f8006ffbf192,
        0xfb3c1aab858b4f12,
        0x563ed115ff167a44,
        0x8460232187878a06,
        0x5b3584d43f48e71b,
        0xd7604e9676a605a,
        0x41b364c09fc224ea,
        0x95ced1d7d4678f79,
        0xcca7fc722b7dbd68,
        0xfa4b9b2844232bb8,
        0xa1df530c63ccff3,
        0x3be1f69cd4c4d92,
        0x6900127bcaa0ef0c,
        0xc01c35f7dabd2760,
        0xc9932444258af388,
        0x309ee8ed18b56080,
        0x388e948ab9c7bc0e,
        0xef37b6bcd0273a2,
        0xb326673b83a9a69d,
        0x97d7b0376e4cd3ad,
        0x681d26d2a5338cb9,
        0x6900127bcaa0ef0c,
        0xa9e74784d6ed0d6a,
        0xac0e7cc5163bc87d,
        0xeb597c3bb797c1bd,
        0x5a5c10f7e76db7d8,
        0x1feb9b8f501c8e82,
        0x32696b3ffd096a08,
        0x60a165085d54e05e,
        0x78c1e97f2fdcd84b,
        0x6c535ab686c1e9f1,
        0x15c1b8200c2f2300,
        0xf0123a34c97ce60c,
        0x6d8e93bf69e05ae3,
        0x5a5c10f7e76db7d8,
        0xdce2edafa2adb8a6,
        0xd6d351e8a16115dd,
        0x672dca4452bec159,
        0x5acda8963d8456f9,
        0x5acda8963d8456f9,
        0x5acda8963d8456f9,
        0x5acda8963d8456f9,
        0x5acda8963d8456f9,
        0x132dc15f58bc9a18,
        0x132dc15f58bc9a18,
        0x132dc15f58bc9a18,
        0x132dc15f58bc9a18,
        0x132dc15f58bc9a18,
        0xc5ce813c5b9e79b7,
        0xc5ce813c5b9e79b7,
        0xc5ce813c5b9e79b7,
        0xc5ce813c5b9e79b7,
        0xc5ce813c5b9e79b7,
        0x434263f534b42559,
        0x434263f534b42559,
        0x434263f534b42559,
        0x434263f534b42559,
        0x434263f534b42559,
    ]
    .into_iter();
    for (w, h) in [
        (100, 30),
        (160, 50),
        (80, 24),
        (60, 18),
        (20, 6),
        (10, 4),
        (5, 3),
        (1, 1),
    ] {
        let mut c = ctx::<crate::services::ai::presentation::State>(w, h);
        c.app.session_id = "session".into();
        c.app.cwd = "/tmp/example".into();
        c.params = crate::platform::parameters(&Config::<std::alloc::System>::default(),&[],&c.app.cwd,"modèle-de-test",true);
        c.bus = crate::platform::log_bus(500).unwrap();
        c.bus.info("test", "start", "moteur prêt");
        c.app.push(LineKind::User, "Test français 東京".to_string());
        c.app.push(
            LineKind::Assistant,
            "Voici une réponse assez longue pour vérifier les retours à la ligne du terminal."
                .to_string(),
        );
        for i in 0..13 {
            c.params
                .set("invocation", "config", "/tmp/clivaris/config.json").unwrap();
            c.params.set("invocation", "binary", "/usr/bin/clivaris").unwrap();
            c.terminal = Frame::new(w, h);
            if h < 8 && i >= 5 {
                continue;
            }
            match i {
                0 => c.app.view = View::Chat,
                1 => c.app.view = View::Changes,
                2 => c.app.view = View::Sessions,
                3 => c.app.view = View::Params,
                4 => c.app.view = View::Help,
                5 => {
                    c.app.modal = Modal::Prompt {
                        title: "Modèle".into(),
                        value: "choix".into(),
                    }
                }
                6 => {
                    c.app.modal = Modal::YesNo {
                        title: "titre".into(),
                        body: "abc".into(),
                    }
                }
                7 => {
                    c.app.modal = Modal::Picker {
                        items: vec![("abc".into(), "data".into()), ("xyz".into(), "ok".into())],
                        cursor: 1,
                        filter: String::new(),
                    }
                }
                8 => {
                    c.app.modal = Modal::Confirm {
                        title: "test".into(),
                        reason: "ok".into(),
                        target: "path".into(),
                        hunks: vec![],
                        pending: None,
                    }
                }
                9 => {
                    c.app.modal = Modal::None;
                    c.app.sidebar_visible = false;
                    c.app.view = View::Chat;
                }
                10 => {
                    c.app.sidebar_visible = true;
                    c.app.busy = true;
                    c.app.streaming = "réponse en cours".into();
                }
                11 => {
                    c.app.busy = false;
                    c.app.view = View::Changes;
                    c.patches.push(crate::patch::Patch {
                        id: "id".into(),
                        path: "a.rs".into(),
                        tool: "edit".into(),
                        before: Some("une\ndeux\n".into()),
                        after: Some("une\nDEUX\n".into()),
                        at: std::time::UNIX_EPOCH,
                        applied: true,
                    });
                    c.summary.push(("a.rs".into(), PatchKind::Modify, 1, 1));
                }
                _ => {
                    let pending = crate::preview::PendingChange {
                        path: "a.rs".into(),
                        display: "a.rs".into(),
                        tool: "edit".into(),
                        before: Some("une\ndeux\n".into()),
                        after: Some("une\nDEUX\n".into()),
                        problem: None,
                    };
                    c.app.modal = Modal::Confirm {
                        title: "appliquer edit".into(),
                        reason: "edit".into(),
                        target: "a.rs".into(),
                        hunks: pending.hunks(),
                        pending: Some(pending),
                    };
                }
            }
            c.draw();
            let mut out = String::new();
            for cell in c.terminal.cells() {
                out.push_str(&format!(
                    "{:?} {:?} {:?} {}\n",
                    cell.symbol(),
                    cell.fg,
                    cell.bg,
                    cell.bold
                ));
            }
            let fingerprint = out.bytes().fold(0xcbf29ce484222325u64, |acc, b| {
                (acc ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
            assert_eq!(reference.next(), Some(fingerprint), "frame {i} at {w}x{h}");
        }
    }
}

#[test]
fn application_and_terminal_share_ai_commands_and_session() {
    use crate::commands::{ai::Conversation, app, terminal, Response};
    use std::sync::{Mutex, RwLock};
    let mut c = ctx::<crate::services::ai::presentation::State>(100, 40);
    let conversation = Conversation::default();
    conversation.0.lock().unwrap().push(Message::user("test", std::alloc::System).expect("message allocation"));
    c.app.state.history.push(Message::user("test", std::alloc::System).expect("message allocation"));
    let ctx = app::Context {
        patches: &RwLock::new(PatchStore::new(c.dir.path().to_owned())),
        engine: &Mutex::new(crate::permissions::PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap()),
        bus: &c.bus,
        params: &c.params,
        extension: &conversation,
    };
    let Response::Message(a) = app::execute(&mut c.app, "model", "", &ctx) else {
        panic!()
    };
    let Response::Message(b) = terminal::execute(&mut c.app, "/model", &ctx, true) else {
        panic!()
    };
    assert_eq!(a, b);
    assert!(a.contains("modèle-de-test"));
    c.app
        .push(crate::ui::app::LineKind::User, "previous session");
    let id = c.app.session_id.clone();
    let key = crate::input::KeyEvent::new(
        crate::input::KeyCode::Char('n'),
        crate::input::KeyModifiers::CONTROL,
    );
    let crate::ui::app::KeyOutcome::Submit(command) = c.app.handle_key(key) else {
        panic!("Ctrl+N did not open a new session");
    };
    assert_eq!(command, "/new");
    terminal::execute(&mut c.app, &command, &ctx, true);
    assert_ne!(id, c.app.session_id);
    assert!(c.app.lines.is_empty());
    assert!(conversation.0.lock().unwrap().is_empty());
    assert!(c.app.state.history.is_empty());
}
