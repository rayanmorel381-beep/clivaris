mod util;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_clivaris"))
        .env("HOME", home)
        .arg("remote")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn key_is_reused_and_unpair_only_removes_managed_entries() {
    let temp = util::TempDir::new();
    let home = temp.path();
    let key = cli(home, &["key"]);
    assert!(key.status.success(), "{:?}", key.stderr);
    assert_eq!(key.stdout, cli(home, &["key"]).stdout);
    let dir = home.join(".local/share/clivaris/devices/peers/desk");
    fs::create_dir_all(&dir).unwrap();
    let public = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    use omnifile::desktop::json::document::{Encode, Value};
    let allocator = std::alloc::System;
    let mut card = Value::Null;
    for (name,value) in [("id","node-a"),("ip","100.64.1.1"),("key",public),("host",public),("user","local")] {
        card.try_insert(name,value.encode(allocator).unwrap(),allocator).unwrap();
    }
    card.try_insert("port",2222u16.encode(allocator).unwrap(),allocator).unwrap();
    fs::write(dir.join("peer.json"), card.to_string()).unwrap();
    let auth = home.join(".ssh/authorized_keys");
    fs::create_dir(auth.parent().unwrap()).unwrap();
    fs::write(&auth,format!("# unmanaged\nfrom=\"100.64.1.1\",restrict,pty {public} clivaris-f69ac74c35a7390c253e65dcbb82bf3b489fda70b0314f6d825bfd29307c7151:full\n")).unwrap();
    assert_eq!(cli(home, &["peers"]).stdout, b"desk\n");
    assert!(
        String::from_utf8_lossy(&cli(home, &["permissions", "desk"]).stdout).contains(" full ")
    );
    assert!(cli(home, &["unpair", "desk"]).status.success());
    assert_eq!(fs::read(auth).unwrap(), b"# unmanaged\n");
    assert!(!dir.join("peer.json").exists());
    assert!(cli(home, &["peers"]).stdout.is_empty());
}

#[test]
fn malformed_commands_do_not_create_state() {
    let temp = util::TempDir::new();
    for args in [
        &["grant", "missing-role"][..],
        &["open", "--dry-run"],
        &["connect"],
        &["push", "--device"],
        &["invite", "--port", "65536", "card"],
    ] {
        assert!(!cli(temp.path(), args).status.success());
    }
    assert!(cli(temp.path(), &["--help"]).status.success());
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn cli_rename_and_history_keep_peer_data_together() {
    let temp = util::TempDir::new();
    let home = temp.path();
    let dir = home.join(".local/share/clivaris/devices/peers/desk");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("peer.json"), "{}").unwrap();
    fs::write(
        dir.join("transfers.jsonl"),
        "[1,\"pull\",\"my folder\",true]\n",
    )
    .unwrap();
    assert!(cli(home, &["rename", "desk", "office"]).status.success());
    assert_eq!(cli(home, &["peers"]).stdout, b"office\n");
    let output = cli(home, &["transfers", "office"]);
    assert!(output.status.success());
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("office") && report.contains("my folder") && report.contains("completed")
    );
    assert!(!cli(home, &["rename", "office", "../bad"]).status.success());
}

#[test]
fn explicit_remote_help_works_in_a_graphical_environment() {
    let home = util::TempDir::new();
    let output = Command::new(env!("CARGO_BIN_EXE_clivaris"))
        .env("HOME", home.path())
        .env("DISPLAY", ":42")
        .env("PATH", home.path())
        .args(["remote", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Tailscale"));
}

#[test]
fn screen_commands_explain_missing_devices_and_invalid_arguments() {
    let home = util::TempDir::new();
    for cmd in ["control", "screen"] {
        let out = cli(home.path(), &[cmd]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("No devices registered"));
        let out = cli(home.path(), &[cmd, "a", "b", "c"]);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.starts_with("Invalid arguments")
                && error.lines().count() == 1
                && !error.contains("\\n"),
            "{error}"
        );
    }
}
