//! End-to-end tests for the agent loop, driven by a scripted LLM so no
//! inference backend is needed.
include!("../src/main.rs");
use omnifile::desktop::json::document;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::agent::{Agent, Approvals, Engine, Verdict};
use crate::config::Config;
use clivaris::services::ai::llm::LlmClient;
use crate::patch::{diff, DiffStyle, PatchStore};
use crate::permissions::PermissionEngine;
use crate::preview::preview_mutation;
use crate::session::{Message, Role};
use crate::ui::event::AgentEvent;

mod agent_calls;
mod util;
use util::TempDir;

/// Replays a fixed list of replies, one per completion round.
struct Scripted {
    replies: Mutex<Vec<String>>,
    calls: AtomicUsize,
    system: Mutex<String>,
}

impl Scripted {
    fn new(replies: Vec<&str>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into_iter().map(str::to_string).collect()),
            calls: AtomicUsize::new(0),
            system: Mutex::new(String::new()),
        })
    }
}
impl LlmClient<std::alloc::System> for Scripted {
    fn model_name(&self) -> &str {
        "scripted"
    }

    fn complete(
        &self,
        _messages: &[Message<std::alloc::System>],
        system: &str,
        on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
        allocator: std::alloc::System,
    ) -> Result<primaris::scratch::string::Utf8String<std::alloc::System>,clivaris::services::ai::llm::InferenceError<std::alloc::System>> {
        *self.system.lock().unwrap() = system.to_string();
        let i = self.calls.fetch_add(1, Ordering::SeqCst);
        let reply = self
            .replies
            .lock()
            .unwrap()
            .get(i)
            .cloned()
            .unwrap_or_default();
        {
            let cb = on_delta;
            if let Some(cb) = cb {
                cb(&reply);
            }
        }
        Ok(primaris::scratch::string::Utf8String::try_from_str(&reply, allocator)?)
    }
}

struct Harness {
    dir: TempDir,
    file: std::path::PathBuf,
    store: Arc<std::sync::RwLock<PatchStore>>,
}

impl Harness {
    fn new() -> Self {
        let dir = TempDir::new();
        let file = dir.path().join("target.txt");
        std::fs::write(&file, "line one\nline two\n").unwrap();
        let store = Arc::new(std::sync::RwLock::new(PatchStore::new(
            dir.path().to_path_buf(),
        )));
        Self { dir, file, store }
    }

    fn read(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap_or_default()
    }

    fn patches_len(&self) -> usize {
        self.store.read().unwrap().patches().len()
    }

    fn apply(
        &self,
        path: &std::path::Path,
        tool: &str,
        content: Option<String>,
    ) -> std::io::Result<()> {
        self.store
            .write()
            .unwrap()
            .apply(path, tool, content)
            .map(|_| ())
    }

    fn undo(&self) -> Option<()> {
        self.store.write().unwrap().undo().map(|_| ())
    }

    fn revert_all(&self) -> usize {
        self.store.write().unwrap().revert_all().len()
    }

    /// Run one agent turn. `verdicts` are sent in order, one per confirmation.
    fn turn(
        &mut self,
        client: Arc<Scripted>,
        verdicts: Vec<Verdict>,
    ) -> (Vec<Message<std::alloc::System>>, Vec<AgentEvent>) {
        let (tx, rx) = std::sync::mpsc::channel::<AgentEvent>();
        let engine: Engine = Arc::new(std::sync::Mutex::new(PermissionEngine::new(&Config::<std::alloc::System>::default()).unwrap()));
        let agent = Agent::new(
            client,
            engine,
            Arc::clone(&self.store),
            self.dir.path().to_path_buf(),
        );

        let (atx, arx) = std::sync::mpsc::channel::<Verdict>();
        let approvals: Approvals = Arc::new(std::sync::Mutex::new(arx));
        for v in verdicts {
            atx.send(v).unwrap();
        }

        let mut history = vec![];
        let collected = Arc::new(Mutex::new(vec![]));
        let sink = Arc::clone(&collected);
        let pump = std::thread::spawn(move || {
            while let Ok(ev) = rx.recv() {
                let done = matches!(ev, AgentEvent::Finished);
                sink.lock().unwrap().push(ev);
                if done {
                    break;
                }
            }
        });

        let (finished, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            agent.run(&mut history, "fais le truc".into(), tx, &approvals);
            finished.send(history).unwrap();
        });
        let history = result
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("agent turn blocked");
        pump.join().unwrap();

        let events = std::mem::take(&mut *collected.lock().unwrap());
        (history, events)
    }
}

#[test]
fn read_only_tool_runs_without_any_confirmation() {
    let mut h = Harness::new();
    let client = Scripted::new(vec![
        r#"{"tool":"read","args":{"path":"target.txt"}}"#,
        "C'est lu.",
    ]);
    // No verdicts queued: if the agent asked, it would hang. It must not.
    let (history, _) = h.turn(client, vec![]);

    let tool: Vec<_> = history.iter().filter(|m| m.role == Role::Tool).collect();
    assert_eq!(tool.len(), 1);
    assert!(tool[0].content.contains("line one"));
    assert_eq!(history.last().unwrap().content.as_str(), "C'est lu.");
}

#[test]
fn approved_write_lands_on_disk_and_is_recorded() {
    let mut h = Harness::new();
    let before = h.read();
    let client = Scripted::new(vec![
        r#"{"tool":"write","args":{"path":"target.txt","content":"line one\nline two\nline three\n"}}"#,
        "C'est écrit.",
    ]);

    let (history, events) = h.turn(client, vec![Verdict::Yes]);

    assert!(h.read().contains("line three"));
    assert_ne!(h.read(), before);
    assert_eq!(h.patches_len(), 1);
    assert_eq!(history.last().unwrap().content.as_str(), "C'est écrit.");
    // The user was shown a diff before the write happened.
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::DiffPreview { .. })));
}

#[test]
fn refusing_the_diff_leaves_the_file_untouched() {
    let mut h = Harness::new();
    let before = h.read();
    let client = Scripted::new(vec![
        r#"{"tool":"write","args":{"path":"target.txt","content":"détruit tout"}}"#,
        "D'accord, je n'ai rien modifié.",
    ]);

    let (history, _) = h.turn(client, vec![Verdict::No]);

    assert_eq!(h.read(), before);
    assert_eq!(h.patches_len(), 0);
    assert!(history
        .iter()
        .any(|m| m.role == Role::Tool && m.content.contains("rejected")));
}

#[test]
fn read_only_paths_are_denied_and_never_ask() {
    let mut h = Harness::new();
    let client = Scripted::new(vec![
        r#"{"tool":"write","args":{"path":".env","content":"SECRET=1"}}"#,
        "Compris, c'est protégé.",
    ]);

    let (history, _) = h.turn(client, vec![]);

    assert!(history
        .iter()
        .any(|m| m.role == Role::Tool && m.content.contains("read-only")));
    assert!(!h.dir.path().join(".env").exists());
}

#[test]
fn multi_step_task_chains_tools() {
    let mut h = Harness::new();
    let client = Scripted::new(vec![
        r#"{"tool":"read","args":{"path":"target.txt"}}"#,
        r#"{"tool":"write","args":{"path":"target.txt","content":"line one\nline two\nline four\n"}}"#,
        "Remplacé ligne two par ligne four.",
    ]);

    let (history, _) = h.turn(client, vec![Verdict::Yes]);

    assert!(h.read().contains("line four"));
    assert_eq!(history.iter().filter(|m| m.role == Role::Tool).count(), 2);
    assert_eq!(
        history.last().unwrap().content.as_str(),
        "Remplacé ligne two par ligne four."
    );
}

#[test]
fn always_allow_lets_later_calls_through_unattended() {
    let mut h = Harness::new();
    let client = Scripted::new(vec![
        r#"{"tool":"write","args":{"path":"a.txt","content":"1"}}"#,
        r#"{"tool":"write","args":{"path":"b.txt","content":"2"}}"#,
        "Les deux fichiers sont écrits.",
    ]);

    // Only one verdict: "always" must cover the second call too.
    let (history, _) = h.turn(client, vec![Verdict::YesAlways]);

    assert!(h.dir.path().join("a.txt").exists());
    assert!(h.dir.path().join("b.txt").exists());
    assert_eq!(
        history.last().unwrap().content.as_str(),
        "Les deux fichiers sont écrits."
    );
}

#[test]
fn undo_restores_previous_content() {
    let h = Harness::new();
    let original = h.read();
    h.apply(&h.file, "write", Some("remplacé\n".into()))
        .unwrap();
    assert_eq!(h.read(), "remplacé\n");
    h.undo();
    assert_eq!(h.read(), original);
}

#[test]
fn revert_all_restores_every_file() {
    let h = Harness::new();
    let original = h.read();
    h.apply(&h.file, "write", Some("a\n".into())).unwrap();
    h.apply(&h.file, "write", Some("b\n".into())).unwrap();
    h.apply(&h.file, "edit", Some("b\nc\n".into())).unwrap();
    assert_eq!(h.revert_all(), 3);
    assert_eq!(h.read(), original);
}

#[test]
fn ambiguous_edit_is_rejected_before_touching_the_file() {
    let dir = TempDir::new();
    let f = dir.path().join("dup.txt");
    std::fs::write(&f, "x\nx\n").unwrap();
    let args: document::Value<_> =
        document::from_str(r#"{"path":"dup.txt","old":"x","new":"y"}"#, std::alloc::System).unwrap();
    let p = preview_mutation("edit", &args, dir.path()).unwrap();
    assert!(!p.is_valid());
    assert!(p.problem.unwrap().contains("2 times"));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "x\nx\n");
}

#[test]
fn edit_target_that_does_not_exist_is_reported() {
    let dir = TempDir::new();
    let args: document::Value<_> =
        document::from_str(r#"{"path":"nope.txt","old":"x","new":"y"}"#, std::alloc::System).unwrap();
    let p = preview_mutation("edit", &args, dir.path()).unwrap();
    assert!(!p.is_valid());
    assert!(p.problem.unwrap().contains("does not exist"));
}

#[test]
fn preview_of_a_unique_edit_reports_the_real_change() {
    let dir = TempDir::new();
    let f = dir.path().join("u.txt");
    std::fs::write(&f, "a\nb\nc\n").unwrap();
    let args: document::Value<_> =
        document::from_str(r#"{"path":"u.txt","old":"b","new":"B"}"#, std::alloc::System).unwrap();
    let p = preview_mutation("edit", &args, dir.path()).unwrap();
    assert!(p.is_valid());
    assert_eq!(p.after.as_deref(), Some("a\nB\nc\n"));
    let adds = p
        .hunks()
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == DiffStyle::Add)
        .count();
    let rems = p
        .hunks()
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == DiffStyle::Remove)
        .count();
    assert_eq!((adds, rems), (1, 1));
}

#[test]
fn system_prompt_carries_the_tool_catalogue_and_cwd() {
    let mut h = Harness::new();
    let client = Scripted::new(vec!["bonjour"]);
    h.turn(Arc::clone(&client), vec![]);
    let sys = client.system.lock().unwrap().clone();
    assert!(sys.contains("Available tools"));
    assert!(sys.contains("bash"));
    assert!(sys.contains(h.dir.path().to_str().unwrap()));
}

#[test]
fn diff_of_a_created_file_shows_only_additions() {
    let d = diff("", "nouveau\n");
    assert_eq!(d.len(), 1);
    let lines: Vec<_> = d[0]
        .lines
        .iter()
        .filter(|l| l.style() != DiffStyle::Context)
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].style(), DiffStyle::Add);
    assert_eq!(lines[0].new_no, Some(1));
}

#[test]
fn empty_diff_for_unchanged_text() {
    assert!(diff("même\n", "même\n").is_empty());
}
