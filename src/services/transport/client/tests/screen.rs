use super::super::{
    screen::{auth, backend},
    store::Store,
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn sockets() -> (TcpStream, TcpStream) {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    (a, l.accept().unwrap().0)
}
#[test]
fn mutual_screen_signatures_bind_roles_keys_and_mode() {
    let home = crate::runtime::platform::TemporaryDirectory::new().unwrap();
    let a = Store::new(home.path().join("a"));
    let b = Store::new(home.path().join("b"));
    let _a = a.lock().unwrap();
    let _b = b.lock().unwrap();
    let ka = a.public_key().unwrap();
    let kb = b.public_key().unwrap();
    for (role, control, key, expected) in [
        (false, true, &kb, (true, true)),
        (false, false, &kb, (false, false)),
        (true, true, &kb, (false, false)),
        (false, true, &ka, (false, true)),
    ] {
        let (x, y) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut x = std::fs::File::from(std::os::fd::OwnedFd::from(x));
        let mut y = std::fs::File::from(std::os::fd::OwnedFd::from(y));
        thread::scope(|scope| {
            let task = scope.spawn(|| auth::verify(&mut x, &a, key, true, true).is_ok());
            let peer = auth::verify(&mut y, &b, &ka, role, control).is_ok();
            assert_eq!((task.join().unwrap(), peer), expected);
        });
    }
}

#[test]
#[ignore = "Requires isolated Xvfb, TigerVNC, xinput and Zenity"]
fn virtual_screen() {
    assert_eq!(std::env::var("CLIVARIS_TEST_XVFB").as_deref(), Ok("1"));
    for control in [false, true] {
        let (host, mut client) = sockets();
        client
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let task =
            thread::spawn(move || backend::session(host, true, control, "Test Xvfb", || Ok(())));
        let mut version = [0; 12];
        client.read_exact(&mut version).unwrap();
        assert_eq!(&version, b"RFB 003.008\n");
        client.write_all(&version).unwrap();
        let mut types = [0; 2];
        client.read_exact(&mut types).unwrap();
        assert_eq!(types, [1, 1]);
        client.write_all(&[1, 1]).unwrap();
        let mut init = [0; 28];
        client.read_exact(&mut init).unwrap();
        assert_eq!(&init[..4], &[0; 4]);
        let state = |device: &str| {
            Command::new("xinput")
                .args(["query-state", device])
                .output()
                .unwrap()
                .stdout
        };
        let pointer = || state("Virtual core XTEST pointer");
        let keyboard = || state("Virtual core XTEST keyboard");
        let keys = keyboard();
        assert!(!keys.is_empty());
        let before = pointer();
        assert!(!before.is_empty());
        client.write_all(&[5, 0, 0, 45, 0, 79]).unwrap();
        client.write_all(&[4, 1, 0, 0, 0, 0, 0, 97]).unwrap();
        thread::sleep(Duration::from_millis(350));
        assert_eq!(keys != keyboard(), control);
        client.write_all(&[4, 0, 0, 0, 0, 0, 0, 97]).unwrap();
        assert_eq!(before != pointer(), control);
        drop(client);
        task.join().unwrap().unwrap();
    }
    let (host, viewer) = sockets();
    let start = Instant::now();
    let task = thread::spawn(move || backend::session(host, true, false, "Test Xvfb", || Ok(())));
    let result = backend::session(viewer, false, false, "", || {
        if start.elapsed() >= Duration::from_secs(3) {
            return Err(std::io::Error::other("stop").into());
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err().to_string(), "stop");
    task.join().unwrap().unwrap();
}

#[test]
fn android_requires_the_authorized_tailnet_endpoint() {
    use super::super::screen::mobile::authorized;
    let ip = "100.64.0.8".parse().unwrap();
    let devices="List of devices attached\n100.64.0.7:33000 device\n100.64.0.8:33001 unauthorized\n100.64.0.8:33002 offline\nusb-device device";
    assert!(authorized(devices, ip, None).is_err());
    let one = format!("{devices}\n100.64.0.8:33003 device");
    assert_eq!(authorized(&one, ip, None).unwrap().port(), 33003);
    assert!(authorized(&one, ip, Some(33001)).is_err());
    let two = format!("{one}\n100.64.0.8:33004 device");
    assert!(authorized(&two, ip, None).is_err());
    assert_eq!(authorized(&two, ip, Some(33004)).unwrap().port(), 33004);
}
#[test]
fn browser_assets_exclude_files_outside_novnc() {
    use super::super::screen::browser::asset;
    for path in [
        "/core/../private.js",
        "//core/foo.js",
        "/etc/passwd",
        "/vendor/x.txt",
    ] {
        assert!(asset(path, true).is_err())
    }
    let page = String::from_utf8(asset("/", false).unwrap().1).unwrap();
    assert!(page.contains("control=false"));
}
#[test]
#[ignore = "Requires local sockets"]
fn browser_stream_checks_code_origin_and_stop() {
    use super::super::screen::browser::{relay, request};
    use std::os::unix::net::UnixStream;

    for (pin, origin, ok) in [
        ("wrong", true, false),
        ("valid", false, false),
        ("valid", true, true),
    ] {
        let (server, mut client) = sockets();
        let host = server.local_addr().unwrap().to_string();
        let origin_header = if origin {
            format!("Origin: http://{host}\r\n")
        } else {
            String::new()
        };
        write!(client,"GET /session/{pin} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{origin_header}\r\n").unwrap();
        let task = thread::spawn(move || {
            let result = request(server, &host, "valid", false);
            if !ok {
                assert!(result.is_err());
                return;
            }
            let ws = result.unwrap().unwrap();
            let (local, mut rfb) = UnixStream::pair().unwrap();
            rfb.write_all(b"RFB 003.008\n").unwrap();
            let start = Instant::now();
            relay(ws, local, &mut || {
                Ok(start.elapsed() < Duration::from_millis(450))
            })
            .unwrap();
            let mut data = [0; 3];
            rfb.read_exact(&mut data).unwrap();
            assert_eq!(&data, b"ack");
        });
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut response = Vec::new();
        let upgraded = loop {
            let mut byte = [0];
            if client.read_exact(&mut byte).is_err() {
                break false;
            }
            response.push(byte[0]);
            if response.ends_with(b"\r\n\r\n") {
                break response.starts_with(b"HTTP/1.1 101 ");
            }
            assert!(response.len() < 8192);
        };
        assert_eq!(upgraded, ok);
        if upgraded {
            let header = String::from_utf8(response).unwrap();
            assert!(header.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
            let mut frame = [0u8; 2];
            client.read_exact(&mut frame).unwrap();
            assert_eq!(frame, [0x82, 12]);
            let mut data = [0u8; 12];
            client.read_exact(&mut data).unwrap();
            assert_eq!(&data, b"RFB 003.008\n");
            let mask = [0x12, 0x34, 0x56, 0x78];
            let encoded: Vec<u8> = b"ack"
                .iter()
                .enumerate()
                .map(|(i, b)| *b ^ mask[i % 4])
                .collect();
            client.write_all(&[0x82, 0x83]).unwrap();
            client.write_all(&mask).unwrap();
            client.write_all(&encoded).unwrap();
            let mut end = [0u8; 1];
            assert!(matches!(client.read(&mut end), Ok(0) | Err(_)));
        }
        task.join().unwrap();
    }
}

#[test]
fn usb_only_selects_authorized_physical_devices() {
    use super::super::screen::usb::select;
    let network="100.64.1.1:41200 device transport_id:2\nemulator-5554 device transport_id:3\nadb-abc._adb-tls-connect._tcp device transport_id:4";
    assert!(select(network, None, None).is_err());
    assert!(select("A unauthorized usb:1-2 transport_id:2", None, None).is_err());
    assert!(select("A offline usb:1-2 transport_id:2", None, None).is_err());
    let one = format!("{network}\nA device usb:1-2 model:Galaxy_A13 transport_id:5");
    let a = select(&one, None, None).unwrap();
    assert_eq!(a.serial, "A");
    assert_ne!(
        a,
        select(&one.replace("transport_id:5", "transport_id:7"), None, None).unwrap()
    );
    let two = format!("{one}\nB device usb:2-1 transport_id:6");
    assert!(select(&two, None, None).is_err());
    assert_eq!(select(&two, Some("B"), None).unwrap().serial, "B");
    assert!(select(&two, Some("Z"), None).is_err());
    let libusb = "A device model:Phone transport_id:8";
    assert!(select(libusb, None, None).is_err());
    assert_eq!(select(libusb, None, Some("A")).unwrap().serial, "A");
}
