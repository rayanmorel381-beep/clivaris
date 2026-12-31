include!("../src/main.rs");
mod util;
mod workspace_cases;

#[test]
fn preview_preserves_the_original_file() {
    let dir = util::TempDir::new();
    let file = dir.path().join("sample.txt");
    std::fs::write(&file, "before").unwrap();
    let args = omnifile::desktop::json::document::from_str(
        r#"{"path":"sample.txt","old":"before","new":"after"}"#, std::alloc::System,
    )
    .unwrap();
    let change = crate::preview::preview_mutation("edit", &args, dir.path()).unwrap();
    assert!(change.is_valid());
    assert_eq!(change.before.as_deref(), Some("before"));
    assert_eq!(change.after.as_deref(), Some("after"));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "before");
}
