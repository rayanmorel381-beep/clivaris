use crate::{
    config::Config,
    patch::PatchStore,
    ui::app::{App, LineKind},
};
#[test]
fn command_session_files_and_redo_round_trip() {
    use crate::commands::{app, terminal, Response};
    use std::sync::{Mutex, RwLock};
    let dir = crate::util::TempDir::new();
    let mut plain = App::with_state(dir.path().to_owned(), String::new(), ());
    let patches = RwLock::new(PatchStore::new(dir.path().to_owned()));
    let engine = Mutex::new(crate::permissions::PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap());
    let ctx = app::Context {
        patches: &patches,
        engine: &engine,
        bus: &crate::platform::log_bus(10).unwrap(),
        params: &crate::params::ParamSet::<std::alloc::System>::default(),
        extension: &(),
    };
    let run = |a: &mut App<()>, cmd: &str| match terminal::execute(a, cmd, &ctx, false) {
        Response::Message(m) => m,
        _ => panic!("{cmd}"),
    };
    for cmd in ["/undo", "/revert", "/diff"] {
        assert!(crate::commands::help(&plain.state).contains(cmd));
        let result = run(&mut plain, cmd);
        assert!(!result.is_empty() && !result.contains("Unknown command"));
    }
    let folder = dir.path().join("two words");
    std::fs::create_dir(&folder).unwrap();
    assert!(run(&mut plain, "/cd two words").contains("two words"));
    patches
        .write()
        .unwrap()
        .apply(
            std::path::Path::new("note.txt"),
            "write",
            Some("hello".into()),
        )
        .unwrap();
    for cmd in ["/ls", "/tree", "/find note"] {
        assert!(run(&mut plain, cmd).contains("note.txt"));
    }
    assert_eq!(run(&mut plain, "/read note.txt"), "hello");
    run(&mut plain, "/undo");
    assert!(!folder.join("note.txt").exists());
    run(&mut plain, "/redo");
    assert_eq!(run(&mut plain, "/open note.txt"), "hello");
    run(&mut plain, "/undo");
    std::fs::write(folder.join("note.txt"), "external").unwrap();
    assert!(run(&mut plain, "/redo").contains("changed since undo"));
    assert_eq!(run(&mut plain, "/read note.txt"), "external");
    plain.push(LineKind::User, "bonjour");
    assert!(run(&mut plain, "/export session.json").contains("saved"));
    run(&mut plain, "/reset");
    assert!(plain.lines.is_empty());
    assert!(run(&mut plain, "/import session.json").contains("restored"));
    assert_eq!(run(&mut plain, "/search BONJOUR"), "bonjour");
    assert!(!run(&mut plain, "/save session.json").contains("saved"));
    assert!(run(&mut plain, "/history").contains("/export"));
    assert!(run(&mut plain, "/pwd").ends_with("two words"));
    assert!(run(&mut plain, "/commands").contains("/save"));
    assert!(!run(&mut plain, "/import note.txt").contains("restored"));
    assert_eq!(plain.lines[0].text, "bonjour");
}

#[test]
fn denied_files_are_not_opened_or_exported() {
    use crate::commands::{app, terminal, Response};
    use std::sync::{Mutex, RwLock};
    let dir = crate::util::TempDir::new();
    let mut plain = App::with_state(dir.path().to_owned(), String::new(), ());
    let mut cfg = Config::<std::alloc::System>::default();
    cfg.permissions.read_only.try_push(primaris::scratch::string::Utf8String::try_from_str("private.txt",std::alloc::System).unwrap()).unwrap();
    cfg.permissions.read_only.try_push(primaris::scratch::string::Utf8String::try_from_str("blocked.json",std::alloc::System).unwrap()).unwrap();
    std::fs::write(dir.path().join("private.txt"), "secret value").unwrap();
    let ctx = app::Context {
        patches: &RwLock::new(PatchStore::new(dir.path().to_owned())),
        engine: &Mutex::new(crate::permissions::PermissionEngine::new(&cfg).unwrap()),
        bus: &crate::platform::log_bus(10).unwrap(),
        params: &crate::params::ParamSet::<std::alloc::System>::default(),
        extension: &(),
    };
    for cmd in [
        "/read private.txt",
        "/open private.txt",
        "/export blocked.json",
    ] {
        let Response::Message(m) = terminal::execute(&mut plain, cmd, &ctx, false) else {
            panic!()
        };
        assert!(
            m.contains("read-only") && !m.contains("secret value"),
            "{m}"
        );
    }
    assert!(!dir.path().join("blocked.json").exists());
}

#[test]
fn interactive_dialogs_execute_the_selected_command() {
    use crate::commands::{app, terminal, Response};
    use crate::input::{KeyCode, KeyEvent, KeyModifiers};
    use crate::ui::app::Modal;
    use std::sync::{Mutex, RwLock};
    let dir = crate::util::TempDir::new();
    let mut plain = App::new(dir.path().to_owned(), String::new());
    let patches = RwLock::new(PatchStore::new(dir.path().to_owned()));
    let engine = Mutex::new(crate::permissions::PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap());
    let ctx = app::Context {
        patches: &patches,
        engine: &engine,
        bus: &crate::platform::log_bus(10).unwrap(),
        params: &crate::params::ParamSet::<std::alloc::System>::default(),
        extension: &(),
    };
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    plain.push(LineKind::User, "needle");
    assert!(matches!(terminal::execute(&mut plain, "/search", &ctx, true), Response::View));
    for ch in "needle".chars() {
        plain.handle_key(key(KeyCode::Char(ch)));
    }
    let response = plain.handle_key(key(KeyCode::Enter));
    assert!(matches!(terminal::resolve_modal(&mut plain, response, &ctx), Response::Message(m) if m == "needle"));
    assert!(matches!(plain.modal, Modal::None));
    assert!(matches!(terminal::execute(&mut plain, "/export session.json", &ctx, false), Response::Message(m) if m.contains("saved")));
    plain.lines.clear();
    plain.modal = Modal::Picker {
        items: vec![("other".into(), "absent.json".into()), ("saved".into(), dir.path().join("session.json").to_string_lossy().into_owned())],
        cursor: 0,
        filter: "saved".into(),
    };
    let response = plain.handle_key(key(KeyCode::Enter));
    assert!(matches!(terminal::resolve_modal(&mut plain, response, &ctx), Response::Message(m) if m.contains("restored")));
    assert!(plain.lines.iter().any(|line| line.text == "needle"));
    let file = dir.path().join("tracked.txt");
    patches.write().unwrap().apply(&file, "write", Some("change".into())).unwrap();
    for accepted in [false, true] {
        assert!(matches!(terminal::execute(&mut plain, "/revert", &ctx, true), Response::View));
        assert!(file.exists());
        let response = plain.handle_key(key(KeyCode::Char(if accepted { 'y' } else { 'n' })));
        terminal::resolve_modal(&mut plain, response, &ctx);
        assert_eq!(file.exists(), !accepted);
    }
}
