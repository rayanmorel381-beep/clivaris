use clivaris::{
    runtime::config::Config,
    workspace::permissions::{glob_match, Decision, PermissionEngine},
};

#[test]
fn long_session_paths_keep_read_only_rules() {
    let base = "projects/renderer/".repeat(32);
    let policy = PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap();
    assert!(matches!(
        policy.evaluate("write", &format!("{base}session.txt")).unwrap(),
        Decision::Ask { .. }
    ));
    assert!(matches!(
        policy.evaluate("write", &format!("{base}.git/config")).unwrap(),
        Decision::Deny(_)
    ));
    assert!(glob_match("**/a/**/b/**", &format!("{base}a/{base}b/file"), std::alloc::System).unwrap());
}

#[test]
fn glob_basics() {
    assert!(glob_match("**/*.rs", "src/main.rs", std::alloc::System).unwrap());
    assert!(glob_match("**/*.rs", "a/b/c/deep.rs", std::alloc::System).unwrap());
    assert!(!glob_match("**/*.rs", "src/main.txt", std::alloc::System).unwrap());
    assert!(glob_match("*.txt", "notes.txt", std::alloc::System).unwrap());
    assert!(!glob_match("*.txt", "dir/notes.txt", std::alloc::System).unwrap());
    assert!(glob_match("**/target/**", "backend/target/debug/x", std::alloc::System).unwrap());
    assert!(glob_match("*.{rs,toml}", "Cargo.toml", std::alloc::System).unwrap());
    assert!(!glob_match("*.{rs,toml}", "main.txt", std::alloc::System).unwrap());
}

#[test]
fn read_only_is_enforced() {
    let cfg = Config::<std::alloc::System>::default();
    let eng = PermissionEngine::new(&cfg).unwrap();
    assert!(matches!(
        eng.evaluate("read", "src/main.rs").unwrap(),
        Decision::Allow
    ));
    assert!(matches!(eng.evaluate("edit", ".env").unwrap(), Decision::Deny(_)));
    assert!(matches!(
        eng.evaluate("edit", "node_modules/x/y.js").unwrap(),
        Decision::Deny(_)
    ));
}

#[test]
fn write_asks_by_default() {
    let cfg = Config::<std::alloc::System>::default();
    let eng = PermissionEngine::new(&cfg).unwrap();
    assert!(matches!(
        eng.evaluate("write", "src/main.rs").unwrap(),
        Decision::Ask { .. }
    ));
}

#[test]
fn session_grant_persists() {
    let mut eng = PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap();
    assert!(matches!(
        eng.evaluate("write", "a.rs").unwrap(),
        Decision::Ask { .. }
    ));
    eng.remember("write", "a.rs", true).unwrap();
    assert_eq!(eng.evaluate("write", "a.rs").unwrap(), Decision::Allow);
    assert!(matches!(
        eng.evaluate("write", "b.rs").unwrap(),
        Decision::Ask { .. }
    ));
    eng.revoke(Some("write"), None);
    assert!(matches!(
        eng.evaluate("write", "a.rs").unwrap(),
        Decision::Ask { .. }
    ));
}
