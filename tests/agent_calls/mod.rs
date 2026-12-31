use clivaris::services::ai::agent::calls::parse_call;

#[test]
fn parses_plain_json_call() {
    let (n, a) = parse_call(
        r#"{"tool":"read","args":{"path":"a.rs"}}"#,
        std::alloc::System,
    )
    .unwrap();
    assert_eq!(n.as_str(), "read");
    assert_eq!(a.get("path").and_then(|v| v.as_str()), Some("a.rs"));
}

#[test]
fn parses_fenced_json() {
    let (n, _) = parse_call("Voici:\n```json\n{\"tool\":\"edit\",\"args\":{\"path\":\"x\",\"old\":\"a\",\"new\":\"b\"}}\n```\n", std::alloc::System).unwrap();
    assert_eq!(n.as_str(), "edit");
}

#[test]
fn parses_embedded_call() {
    let (n, a) = parse_call("Je dois lire le fichier.\n{\"tool\":\"read\",\"args\":{\"path\":\"src/lib.rs\"}}\nC'est fait.", std::alloc::System).unwrap();
    assert_eq!(n.as_str(), "read");
    assert_eq!(a.get("path").and_then(|v| v.as_str()), Some("src/lib.rs"));
}

#[test]
fn nested_braces_do_not_break_parsing() {
    let (n, a) = parse_call(
        r#"prose {"tool":"edit","args":{"path":"a.rs","old":"{ \"x\": 1 }","new":"{}"}} suite"#,
        std::alloc::System,
    )
    .unwrap();
    assert_eq!(n.as_str(), "edit");
    assert_eq!(a.get("old").and_then(|v| v.as_str()), Some("{ \"x\": 1 }"));
}

#[test]
fn prose_is_not_a_call() {
    assert!(parse_call("J'ai modifié le fichier, tout est bon.", std::alloc::System).is_none());
    assert!(parse_call("{\"notool\": 1}", std::alloc::System).is_none());
}

#[test]
fn stringified_args_are_parsed() {
    let (n, a) = parse_call(
        r#"{"tool":"grep","args":"{\"pattern\":\"fn\"}"}"#,
        std::alloc::System,
    )
    .unwrap();
    assert_eq!(n.as_str(), "grep");
    assert_eq!(a.get("pattern").and_then(|v| v.as_str()), Some("fn"));
}
