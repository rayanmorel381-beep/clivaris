use crate::params::ParamSet;
use std::path::Path;

#[test]
fn groups_keep_insertion_order() {
    let cfg = crate::config::Config::<std::alloc::System>::default();
    let set = crate::platform::parameters(&cfg,&[],Path::new("/tmp"),"test",false);
    let g = set.groups().unwrap();
    assert_eq!(g[0], "invocation");
    use crate::ui::app::Presentation;
    let plain = ().plain_console();
    assert_eq!(g[1], if plain { "runtime" } else { "model" });
    assert!(g.contains(&"permissions"));
}

#[test]
fn reflects_the_actual_argv_and_cwd() {
    let cfg = crate::config::Config::<std::alloc::System>::default();
    let argv = vec!["clivaris".to_string(), "/srv/projet".to_string()];
    let set = crate::platform::parameters(&cfg,&argv,Path::new("/srv/projet"),"m",false);
    assert_eq!(set.get("args"), Some("clivaris /srv/projet"));
    assert_eq!(set.get("cwd"), Some("/srv/projet"));
    assert_eq!(set.get("engine"), Some("m"));
}

#[test]
fn set_replaces_in_place() {
    let mut set = ParamSet::<std::alloc::System>::default();
    set.set("runtime", "model", "a").unwrap();
    set.set("runtime", "model", "b").unwrap();
    assert_eq!(set.get("model"), Some("b"));
}

#[test]
fn seed_emits_context_lines() {
    let cfg = crate::config::Config::<std::alloc::System>::default();
    let bus = crate::platform::log_bus(500).unwrap();
    let params=crate::platform::parameters(&cfg,&["x".into()],Path::new("/tmp"),"m",false);crate::platform::seed_params(&bus,&cfg,&["x".into()],Path::new("/tmp"),"m",&params);
    let lines: Vec<String> = bus
        .snapshot()
        .unwrap()
        .iter()
        .map(|event| crate::telemetry::render_line(event).unwrap().as_str().to_owned())
        .collect();
    assert!(lines.iter().any(|l| l.contains("boot")));
    assert!(lines.iter().any(|l| l.contains("readonly")));
    assert!(lines.iter().any(|l| l.contains("rule")));
}
