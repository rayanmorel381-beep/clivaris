use crate::services::transport::client::{
    store::Store,
    sync::{safe_path, transfer},
};
use std::{fs, os::unix::fs::symlink, path::PathBuf};

struct Fixture {
    _tmp: crate::runtime::platform::TemporaryDirectory,
    store: Store,
    a: PathBuf,
    b: PathBuf,
    index: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let temp = crate::runtime::platform::TemporaryDirectory::new().unwrap();
        let store = Store::new(temp.path().to_owned());
        let a = temp.path().join("local");
        let b = temp.path().join("remote");
        let index = temp.path().join("state");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("a"), "1").unwrap();
        Self {
            _tmp: temp,
            store,
            a,
            b,
            index,
        }
    }
    fn push(&self) -> crate::runtime::platform::Result<()> {
        transfer(&self.store, &self.a, &self.b, &self.index, false)
    }
}
#[test]
fn roundtrip_without_deletion() {
    let f = Fixture::new();
    f.push().unwrap();
    fs::write(f.b.join("a"), "2").unwrap();
    transfer(&f.store, &f.b, &f.a, &f.index, false).unwrap();
    assert_eq!(fs::read_to_string(f.a.join("a")).unwrap(), "2");
    fs::remove_file(f.a.join("a")).unwrap();
    f.push().unwrap();
    assert!(f.b.join("a").exists());
}
#[test]
fn preview_does_not_write() {
    let f = Fixture::new();
    transfer(&f.store, &f.a, &f.b, &f.index, true).unwrap();
    assert!(!f.index.exists() && !f.b.join("a").exists());
}
#[test]
fn conflict_keeps_destination() {
    let f = Fixture::new();
    f.push().unwrap();
    fs::write(f.a.join("a"), "local").unwrap();
    fs::write(f.b.join("a"), "remote").unwrap();
    assert!(f.push().is_err());
    assert_eq!(fs::read_to_string(f.b.join("a")).unwrap(), "remote");
}
#[test]
fn skip_secrets_links_and_caches() {
    let f = Fixture::new();
    for name in [".env", ".env.local", "a.pem", "id.key"] {
        fs::write(f.a.join(name), "secret").unwrap();
    }
    fs::create_dir(f.a.join(".git")).unwrap();
    fs::write(f.a.join(".git/config"), "secret").unwrap();
    symlink(f.a.join("a"), f.a.join("link")).unwrap();
    f.push().unwrap();
    assert_eq!(fs::read_dir(f.b).unwrap().count(), 1);
}
#[test]
fn reject_symlink_escape() {
    let f = Fixture::new();
    fs::create_dir(f.a.join("dir")).unwrap();
    fs::write(f.a.join("dir/file"), "test").unwrap();
    symlink(f.b.parent().unwrap(), f.b.join("dir")).unwrap();
    assert!(f.push().is_err());
    assert!(!f.b.parent().unwrap().join("file").exists());
}
#[test]
fn paths_allow_spaces_and_reject_parent() {
    let f = Fixture::new();
    fs::create_dir(f.a.join("mon projet-1")).unwrap();
    assert_eq!(
        safe_path(&f.a, "/mon projet-1").unwrap(),
        f.a.join("mon projet-1")
    );
    assert!(safe_path(&f.a, "../../").is_err());
}
#[test]
fn legacy_history_keeps_common_base() {
    let f = Fixture::new();
    fs::write(f.b.join("a"), "1").unwrap();
    fs::write(
        &f.index,
        r#"{"a": "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b"}"#,
    )
    .unwrap();
    fs::write(f.a.join("a"), "new").unwrap();
    f.push().unwrap();
    assert_eq!(fs::read_to_string(f.b.join("a")).unwrap(), "new");
}

#[test]
fn interrupted_copy_keeps_original_and_cleans_stage() {
    use std::io::{self, Read};
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("transfer interrupted"))
        }
    }
    let f = Fixture::new();
    f.push().unwrap();
    let dest = f.b.join("a");
    let stream = b"partial".as_slice().chain(Broken);
    let error = crate::services::transport::client::sync::replace(stream, &dest, "", None, false)
        .unwrap_err();
    assert!(error.to_string().contains("interrupted"));
    assert_eq!(fs::read(&dest).unwrap(), b"1");
    assert_eq!(fs::read_dir(f.b).unwrap().count(), 1);
}
