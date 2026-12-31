use crate::commands::{self, ai::Conversation, app::Context, Response};
use std::path::PathBuf;
use std::sync::Arc;

use crate::input::{KeyCode, KeyModifiers};
use clivaris::terminal::input::Flow;
use std::io::Result;
use std::sync::{mpsc, Mutex, RwLock};

use crate::agent::{Agent, Verdict};
use crate::patch::PatchStore;
use crate::permissions::PermissionEngine;
use crate::session::Message;
use crate::telemetry::LogBus;
use crate::platform::FileSink;
use crate::ui::app::{App, KeyOutcome, LineKind, Modal};
use crate::ui::event::{AgentEvent, UiEvent};

/// Shared conversation state, owned by the spawned agent turns.
type History = Arc<Mutex<Vec<Message<std::alloc::System>>>>;
impl crate::terminal::Launch for super::presentation::State {
    fn start() -> Result<()> {
        match std::env::args().nth(2).as_deref() {
            Some("-h" | "--help") => {
                println!("{}", commands::help(&crate::services::ai::presentation::State::default()));
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("Clivaris {}", crate::VERSION);
                return Ok(());
            }
            _ => {}
        }
        // ---- Injection point -------------------------------------------------
        // Wire the resident IA here by implementing `llm::LlmClient` against it.
        let llm = Arc::new(clivaris::services::ai::llm::NotWired);
        // ---------------------------------------------------------------------

        let cwd = std::env::current_dir()?;
        let cwd = match std::env::args().nth(2) {
            Some(arg) if arg != "-h" && arg != "--help" => {
                let p = PathBuf::from(arg);
                if p.is_absolute() {
                    p
                } else {
                    cwd.join(p)
                }
            }
            _ => cwd,
        };

        let cfg = crate::platform::load_config()?;
        if !crate::platform::config_path().exists() {
            crate::platform::save_config(&cfg)?;
        }
        let argv: Vec<String> = std::env::args().skip(1).collect();

        run(llm, cwd, cfg, argv)
    }
}
pub fn run(
    llm: Arc<dyn clivaris::services::ai::llm::LlmClient<std::alloc::System>>,
    cwd: PathBuf,
    cfg: crate::config::Config<std::alloc::System>,
    argv: Vec<String>,
) -> Result<()> {
    // One bus for the whole binary. The terminal logs into it, and any other
    // subsystem can report through the same handle.
    let bus = Arc::new(crate::platform::log_bus(4000).map_err(|e| std::io::Error::other(format!("{e:?}")))?);
    if let Some(dir) = crate::platform::data_local_dir() {
        bus.attach_sink(Box::new(FileSink::new(
            dir.join("clivaris").join("clivaris.log"),
            logaris::logger::LogFormat::Cli,
        ))).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    }
    run_with_bus(llm, cwd, cfg, argv, bus)
}

/// Let an embedded application share its Logaris bus with the sidebar and agent.
pub fn run_with_bus(
    llm: Arc<dyn clivaris::services::ai::llm::LlmClient<std::alloc::System>>,
    cwd: PathBuf,
    cfg: crate::config::Config<std::alloc::System>,
    argv: Vec<String>,
    bus: Arc<LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>>,
) -> Result<()> {
    run_with_updates(llm, cwd, cfg, argv, bus, None)
}

/// Optional application update handoff. Normal Clivaris callers keep the
/// event-driven run loop and do not start a timer or write session data.
pub fn run_with_updates(
    llm: Arc<dyn clivaris::services::ai::llm::LlmClient<std::alloc::System>>,
    cwd: PathBuf,
    cfg: crate::config::Config<std::alloc::System>,
    argv: Vec<String>,
    bus: Arc<LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>>,
    mut updates: Option<&mut dyn super::live::Updates>,
) -> Result<()> {
    let model = llm.model_name().to_owned();
    let mut app = App::with_state(cwd.clone(), model.clone(), super::presentation::State::default());
    app.theme = Some(crate::terminal::theme::Theme::startup()?);
    app.background = crate::terminal::background::Background::startup()?;

    let mut params = crate::platform::parameters(&cfg,&argv,&cwd,&model,true);
    crate::platform::seed_params(&bus,&cfg,&argv,&cwd,&model,&params);

    let engine = Arc::new(Mutex::new(PermissionEngine::new(&cfg).map_err(|e| std::io::Error::other(format!("{e:?}")))?));
    let patches = Arc::new(RwLock::new(PatchStore::new(cwd.clone())));
    let conversation = Conversation::default();

    let (approval_tx, approval_rx) = mpsc::channel::<Verdict>();
    let approvals = Arc::new(Mutex::new(approval_rx));

    let (agent_tx, agent_rx) = mpsc::channel::<AgentEvent>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiEvent>();

    let events = ui_tx.clone();
    std::thread::spawn(move || {
        for event in agent_rx {
            if events.send(UiEvent::Agent(event)).is_err() {
                break;
            }
        }
    });

    let mut agent = Agent::new(llm, engine.clone(), patches.clone(), cwd.clone());
    agent.set_logger(bus.clone());
    agent.set_system(cfg.agent.system_prompt.as_str().to_owned());
    agent.set_max_iterations(cfg.agent.max_iterations);
    let agent = Arc::new(agent);

    use std::io::IsTerminal;
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let mut last_input = None;
    if interactive {
        if let Some(host) = updates.as_deref_mut() {
            let tx = ui_tx.clone();
            if let Some(bytes) = host.start(Box::new(move || tx.send(UiEvent::Tick).is_ok()))? {
                super::live::restore(&bytes, &mut app, &mut patches.write().unwrap())?;
                *conversation.0.lock().unwrap() = app.state.history.clone();
                bus.info("terminal", "update.restored", "Session Clivaris restaurée");
            }
        }
    }
    let record = interactive && updates.is_some();
    let mut saved_at = std::time::Instant::now();
    let history_dir = crate::platform::sessions_dir();
    let save = |app: &App<super::presentation::State>| {
        if record {
            if let Err(e) = super::live::save_dialogue(app, &history_dir) {
                bus.warn("terminal", "history.failed", &e.to_string());
            }
        }
    };
    crate::ui::run(
        (&mut app, &mut params),
        (ui_tx, ui_rx),
        |(app, params), frame| {
            let store = patches.read().unwrap();
            crate::ui::draw(frame, app, &store.summary(), store.patches(), params, &bus);
        },
        |(app, params), ev| {
            match ev {
                UiEvent::Closed => return Ok(Flow::Quit),
                UiEvent::Agent(e) => {
                    let finished = matches!(e, AgentEvent::Finished);
                    let partial =
                        matches!(e, AgentEvent::Delta(_)) && saved_at.elapsed().as_secs() >= 2;
                    app.apply_agent_event(e);
                    if finished {
                        app.busy = false;
                        app.state.history = conversation.0.lock().unwrap().clone();
                    }
                    if finished || partial {
                        save(app);
                        saved_at = std::time::Instant::now();
                    }
                }
                UiEvent::Paste(text) if text.trim_start().starts_with('/') && !interactive => {
                    let ctx = Context {
                        patches: &patches,
                        engine: &engine,
                        bus: &bus,
                        params,
                        extension: &conversation,
                    };
                    match commands::terminal::execute(app, &text, &ctx, false) {
                        Response::Quit => return Ok(Flow::Quit),
                        Response::Message(msg) => println!("{msg}"),
                        Response::View => {}
                    }
                }
                UiEvent::Tick => {
                    if let Some(host) = updates.as_deref_mut() {
                        if super::live::can_transfer(app, last_input) && host.pending() {
                            let saved = super::live::capture(app, &patches.read().unwrap())
                                .and_then(|bytes| host.stage(bytes));
                            match saved {
                                Ok(()) => return Ok(Flow::Quit),
                                Err(e) => bus.warn("terminal", "update.deferred", &e.to_string()),
                            }
                        }
                    }
                }
                UiEvent::Paste(_) => {}
                UiEvent::Resize => {
                    return Ok(Flow::Wait);
                }
                UiEvent::Key(k) => {
                    last_input = Some(std::time::Instant::now());
                    if app.busy
                        && k.code == KeyCode::Char('w')
                        && k.modifiers.contains(KeyModifiers::CONTROL)
                    {
                        app.status = "Cancellation requested · finishing this iteration".into();
                        return Ok(Flow::Wait);
                    }

                    match app.handle_key(k) {
                        KeyOutcome::CycleLogLevel => {
                            let lvl = bus.cycle_min_level();
                            bus.info(
                                "terminal",
                                "log.level",
                                &format!("filter · {}", lvl.label()),
                            );
                        }
                        KeyOutcome::Quit => {
                            if app.busy {
                                save(app);
                            }
                            return Ok(Flow::Quit);
                        }

                        KeyOutcome::Verdict(v) => {
                            app.modal = Modal::None;
                            let _ = approval_tx.send(v);
                        }
                        outcome @ (KeyOutcome::YesNoModal(_) | KeyOutcome::PromptSubmit(_) | KeyOutcome::PickerPick(_) | KeyOutcome::PickerCancel) => {
                            let ctx = Context {
                                patches: &patches,
                                engine: &engine,
                                bus: &bus,
                                params,
                                extension: &conversation,
                            };
                            if let Response::Message(reply) = commands::terminal::resolve_modal(app, outcome, &ctx) {
                                app.push_reply(&reply);
                            }
                        }

                        KeyOutcome::Submit(text) => {
                            if text.starts_with('/') {
                                if let Some(result) = updates
                                    .as_deref()
                                    .and_then(|host| host.command(text.trim()))
                                {
                                    app.push_reply(&result);
                                    return Ok(Flow::Wait);
                                }
                                let ctx = Context {
                                    patches: &patches,
                                    engine: &engine,
                                    bus: &bus,
                                    params,
                                    extension: &conversation,
                                };
                                match commands::terminal::execute(app, &text, &ctx, true) {
                                    Response::Quit => return Ok(Flow::Quit),
                                    Response::Message(msg) => app.push_reply(&msg),
                                    Response::View => {}
                                }
                                return Ok(Flow::Wait);
                            }
                            app.push(LineKind::User, text.clone());
                            app.busy = true;
                            app.streaming.clear();
                            app.status = "thinking…".into();
                            app.messages_sent += 1;
                            save(app);
                            saved_at = std::time::Instant::now();
                            spawn_turn(
                                Arc::clone(&agent),
                                Arc::clone(&conversation.0),
                                Arc::clone(&approvals),
                                agent_tx.clone(),
                                text,
                            );
                        }
                        KeyOutcome::None => {}
                    }
                }
            }
            Ok(Flow::Wait)
        },
    )
}

fn spawn_turn(
    agent: Arc<Agent>,
    history: History,
    approvals: Arc<Mutex<mpsc::Receiver<Verdict>>>,
    tx: mpsc::Sender<AgentEvent>,
    text: String,
) {
    std::thread::spawn(move || {
        let mut h = history.lock().unwrap();
        agent.run(&mut h, text, tx, &approvals);
    });
}
