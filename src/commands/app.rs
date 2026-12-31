use super::Response;
use crate::{
    params::ParamSet,
    patch::PatchStore,
    permissions::PermissionEngine,
    telemetry::{LogBus, MinLevel},
    ui::app::{App, Presentation, View},
};
use std::sync::{Mutex, RwLock};

pub trait Extension<S> {
    fn transcript(&self) -> Vec<Vec<String>> {
        vec![]
    }
    fn restore(&self, _state: &mut S, _messages: Vec<(String, String)>) {}
    fn reset(&self, _state: &mut S) {}
    fn messages(&self, prompts: usize) -> usize {
        prompts
    }
    fn command(&self, _name: &str, _model: &str, _arg: &str) -> Option<String> {
        None
    }
}
impl Extension<()> for () {}

pub struct Context<'a, E> {
    pub patches: &'a RwLock<PatchStore>,
    pub engine: &'a Mutex<PermissionEngine<std::alloc::System>>,
    pub bus: &'a LogBus<std::alloc::System, Box<dyn clivaris::runtime::telemetry::LogSink<std::alloc::System>>>,
    pub params: &'a ParamSet<std::alloc::System>,
    pub extension: &'a E,
}

pub fn execute<S: Presentation>(
    app: &mut App<S>,
    name: &str,
    arg: &str,
    ctx: &Context<impl Extension<S>>,
) -> Response {
    let patches = ctx.patches;
    let bus = ctx.bus;
    let params = ctx.params;
    if app.busy && !matches!(name, "help" | "version" | "quit" | "status") {
        return Response::Message("Wait for the current operation to finish.".into());
    }
    if !super::available(name) {
        return Response::Message("This command requires the workspace feature.".into());
    }
    let reply = match name {
        "quit" | "exit" | "q" => return Response::Quit,
        "version" => Some(format!("Clivaris {}", crate::VERSION)),
        "clear" => {
            app.lines.clear();
            Some("Screen cleared".into())
        }
        "about" => Some(format!(
            "Clivaris {} · Interactive Rust console",
            crate::VERSION
        )),
        "commands" => Some(
            super::entries(&app.state)
                .map(|(cmd, desc)| format!("{cmd}  {desc}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        "config" => {
            let engine = ctx.engine.lock().unwrap();
            let (default, rules, protected) = engine.policy();
            Some(format!("{}\nFolder · {}\nTheme · {}\nBackground · {}\nPermissions · {:?}, {} rules, {} protected paths\nLog · {}",
                crate::platform::config_path().display(), app.cwd.display(),
                app.theme.as_ref().map(|t|t.name()).unwrap_or("none"), app.background.name(),
                default, rules.len(),protected.len(),bus.min_level().label()))
        }
        "status" => Some(format!(
            "Session {} · {} · {} · {} change(s)",
            app.session_id,
            app.cwd.display(),
            if app.busy { "busy" } else { "ready" },
            patches.read().unwrap().patches().len()
        )),
        "history" => Some(if app.prompt_history.is_empty() {
            "History is empty".into()
        } else {
            app.prompt_history.join("\n")
        }),
        "search" => Some(if arg.is_empty() {
            "Usage · /search text".into()
        } else {
            let needle = arg.to_lowercase();
            let found = app
                .lines
                .iter()
                .flat_map(|l| l.text.lines())
                .filter(|s| s.to_lowercase().contains(&needle))
                .take(200)
                .collect::<Vec<_>>();
            if found.is_empty() {
                "No results".into()
            } else {
                found.join("\n")
            }
        }),
        "reload" => Some(
            (|| -> io::Result<String> {
                let cfg = crate::platform::load_config()?;
                let theme = crate::terminal::theme::Theme::startup()?;
                let background = crate::terminal::background::Background::startup()?;
                *ctx.engine.lock().unwrap() = PermissionEngine::new(&cfg).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
                app.theme = Some(theme);
                app.background = background;
                Ok("Permissions, theme and background reloaded".into())
            })()
            .unwrap_or_else(|e| e.to_string()),
        ),
        "pwd" => Some(app.cwd.display().to_string()),
        "cd" | "open" | "ls" | "find" | "tree" | "read" => {
            let Some(navigate) = crate::application::SERVICES.navigate else {
                return Response::Message("Workspace unavailable".into());
            };
            let before = app.cwd.clone();
            let result = navigate(&mut app.cwd, name, arg, &ctx.engine.lock().unwrap());
            if before != app.cwd {
                ctx.patches.write().unwrap().set_cwd(app.cwd.clone());
            }
            Some(result.unwrap_or_else(|e| e.to_string()))
        }
        "save" | "import" | "export" => {
            Some(session(app, name, arg, ctx).unwrap_or_else(|e| e.to_string()))
        }
        "redo" => Some(match patches.write().unwrap().redo_latest() {
            Ok(Some(p)) => format!("Restored · {}", p.display()),
            Ok(None) => "Nothing to redo".into(),
            Err(e) => e.to_string(),
        }),
        "new" | "reset" => {
            // Previous turns must not be copied to the next session's export.
            app.lines.clear();
            app.streaming.clear();
            app.chat_scroll = 0;
            if name == "reset" {
                app.log_scroll = 0;
                app.follow_log = true;
                app.sidebar_visible = true;
                app.view = View::Chat;
                app.clear_input();
            }
            ctx.extension.reset(&mut app.state);
            app.prompt_history.clear();
            app.prompt_cursor = 0;
            app.prompt_draft.clear();
            app.messages_sent = 0;
            app.tools.clear();
            app.session_id = crate::platform::id();
            Some("New session started".into())
        }
        "undo" => {
            let done = patches.write().unwrap().undo();
            match done {
                Some(p) => {
                    let rel = p.path.display().to_string();
                    Some(format!("↩ Undone · {} ({})", rel, p.kind().label()))
                }
                None => Some("Nothing to undo".into()),
            }
        }
        "revert" => {
            let n = patches.write().unwrap().revert_all().len();
            if n == 0 {
                Some("No changes to revert".into())
            } else {
                app.view = View::Changes;
                Some(format!("↩ Restored {n} file(s) to their original state"))
            }
        }
        "diff" | "changes" => {
            app.view = View::Changes;
            None
        }
        "sessions" if arg == "list" => {
            Some(session(app, name, arg, ctx).unwrap_or_else(|e| e.to_string()))
        }
        "sessions" => {
            app.view = View::Sessions;
            None
        }
        "help" | "h" => {
            app.help_scroll = 0;
            app.view = View::Help;
            None
        }
        "perm" | "permissions" => {
            let messages = ctx.extension.messages(app.prompt_history.len());
            let eng = ctx.engine.lock().unwrap();
            let grants: Vec<String> = eng
                .grants()
                .iter()
                .map(|(t, p)| format!("{t} sur {}", p.as_deref().unwrap_or("*")))
                .collect();
            let (default, rules, read_only) = eng.policy();
            let mode = |value| match value {
                crate::config::AskMode::Ask => "confirmation",
                crate::config::AskMode::Allow => "allowed",
                crate::config::AskMode::Deny => "denied",
            };
            let mut out = vec![format!(
                "Default · {} · {messages} message(s) · {} tool call(s)",
                mode(default),
                app.tools.len()
            )];
            for rule in rules {
                out.push(format!(
                    "{} {} · {}",
                    rule.tool,
                    rule.pattern.as_deref().unwrap_or("*"),
                    mode(rule.mode)
                ));
            }
            if !read_only.is_empty() {
                out.push(format!("Read only · {}", read_only.iter().map(|p|p.as_str()).collect::<Vec<_>>().join(", ")));
            }
            if grants.is_empty() {
                out.push("No saved approvals".into());
            } else {
                out.push(format!("Saved approvals · {}", grants.join(", ")));
            }
            Some(out.join("\n"))
        }
        "logs" | "log" => {
            let lvl = match arg.to_lowercase().as_str() {
                "" => Some(bus.cycle_min_level()),
                "trace" => Some(MinLevel::Trace),
                "debug" => Some(MinLevel::Debug),
                "info" => Some(MinLevel::Info),
                "warn" | "warning" => Some(MinLevel::Warn),
                "error" => Some(MinLevel::Error),
                _ => None,
            };
            match lvl {
                Some(l) => {
                    bus.set_min_level(l);
                    Some(format!(
                        "Log · {} ({} entries)",
                        l.label(),
                        bus.snapshot().map(|entries| entries.len()).unwrap_or(0)
                    ))
                }
                None => Some(format!(
                    "Unknown level. Choose trace, debug, info, warn or error. Current level · {}",
                    bus.min_level().label()
                )),
            }
        }
        "params" => {
            app.view = View::Params;
            let n = params.params.len();
            Some(format!("{n} parameters · Press Tab to review them"))
        }
        "" => None,
        other => Some(
            ctx.extension
                .command(other, &app.model, arg)
                .unwrap_or_else(|| format!("Unknown command /{other} · Type /help for commands")),
        ),
    };
    reply.map_or(Response::View, Response::Message)
}

use crate::ui::app::LineKind;
use omnifile::desktop::json::document;
use std::{
    fs,
    io::{self, Write},
};

use crate::runtime::platform::{checked, read_text};
pub(super) fn saved_sessions() -> io::Result<Vec<std::path::PathBuf>> {
    let dir = crate::platform::data_local_dir()
        .ok_or_else(|| io::Error::other("Data directory unavailable"))?
        .join("clivaris/sessions");
    if !dir.try_exists()? {
        return Ok(Vec::new());
    }
    let mut files = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

fn session<S: Presentation>(
    app: &mut App<S>,
    name: &str,
    arg: &str,
    ctx: &Context<impl Extension<S>>,
) -> io::Result<String> {
    let dir = crate::platform::data_local_dir()
        .ok_or_else(|| io::Error::other("Data directory unavailable"))?
        .join("clivaris/sessions");
    if name == "sessions" {
        let files = saved_sessions()?;
        if files.is_empty() {
            return Ok("No saved sessions".into());
        }
        return Ok(files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
    }
    let path = if arg.is_empty() {
        if name != "save" {
            return Err(io::Error::other("Specify a session file"));
        }
        fs::create_dir_all(&dir)?;
        dir.join(format!("{}.json", crate::platform::id()))
    } else {
        app.cwd.join(arg)
    };
    if name == "import" {
        let path = path.canonicalize()?;
        checked(&ctx.engine.lock().unwrap(), &app.cwd, &path, "read")?;
        let rows: primaris::Vector<primaris::Vector<primaris::scratch::string::Utf8String<std::alloc::System>,std::alloc::System>,std::alloc::System> = document::from_str(&read_text(&path, 8 * 1024 * 1024)?, std::alloc::System).map_err(io::Error::other)?;
        if !rows.first().is_some_and(|r| r.len() == 1 && r[0].as_str() == "clivaris-session-v1") {
            return Err(io::Error::other("Unknown session format"));
        }
        let mut lines = vec![];
        let mut prompts = vec![];
        let mut messages = vec![];
        for row in rows.into_iter().skip(1) {
            if row.len() != 2 { return Err(io::Error::other("Invalid session")); }
            let kind = row[0].as_str().to_owned();
            let text = row[1].as_str().to_owned();
            if text
                .chars()
                .chain(kind.chars())
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err(io::Error::other(
                    "Control characters are not allowed in sessions",
                ));
            }
            let kind = match kind.as_str() {
                "prompt" => {
                    prompts.push(text);
                    continue;
                }
                "user" | "assistant" => {
                    messages.push((kind, text));
                    continue;
                }
                "User" => LineKind::User,
                "Assistant" => LineKind::Assistant,
                "System" => LineKind::System,
                "ToolOk" => LineKind::ToolOk,
                "ToolErr" => LineKind::ToolErr,
                "ToolDenied" => LineKind::ToolDenied,
                "Reasoning" => LineKind::Reasoning,
                k if k.starts_with("block:") => LineKind::Block(k[6..].to_string()),
                _ => return Err(io::Error::other("Unknown line type")),
            };
            lines.push(crate::ui::app::Line { kind, text });
        }
        ctx.extension.reset(&mut app.state);
        ctx.extension.restore(&mut app.state, messages);
        app.messages_sent = lines.iter().filter(|l| l.kind == LineKind::User).count();
        app.lines = lines;
        app.prompt_history = prompts;
        app.prompt_cursor = app.prompt_history.len();
        app.prompt_draft.clear();
        app.tools.clear();
        app.session_id = crate::platform::id();
        app.chat_scroll = 0;
        app.view = View::Chat;
        return Ok(format!("Session restored · {}", path.display()));
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid destination"))?
        .canonicalize()?;
    let target = parent.join(
        path.file_name()
            .ok_or_else(|| io::Error::other("File name required"))?,
    );
    let engine = ctx.engine.lock().unwrap();
    for p in [&target, target.strip_prefix(&app.cwd).unwrap_or(&target)] {
        if let crate::permissions::Decision::Deny(msg) =
            engine.evaluate("write", &p.to_string_lossy()).map_err(|e| io::Error::other(format!("Permission evaluation failed: {e:?}")))?
        {
            return Err(io::Error::other(msg.as_str().to_owned()));
        }
    }
    drop(engine);
    let mut rows = vec![vec!["clivaris-session-v1".to_string()]];
    rows.extend(
        app.prompt_history
            .iter()
            .map(|p| vec!["prompt".into(), p.clone()]),
    );
    rows.extend(app.lines.iter().map(|l| {
        vec![
            match &l.kind {
                LineKind::Block(title) => format!("block:{title}"),
                k => format!("{k:?}"),
            },
            l.text.clone(),
        ]
    }));
    rows.extend(ctx.extension.transcript());
    let data = crate::session::encode_session_rows(rows.iter().map(|row| row.iter().map(String::as_str)), std::alloc::System).map_err(io::Error::other)?;
    if data.len() > 8 * 1024 * 1024 {
        return Err(io::Error::other("Session too large"));
    }
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    if let Err(e) = file.write_all(&data) {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(e);
    }
    Ok(format!("Session saved · {}", path.display()))
}
