use crate::telemetry::{render_line, BusLogger, LogSink, MinLevel};
use logaris::logger::{LogContext, LogEvent, LogLevel, Logger};

#[test]
fn respects_capacity_and_counts_drops() {
    let bus = crate::platform::log_bus(3).unwrap();
    for i in 0..6 {
        bus.info("t", "code", &format!("m{i}"));
    }
    assert_eq!(bus.len(), 3);
    assert_eq!(bus.dropped(), 3);
    let kept: Vec<String> = bus
        .snapshot()
        .unwrap()
        .into_iter()
        .map(|e| e.detail.as_str().to_owned())
        .collect();
    assert_eq!(kept, vec!["m3", "m4", "m5"]);
}

#[test]
fn sink_gets_backlog_then_live_events() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    struct Counter;
    impl LogSink<std::alloc::System> for Counter {
        fn accept(&self, _e: &LogEvent<std::alloc::System>) {
            N.fetch_add(1, Ordering::SeqCst);
        }
    }
    N.store(0, Ordering::SeqCst);
    let bus = crate::platform::log_bus(100).unwrap();
    bus.info("t", "c", "avant");
    bus.attach_sink(Box::new(Counter)).unwrap();
    assert_eq!(N.load(Ordering::SeqCst), 1, "backlog replayed");
    bus.info("t", "c", "apres");
    assert_eq!(N.load(Ordering::SeqCst), 2);
}

#[test]
fn min_level_filters_the_snapshot() {
    let bus = crate::platform::log_bus(100).unwrap();
    bus.trace("t", "c", "a");
    bus.info("t", "c", "b");
    bus.error("t", "c", "c");
    bus.set_min_level(MinLevel::Warn);
    let got: Vec<String> = bus
        .snapshot()
        .unwrap()
        .into_iter()
        .map(|e| e.detail.as_str().to_owned())
        .collect();
    assert_eq!(got, vec!["c"]);
}

#[test]
fn cycle_walks_toward_errors() {
    let bus = crate::platform::log_bus(10).unwrap();
    assert_eq!(bus.min_level(), MinLevel::Trace);
    assert_eq!(bus.cycle_min_level(), MinLevel::Debug);
    assert_eq!(bus.cycle_min_level(), MinLevel::Info);
    assert_eq!(bus.cycle_min_level(), MinLevel::Warn);
    assert_eq!(bus.cycle_min_level(), MinLevel::Error);
    assert_eq!(bus.cycle_min_level(), MinLevel::Error, "saturates");
}

#[test]
fn context_is_rendered_as_pairs() {
    let e = LogEvent::new(
        LogLevel::Warn,
        "tools",
        "write.failed",
        "boom",
        std::alloc::System,
    )
    .unwrap()
    .with_context(
        LogContext::new(std::alloc::System)
            .with_operation("write")
            .unwrap()
            .with_error_kind("io")
            .unwrap(),
    );
    let line = render_line(&e).unwrap();
    assert!(line.contains("WRN"));
    assert!(line.contains("tools"));
    assert!(line.contains("write.failed"));
    assert!(line.contains("op=write"));
    assert!(line.contains("error=io"));
}

#[test]
fn works_as_a_logger_sink_in_a_fanout() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    struct Counter;
    impl Logger<std::alloc::System> for Counter {
        fn emit(
            &mut self,
            _e: &LogEvent<std::alloc::System>,
        ) -> Result<(), logaris::logger::LogError> {
            N.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }
    N.store(0, Ordering::SeqCst);
    let bus = crate::platform::log_bus(10).unwrap();
    let mut counter = Counter;
    {
        let mut bl = BusLogger { bus: &bus };
        let mut fanout = logaris::logger::FanoutLogger::new(std::alloc::System);
        fanout.add_sink(&mut bl).unwrap();
        fanout.add_sink(&mut counter).unwrap();
        fanout
            .emit(
                &LogEvent::new(LogLevel::Info, "engine", "boot", "prêt", std::alloc::System)
                    .unwrap(),
            )
            .unwrap();
    }
    assert_eq!(bus.len(), 1);
    assert_eq!(N.load(Ordering::SeqCst), 1);
}

#[test]
fn zero_capacity_drops_without_growing_and_fatal_is_visible() {
    let empty = crate::platform::log_bus(0).unwrap();
    empty.info("test", "empty", "discard");
    assert!(empty.is_empty());
    assert_eq!(empty.dropped(), 1);
    let bus = crate::platform::log_bus(2).unwrap();
    bus.set_min_level(MinLevel::Error);
    bus.log(LogLevel::Fatal, "test", "fatal", "critical");
    let events = bus.snapshot().unwrap();
    assert_eq!(events.len(), 1);
    assert!(render_line(&events[0]).unwrap().starts_with("FTL"));
}

#[test]
fn file_sink_appends_backlog_and_live_events() {
    let path = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("clivaris-log-test-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let bus = crate::platform::log_bus(4).unwrap();
    bus.info("test", "first", "backlog marker");
    bus.attach_sink(Box::new(crate::platform::FileSink::new(
        &path,
        logaris::logger::LogFormat::Cli,
    )))
    .unwrap();
    bus.warn("test", "second", "live marker");
    let content = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(content.contains("backlog marker"));
    assert!(content.contains("live marker"));
    assert!(content.find("backlog marker").unwrap() < content.find("live marker").unwrap());
}
