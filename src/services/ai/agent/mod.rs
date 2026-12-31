mod event;
pub use event::AgentEvent;
use clivaris::services::ai::agent::calls::parse_call;
use omnifile::desktop::json::document;
use std::path::PathBuf;
use std::sync::Arc;

use std::sync::{mpsc, Mutex, RwLock};

use logaris::logger::{LogContext, LogEvent, LogLevel};

use clivaris::services::ai::llm::LlmClient;
use crate::patch::PatchStore;
use crate::permissions::{Decision, PermissionEngine};
use crate::preview::preview_mutation;
use crate::session::{Message, ToolCall};
use clivaris::runtime::telemetry::LogSink;
use crate::tools::{self, ToolContext, TOOL_SPECS};

pub use crate::permissions::Verdict;

pub type Patches = Arc<RwLock<PatchStore>>;
pub type Engine = Arc<Mutex<PermissionEngine<std::alloc::System>>>;
pub type Approvals = Arc<Mutex<mpsc::Receiver<Verdict>>>;

pub struct Agent {
    llm: Arc<dyn LlmClient<std::alloc::System>>,
    engine: Engine,
    pub patches: Patches,
    system: String,
    max_iterations: u32,
    max_diff_lines: usize,
    bus: Option<Arc<dyn LogSink<std::alloc::System>>>,
}

impl Agent {
    pub fn new(llm: Arc<dyn LlmClient<std::alloc::System>>, engine: Engine, patches: Patches, cwd: PathBuf) -> Self {
        patches.write().unwrap().set_cwd(cwd);
        Self {
            llm,
            engine,
            patches,
            system: crate::config::DEFAULT_SYSTEM_PROMPT.to_string(),
            max_iterations: 16,
            max_diff_lines: 400,
            bus: None,
        }
    }

    fn cwd(&self) -> PathBuf {
        self.patches.read().unwrap().cwd().to_owned()
    }
    pub fn set_system(&mut self, s: String) {
        self.system = s;
    }

    /// Report every agent decision into the shared log column.
    pub fn set_logger(&mut self, bus: Arc<dyn LogSink<std::alloc::System>>) {
        self.bus = Some(bus);
    }

    fn log(&self, level: LogLevel, code: &str, detail: &str, ctx: core::result::Result<LogContext<std::alloc::System>, primaris::GateAllocError>) {
        if let Some(bus) = &self.bus {
            if let Ok(event) = LogEvent::new(level, "agent", code, detail, std::alloc::System) {
                let event = match ctx { Ok(ctx) => event.with_context(ctx), Err(_) => event };
                bus.accept(&event);
            }
        }
    }

    pub fn set_max_iterations(&mut self, n: u32) {
        self.max_iterations = n.clamp(1, 64);
    }

    /// Drive the agent until it produces a final prose answer.
    /// The caller owns `history` and gets it back on return.
    pub fn run(
        &self,
        history: &mut Vec<Message<std::alloc::System>>,
        user_input: String,
        tx: mpsc::Sender<AgentEvent>,
        approvals: &Approvals,
    ) {
        self.log(
            LogLevel::Info,
            "turn.start",
            "new turn",
            LogContext::new(std::alloc::System)
                .with_operation("agent.run")
                .and_then(|ctx| ctx.with_attribute("prompt", &clip(&user_input, 80))),
        );
        history.push(Message::user(user_input, std::alloc::System).expect("message allocation"));

        for iteration in 0..self.max_iterations {
            let pending = history.clone();
            let full_system = format!(
                "{}\n\nWorking directory: {}\n\n{}",
                self.system,
                self.cwd().display(),
                TOOL_SPECS
            );

            self.log(
                LogLevel::Debug,
                "llm.request",
                &format!("iteration {}", iteration + 1),
                LogContext::new(std::alloc::System)
                    .with_phase("completion")
                    .and_then(|ctx| ctx.with_attribute("messages", &history.len().to_string())),
            );
            let stream_tx = tx.clone();
            let status_tx = tx.clone();
            let on_delta = move |d: &str| { let _ = stream_tx.send(AgentEvent::Delta(d.to_owned())); };
            let progress = move |message: &str| { let _ = status_tx.send(AgentEvent::Progress(message.to_owned())); };
            let reply = match self.llm.complete_with_progress(&pending, &full_system, Some(&on_delta), &progress, std::alloc::System) {
                Ok(r) => r,
                Err(e) => {
                    self.log(
                        LogLevel::Error,
                        "llm.failed",
                        &e.to_string(),
                        LogContext::new(std::alloc::System)
                            .with_phase("completion")
                            .and_then(|ctx| ctx.with_error_kind("inference")),
                    );
                    let _ = tx.send(AgentEvent::Error(format!("IA: {e}")));
                    let _ = tx.send(AgentEvent::Finished);
                    return;
                }
            };

            // Not a tool call => final answer.
            let parsed = parse_call(&reply, std::alloc::System);
            let Some((name, args)) = parsed else {
                if !reply.trim().is_empty() {
                    history.push(Message::assistant(reply.trim(), std::alloc::System).expect("message allocation"));
                }
                self.log(
                    LogLevel::Info,
                    "turn.end",
                    "final response",
                    LogContext::new(std::alloc::System)
                        .with_operation("agent.run")
                        .and_then(|ctx| ctx.with_attribute("outcome", "answer"))
                        .and_then(|ctx| ctx.with_attribute("chars", &reply.trim().len().to_string())),
                );
                let _ = tx.send(AgentEvent::Finished);
                return;
            };
            if name.is_empty() {
                history.push(Message::assistant(reply.trim(), std::alloc::System).expect("message allocation"));
                let _ = tx.send(AgentEvent::Finished);
                return;
            }

            let call = ToolCall::new(&crate::platform::id(), name.as_str(), &reply, std::alloc::System).expect("tool call allocation");
            history.push(Message::assistant(String::new(), std::alloc::System).expect("message allocation"));
            if let Some(m) = history.last_mut() {
                m.tool_calls.try_push(call.clone()).expect("tool call allocation");
            }

            self.log(
                LogLevel::Info,
                "tool.call",
                &format!("{name} {}", clip(&target_for(&args), 60)),
                LogContext::new(std::alloc::System)
                    .with_operation(&name)
                    .and_then(|ctx| ctx.with_attribute("id", &call.id)),
            );
            let outcome = self.dispatch(&name, &args, &call, &tx, approvals);
            self.log(
                LogLevel::Info,
                "tool.result",
                &clip(&outcome, 160),
                LogContext::new(std::alloc::System)
                    .with_operation(&name)
                    .and_then(|ctx| ctx.with_attribute("outcome", "done"))
                    .and_then(|ctx| ctx.with_attribute("id", &call.id)),
            );
            history.push(Message::tool_result(call.id, call.name, outcome, std::alloc::System).expect("message allocation"));

            if iteration + 1 == self.max_iterations {
                let _ = tx.send(AgentEvent::Error(format!(
                    "Reached iteration limit ({}). Stopping.",
                    self.max_iterations
                )));
                let _ = tx.send(AgentEvent::Finished);
                return;
            }
        }
    }

    fn dispatch(
        &self,
        name: &str,
        args: &document::Value<impl core::alloc::GlobalAlloc>,
        call: &ToolCall<std::alloc::System>,
        tx: &mpsc::Sender<AgentEvent>,
        approvals: &Approvals,
    ) -> String {
        let target = tools::permission_target(name, args);

        let mutating = matches!(name, "write" | "edit");

        // 1. Permission gate.
        let decision = match self.engine.lock().unwrap().evaluate(name, &target) {
            Ok(decision) => decision,
            Err(error) => { let reason = format!("Permission evaluation failed: {error:?}"); let _ = tx.send(AgentEvent::ToolDenied { name: name.into(), reason: reason.clone() }); return format!("Denied · {reason}"); }
        };
        let mut granted = false;
        match decision {
            Decision::Deny(reason) => {
                self.log(
                    LogLevel::Warn,
                    "perm.denied",
                    &reason,
                    LogContext::new(std::alloc::System)
                        .with_operation(name)
                        .and_then(|ctx| ctx.with_attribute("outcome", "denied")),
                );
                let _ = tx.send(AgentEvent::ToolDenied {
                    name: name.into(),
                    reason: reason.as_str().to_owned(),
                });
                return format!(
                    "Denied · {reason}. Explain the situation to the user and do not retry."
                );
            }
            Decision::Allow => granted = true,
            Decision::Ask { reason, .. } => {
                // For write/edit the diff prompt below *is* the confirmation;
                // asking twice in a row would be noise.
                if !mutating {
                    self.log(
                        LogLevel::Info,
                        "perm.ask",
                        &clip(&reason, 100),
                        LogContext::new(std::alloc::System)
                            .with_operation(name)
                            .and_then(|ctx| ctx.with_phase("awaiting_user")),
                    );
                    let _ = tx.send(AgentEvent::ApprovalNeeded {
                        call: call.clone(),
                        target: target.clone(),
                        reason: reason.as_str().to_owned(),
                    });
                    match self.await_verdict(approvals) {
                        Verdict::No => {
                            let _ = tx.send(AgentEvent::ToolDenied {
                                name: name.into(),
                                reason: "user declined".into(),
                            });
                            return "The user declined this action. Suggest another approach."
                                .into();
                        }
                        Verdict::Yes => {}
                        Verdict::YesAlways => {
                            if let Err(error) = self.engine.lock().unwrap().remember(name, &target, true) { let _ = tx.send(AgentEvent::Progress(format!("Could not retain approval: {error:?}"))); }
                        }
                    }
                }
            }
        }

        // 2. Mutating tools: show the diff, then write.
        if mutating {
            return self.commit_change(name, args, call, granted, tx, approvals);
        }

        // 3. Read-only tools: run them.
        let _ = tx.send(AgentEvent::ToolStarted {
            name: name.into(),
            summary: target.clone(),
        });
        let res = if name == "bash" {
            // A long-running process must not block drawing the changes panel.
            tools::bash(args, &self.cwd())
        } else {
            let mut store = self.patches.write().unwrap();
            let cwd = store.cwd().to_owned();
            let mut ctx = ToolContext {
                patches: &mut store,
                cwd,
            };
            tools::execute(name, args, &mut ctx)
        };
        if res.is_error {
            let _ = tx.send(AgentEvent::ToolFailed {
                name: name.into(),
                reason: res.summary.clone(),
            });
        } else {
            let _ = tx.send(AgentEvent::ToolFinished { name: name.into(), summary: res.summary.clone() });
        }
        if !res.touched.is_empty() {
            let paths = res.touched.clone();
            let _ = tx.send(AgentEvent::FilesChanged { paths });
        }
        res.output
    }

    fn commit_change(
        &self,
        name: &str,
        args: &document::Value<impl core::alloc::GlobalAlloc>,
        call: &ToolCall<std::alloc::System>,
        granted: bool,
        tx: &mpsc::Sender<AgentEvent>,
        approvals: &Approvals,
    ) -> String {
        let Some(pending) = preview_mutation(name, args, &self.cwd()) else {
            return format!("Invalid parameters for `{name}`.");
        };
        if !pending.is_valid() {
            let msg = pending.problem.clone().unwrap_or_default();
            self.log(
                LogLevel::Warn,
                "tool.rejected",
                &clip(&msg, 140),
                LogContext::new(std::alloc::System)
                    .with_operation(name)
                    .and_then(|ctx| ctx.with_error_kind("bad_arguments")),
            );
            let _ = tx.send(AgentEvent::ToolFailed {
                name: name.into(),
                reason: msg.clone(),
            });
            return msg;
        }

        // A standing grant silences the prompt, but the change is still logged.
        if !granted {
            let hunks = pending.hunks();
            self.log(
                LogLevel::Info,
                "diff.preview",
                &format!(
                    "{} (+{} / -{})",
                    pending.display,
                    count_style(&hunks, true),
                    count_style(&hunks, false)
                ),
                LogContext::new(std::alloc::System)
                    .with_operation(name)
                    .and_then(|ctx| ctx.with_phase("awaiting_user"))
                    .and_then(|ctx| ctx.with_attribute("path", &pending.display)),
            );
            let _ = tx.send(AgentEvent::DiffPreview {
                call: call.clone(),
                pending: pending.clone(),
                hunks,
                max_lines: self.max_diff_lines,
            });
            let verdict = self.await_verdict_raw(approvals);
            if verdict == Verdict::No {
                self.log(
                    LogLevel::Warn,
                    "diff.rejected",
                    &pending.display,
                    LogContext::new(std::alloc::System)
                        .with_operation(name)
                        .and_then(|ctx| ctx.with_attribute("outcome", "rejected")),
                );
                let _ = tx.send(AgentEvent::ToolDenied {
                    name: name.into(),
                    reason: "diff rejected".into(),
                });
                return "The user rejected this diff. Ask what to change.".into();
            }
            if verdict == Verdict::YesAlways {
                // "Always" is tool-scoped for the session: it silences both the
                // permission prompt and the diff preview for that tool.
                if let Err(error) = self.engine.lock().unwrap().remember(name, "", true) { let _ = tx.send(AgentEvent::Progress(format!("Could not retain approval: {error:?}"))); }
            }
        }

        let _ = tx.send(AgentEvent::ToolStarted {
            name: name.into(),
            summary: format!("writing {}", pending.display),
        });
        let result = {
            let mut store = self.patches.write().unwrap();
            store.apply(&pending.path, name, pending.after.clone())
        };
        match result {
            Ok(p) => {
                let (a, r) = count(&p);
                self.log(
                    LogLevel::Info,
                    "file.changed",
                    &format!("{} (+{a}/-{r})", pending.display),
                    LogContext::new(std::alloc::System)
                        .with_operation(name)
                        .and_then(|ctx| ctx.with_attribute("outcome", p.kind().label()))
                        .and_then(|ctx| ctx.with_attribute("path", &pending.display)),
                );
                let _ = tx.send(AgentEvent::FilesChanged {
                    paths: vec![pending.path.clone()],
                });
                format!(
                    "`{}` {}. +{} / -{} lines. Reversible patch saved.",
                    pending.display,
                    p.kind().label(),
                    a,
                    r
                )
            }
            Err(e) => format!("Failed to write `{}` · {e}", pending.display),
        }
    }

    fn await_verdict(&self, approvals: &Approvals) -> Verdict {
        self.await_verdict_raw(approvals)
    }

    fn await_verdict_raw(&self, approvals: &Approvals) -> Verdict {
        let rx = approvals.lock().unwrap();
        rx.recv().unwrap_or(Verdict::No)
    }
}

fn target_for(args: &document::Value<impl core::alloc::GlobalAlloc>) -> String {
    crate::tools::permission_target("", args)
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!(
            "{}…",
            s.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    }
}

fn count_style(hunks: &[crate::patch::Hunk], add: bool) -> usize {
    let target = if add {
        crate::patch::DiffStyle::Add
    } else {
        crate::patch::DiffStyle::Remove
    };
    hunks
        .iter()
        .flat_map(|h| h.lines.iter())
        .filter(|l| l.style() == target)
        .count()
}

fn count(p: &crate::patch::Patch) -> (usize, usize) {
    let d = crate::patch::diff(
        p.before.as_deref().unwrap_or(""),
        p.after.as_deref().unwrap_or(""),
    );
    let mut a = 0;
    let mut r = 0;
    for h in d {
        for l in h.lines {
            match l.style() {
                crate::patch::DiffStyle::Add => a += 1,
                crate::patch::DiffStyle::Remove => r += 1,
                _ => {}
            }
        }
    }
    (a, r)
}
