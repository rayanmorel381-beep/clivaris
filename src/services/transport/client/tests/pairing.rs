use crate::{
    services::transport::client::{pairing::Card, store::Store},
    services::transport::client::{ssh, tailscale},
};
use omnifile::desktop::json::document::{self, Decode, Encode, Value};
use std::fs;

const PUBLIC: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const CODE: &str = "f69ac74c35a7390c253e65dcbb82bf3b489fda70b0314f6d825bfd29307c7151";
fn card() -> Card {
    Card {
        host: PUBLIC.into(),
        id: "node-a".into(),
        ip: "100.64.1.1".parse().unwrap(),
        key: PUBLIC.into(),
        mobile: false,
        port: 2222,
        user: "local".into(),
    }
}
fn state() -> Value<std::alloc::System> {
    document::from_str::<Value<_>, _>(r#"{"Peer":{"a":{"ID":"node-a","TailscaleIPs":["fd00::1","100.64.1.1"]},"b":{"ID":"node-b","TailscaleIPs":["100.64.1.2"]}}}"#, std::alloc::System).unwrap()
}
fn store() -> (crate::runtime::platform::TemporaryDirectory, Store) {
    let temp = crate::runtime::platform::TemporaryDirectory::new().unwrap();
    let store = Store::new(temp.path().to_owned());
    (temp, store)
}
#[test]
fn legacy_card_and_fingerprint() {
    let (temp, _) = store();
    let path = temp.path().join("card.json");
    fs::write(&path,format!(r#"{{"user": "local", "port": 2222, "key": "{PUBLIC}", "host": "{PUBLIC}", "ip": "100.64.1.1", "id": "node-a"}}"#)).unwrap();
    assert_eq!(Card::read(&path).unwrap().fingerprint(), CODE);
}
#[test]
fn pairing_grants_nothing_and_rejects_duplicates() {
    let (_temp, store) = store();
    store.pair("desk", &card(), &state(), Some(CODE)).unwrap();
    assert_eq!(store.permission(&card()).unwrap(), "none");
    assert!(!store.home.join(".ssh").exists());
    for name in ["desk", "copy"] {
        assert!(store.pair(name, &card(), &state(), Some(CODE)).is_err())
    }
}
#[test]
fn wrong_code_does_not_save_profile() {
    let (_temp, store) = store();
    assert!(store
        .pair("desk", &card(), &state(), Some("wrong"))
        .is_err());
    assert!(store.names().unwrap().is_empty());
}
#[test]
fn changed_peer_rejected() {
    let mut nodes = state();
    *nodes.get_mut("Peer").unwrap().get_mut("a").unwrap().get_mut("TailscaleIPs").unwrap() = document::from_str::<Value<_>, _>(r#"["100.64.1.2"]"#, std::alloc::System).unwrap();
    assert!(tailscale::verify(&card(), &nodes).is_err());
    assert!(tailscale::verify(
        &card(),
        &document::from_str::<Value<_>, _>(r#"{"Peer":null}"#, std::alloc::System).unwrap()
    )
    .is_err());
}
#[test]
fn roles_are_replaced_without_altering_other_lines() {
    let (_temp, s) = store();
    let path = s.home.join(".ssh/authorized_keys");
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(&path, b"# existing\n").unwrap();
    for role in ["read", "write", "terminal", "full"] {
        s.authorize(&card(), Some(role)).unwrap();
        assert_eq!(s.permission(&card()).unwrap(), role);
        let auth = fs::read_to_string(&path).unwrap();
        assert_eq!(auth.matches("clivaris-").count(), 1);
        assert!(auth.contains("from=\"100.64.1.1\",restrict"));
        assert_eq!(auth.contains("sftp-server -R"), role == "read");
        assert_eq!(
            auth.contains("sftp-server"),
            matches!(role, "read" | "write")
        );
        assert_eq!(auth.contains(",pty"), matches!(role, "terminal" | "full"));
    }
    s.authorize(&card(), None).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"# existing\n");
}
#[test]
fn independent_devices() {
    let (_temp, s) = store();
    let mut other = card();
    other.id = "node-b".into();
    other.ip = "100.64.1.2".parse().unwrap();
    other.key = format!("{}B", &PUBLIC[..PUBLIC.len() - 1]);
    other.validate().unwrap();
    for (name, c, role) in [("desk", card(), "read"), ("other", other.clone(), "full")] {
        s.pair(name, &c, &state(), Some(&c.fingerprint())).unwrap();
        s.authorize(&c, Some(role)).unwrap();
    }
    s.authorize(&card(), None).unwrap();
    assert_eq!(s.permission(&other).unwrap(), "full");
    assert_eq!(s.permission(&card()).unwrap(), "none");
}
#[test]
fn pin_host_and_nonstandard_port() {
    let (_temp, s) = store();
    s.pair("desk", &card(), &state(), Some(CODE)).unwrap();
    fs::write(s.key(), "test").unwrap();
    let dir = s.folder("desk").unwrap();
    let opts = ssh::options(&s, &card(), &dir).unwrap();
    assert!(opts.contains(&"StrictHostKeyChecking=yes".into()));
    assert!(opts.contains(&"Port=2222".into()));
    assert_eq!(
        fs::read_to_string(dir.join("known_hosts")).unwrap(),
        format!("[100.64.1.1]:2222 {PUBLIC}\n")
    );
}
#[test]
fn invalid_cards_and_aliases() {
    let (_temp, s) = store();
    for (k, v) in [
        ("user", document::from_str::<Value<_>, _>(r#""root""#, std::alloc::System).unwrap()),
        ("user", document::from_str::<Value<_>, _>(r#""-o""#, std::alloc::System).unwrap()),
        ("ip", document::from_str::<Value<_>, _>(r#""127.0.0.1""#, std::alloc::System).unwrap()),
        ("port", document::from_str::<Value<_>, _>(r#"0"#, std::alloc::System).unwrap()),
        ("key", document::from_str::<Value<_>, _>(r#""invalid""#, std::alloc::System).unwrap()),
    ] {
        let mut data = card().encode(std::alloc::System).unwrap();
        data.try_insert(k,v,std::alloc::System).unwrap();
        assert!(Card::decode(data,std::alloc::System).unwrap().validate().is_err());
    }
    for bad in ["..", "../bad", "/tmp", "a/b", "-o", "a\nb"] {
        assert!(s.folder(bad).is_err());
    }
}
#[test]
fn terminal_and_sudo_target_the_paired_user() {
    for admin in [false, true] {
        let cmd = ssh::shell(&card(), &[], admin);
        let args = cmd.get_args().collect::<Vec<_>>();
        assert_eq!(args[3], "local@100.64.1.1");
        assert_eq!(
            args.last().unwrap().to_str().unwrap(),
            if admin { "sudo -i" } else { "local@100.64.1.1" }
        );
    }
}
#[test]
fn exclusive_device_store() {
    let (_temp, s) = store();
    let lock = s.lock().unwrap();
    assert!(s.lock().is_err());
    drop(lock);
    assert!(s.lock().is_ok());
}

#[test]
fn rename_preserves_device_files_and_transfer_records() {
    let (_temp, store) = store();
    store.pair("desk", &card(), &state(), Some(CODE)).unwrap();
    store
        .record_transfer("desk", "pull", std::path::Path::new("my folder"), true)
        .unwrap();
    let local = store.home.join("Clivaris/desk");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("note"), "kept").unwrap();
    fs::write(store.base.join("active"), "desk").unwrap();
    assert!(store.rename("desk", "../outside").is_err());
    store.rename("desk", "office").unwrap();
    assert_eq!(store.selected(None).unwrap(), "office");
    assert_eq!(store.profile("office").unwrap().fingerprint(), CODE);
    assert_eq!(
        fs::read_to_string(store.home.join("Clivaris/office/note")).unwrap(),
        "kept"
    );
    assert!(
        fs::read_to_string(store.folder("office").unwrap().join("transfers.jsonl"))
            .unwrap()
            .contains("my folder")
    );
}

#[test]
fn screen_rights_are_independent_and_bound_to_the_card() {
    use super::super::screen::*;
    let (_temp, store) = store();
    let peer = card();
    store.pair("desk", &peer, &state(), Some(CODE)).unwrap();
    let status_now = || status(&store, "desk", &peer).unwrap();
    assert_eq!(status_now(), "none");
    assert!(!allowed("full", true));
    assert!(!allowed("none", false));
    grant(&store, "desk", &peer, "control").unwrap();
    assert!(allowed(&status_now(), true) && allowed(&status_now(), false));
    let mut other = card();
    other.id = "node-b".into();
    assert_eq!(status(&store, "desk", &other).unwrap(), "none");
    grant(&store, "desk", &peer, "screen").unwrap();
    assert!(allowed(&status_now(), false) && !allowed(&status_now(), true));
    assert!(run(&store, "share", &["desk".into(), "C-4567".into()])
        .unwrap_err()
        .to_string()
        .contains("not authorized"));
    revoke(&store, "desk").unwrap();
    assert_eq!(status_now(), "none");
    assert!(!store.home.join(".ssh").exists());
    for bad in ["S-22", "C-65536", "Z-1234", "S-host:1234"] {
        assert!(parse(bad).is_err())
    }
    assert_eq!(parse("C-45000").unwrap(), (true, 45000));
}
#[test]
fn mobile_profiles_never_grant_shell_or_files() {
    let (_temp, store) = store();
    let mut peer = card();
    peer.mobile = true;
    peer.key.clear();
    peer.host.clear();
    peer.port = 0;
    peer.validate().unwrap();
    assert!(store.authorize(&peer, Some("full")).is_err());
    assert!(!store.home.join(".ssh").exists());
    peer.mobile = false;
    assert!(peer.validate().is_err());
}

#[test]
fn terminal_android_keeps_the_code_out_of_history_and_requires_confirmation() {
    use super::super::screen::mobile;
    use crate::{
        application::DeviceField,
        input::{KeyCode, KeyEvent, KeyModifiers},
        ui::app::{App, Modal},
    };
    let (_temp, store) = store();
    let mut peer = card();
    peer.mobile = true;
    peer.key.clear();
    peer.host.clear();
    peer.port = 0;
    let dir = store.folder("phone").unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("peer.json"), document::to_vec(&peer,std::alloc::System).unwrap().as_slice()).unwrap();
    let start = || {
        mobile::begin(Store::new(store.home.clone()), "phone", &[], |_, _, _| {
            Ok(None)
        })
        .unwrap()
        .unwrap()
    };
    let mut app = App::with_state(store.home.clone(), String::new(), ());
    app.modal = Modal::Device {
        flow: start(),
        input: Default::default(),
    };
    let press = |app: &mut App<()>, code| {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    };
    for c in "45678".chars() {
        press(&mut app, KeyCode::Char(c))
    }
    press(&mut app, KeyCode::Enter);
    for c in "123456".chars() {
        press(&mut app, KeyCode::Char(c))
    }
    assert!(
        matches!(&app.modal,Modal::Device{flow,input} if flow.question().2==DeviceField::Pairing && input.masked()=="••••••")
    );
    press(&mut app, KeyCode::Esc);
    assert!(matches!(app.modal, Modal::None));
    assert!(app.prompt_history.is_empty() && app.input.is_empty());
    assert!(app.lines.iter().all(|line| !line.text.contains("123456")));
    let mut flow = start();
    assert!(flow.submit("65536").is_err());
    assert!(!flow.submit("").unwrap());
    assert!(!flow.submit("45000").unwrap());
    assert!(flow.question().2 == DeviceField::Confirm);
    app.modal = Modal::Device {
        flow,
        input: Default::default(),
    };
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.modal, Modal::Device { .. }));
    press(&mut app, KeyCode::Char('n'));
    assert!(matches!(app.modal, Modal::None));
}

#[test]
fn phone_reconnect_is_scoped_to_the_paired_profile() {
    use super::super::screen::{mobile, reconnect};
    use crate::application::DeviceField;
    let (_temp, store) = store();
    let mut peer = card();
    peer.mobile = true;
    peer.key.clear();
    peer.host.clear();
    peer.port = 0;
    let dir = store.folder("phone").unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("peer.json"), document::to_vec(&peer,std::alloc::System).unwrap().as_slice()).unwrap();
    let open = |port| {
        mobile::begin(Store::new(store.home.clone()), "phone", &[], |_, _, _| {
            Ok(port)
        })
        .unwrap()
        .unwrap()
        .question()
        .2
    };
    assert!(open(None) == DeviceField::Pairing);
    reconnect::save(
        &store,
        "phone",
        &peer,
        None,
        Some("Successfully paired [guid=adb-xyz]"),
    )
    .unwrap();
    reconnect::save(&store, "phone", &peer, Some(37123), None).unwrap();
    let details: Value<_> = document::from_slice(&fs::read(dir.join("phone.json")).unwrap(),std::alloc::System).unwrap();
    assert_eq!(details.get("port").and_then(Value::as_u64), Some(37123));
    assert_eq!(details.get("guid").and_then(Value::as_str), Some("adb-xyz"));
    assert!(open(None) == DeviceField::Port);
    assert!(open(Some(37123)) == DeviceField::Confirm);
    peer.id = "node-b".into();
    fs::write(dir.join("peer.json"), document::to_vec(&peer,std::alloc::System).unwrap().as_slice()).unwrap();
    assert!(open(None) == DeviceField::Pairing);
}

#[test]
fn phone_reconnect_uses_only_the_matching_connection_service() {
    use super::super::screen::reconnect::{announced, resolve};
    let ip = "100.64.0.8".parse().unwrap();
    let services="adb-xyz _adb-tls-pairing._tcp 100.64.0.8:39876\nadb-other _adb-tls-connect._tcp 192.168.1.9:42123\nadb-xyz _adb-tls-connect._tcp. 192.168.1.8:44999";
    assert_eq!(announced(services, ip, None), None);
    assert_eq!(announced(services, ip, Some("adb-xyz")), Some(44999));
    assert_eq!(
        resolve(
            ip,
            "100.64.0.8:34321 device",
            Some(37123),
            || panic!(),
            |_| panic!()
        ),
        Some(34321)
    );
    assert_eq!(
        resolve(ip, "", Some(37123), || panic!(), |p| p == 37123),
        Some(37123)
    );
    let mut tried = vec![];
    assert_eq!(
        resolve(
            ip,
            "100.64.0.8:37123 offline",
            Some(37123),
            || Some(44999),
            |p| {
                tried.push(p);
                p == 44999
            }
        ),
        Some(44999)
    );
    assert_eq!(tried, [37123, 44999]);
    assert_eq!(
        resolve(
            ip,
            "100.64.0.8:34321 unauthorized",
            None,
            || None,
            |_| panic!()
        ),
        None
    );
}

#[test]
fn screen_commands_select_only_an_unambiguous_device_and_preserve_mode() {
    use super::super::screen::mobile;
    use crate::application::DeviceField;
    let (_temp, store) = store();
    let mut peer = card();
    peer.mobile = true;
    peer.key.clear();
    peer.host.clear();
    peer.port = 0;
    let register = |name| {
        let dir = store.folder(name).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("peer.json"), document::to_vec(&peer,std::alloc::System).unwrap().as_slice()).unwrap();
    };
    register("phone");
    for action in ["screen", "control"] {
        let flow = mobile::begin(Store::new(store.home.clone()), action, &[], |_, name, _| {
            assert_eq!(name, "phone");
            Ok(Some(45678))
        })
        .unwrap()
        .unwrap();
        let (_, prompt, field) = flow.question();
        assert!(matches!(field, DeviceField::Confirm));
        assert_eq!(prompt.contains("without controlling"), action == "screen");
    }
    register("second");
    assert!(mobile::begin(
        Store::new(store.home.clone()),
        "control",
        &[],
        |_, _, _| panic!()
    )
    .is_err());
}

#[test]
fn avahi_recovers_a_rotated_phone_port_without_selecting_another_host() {
    use super::super::screen::reconnect::{avahi_port, resolve, single_host};
    let host: &[u8] = b"\x0a\x09\x0a\x07adb-xyz";
    let guid = single_host(host).unwrap();
    assert_eq!(single_host(&[host, host].concat()), None);
    assert_eq!(single_host(&host[..8]), None);
    let reply = r#"{"data":[2,0,"adb-xyz","_adb-tls-connect._tcp","local","Android.local",0,"192.168.1.15",40509,[],5]}"#;
    assert_eq!(avahi_port(reply, "adb-other"), None);
    assert_eq!(avahi_port(&reply.replace("connect", "pairing"), guid), None);
    assert_eq!(avahi_port(&reply.replace("40509", "70000"), guid), None);
    assert_eq!(
        resolve(
            "100.64.0.8".parse().unwrap(),
            "",
            Some(46195),
            || avahi_port(reply, guid),
            |p| p == 40509
        ),
        Some(40509)
    );
}
