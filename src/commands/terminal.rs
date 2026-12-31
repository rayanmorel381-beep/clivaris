use crate::terminal::theme::Theme;
use crate::ui::app::{App, Presentation};

impl<S: Presentation> App<S> {
    pub fn theme_command(&mut self, text: &str) -> Option<String> {
        let mut words = text.split_whitespace();
        let command = words.next()?;
        let current = self.theme.as_ref()?;
        if command == "/fond" || command == "/background" {
            let Some(name) = words.next() else {
                return Some(format!(
                    "Background · {} · /background <name> · auto · black · solid · {}",
                    self.background.name(),
                    Theme::names().collect::<Vec<_>>().join(" · ")
                ));
            };
            let Some(background) = crate::terminal::background::Background::named(name)
                .filter(|_| words.next().is_none())
            else {
                return Some("Unknown background. Type /background to see the list.".into());
            };
            let mut reply = format!("Active background · {}", background.name());
            if let Err(error) = Theme::remember("background", background.name()) {
                reply.push_str(&format!(" (this session only, {error})"));
            }
            self.background = background;
            self.chat_scroll = 0;
            return Some(reply);
        }
        if command != "/theme" {
            return None;
        }
        let Some(name) = words.next() else {
            return Some(format!(
                "{} · /theme <name> · {} · default",
                current.name(),
                Theme::names().collect::<Vec<_>>().join(" · ")
            ));
        };
        let Some(theme) = Theme::named(name).filter(|_| words.next().is_none()) else {
            return Some("Unknown theme. Type /theme to see the list.".into());
        };
        let mut reply = format!("Active theme · {}", theme.name());
        if let Err(error) = Theme::remember("theme", theme.name()) {
            reply.push_str(&format!(" (this session only, {error})"));
        }
        self.theme = Some(theme);
        self.chat_scroll = 0;
        Some(reply)
    }
}

use super::{
    app::{self, Context, Extension},
    Response,
};
use crate::ui::app::{KeyOutcome, Modal, View};

pub fn execute<S: Presentation>(
    app: &mut App<S>,
    text: &str,
    ctx: &Context<impl Extension<S>>,
    interactive: bool,
) -> Response {
    if let Some(reply) = app.theme_command(text) {
        return Response::Message(reply);
    }
    let mut parts = text
        .trim()
        .trim_start_matches('/')
        .splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or_default().to_lowercase();
    let arg = parts.next().unwrap_or_default().trim();
    if text.trim_start().starts_with('/') && app.state.standard_commands() && name == "desktop" {
        return Response::Message(match crate::application::desktop::run() {
            Ok(()) => "Menu closed".into(),
            Err(e) => e.to_string(),
        });
    }
    if text.trim_start().starts_with('/')
        && app.state.standard_commands()
        && super::REMOTE
            .iter()
            .any(|(cmd, _)| cmd.strip_prefix('/') == Some(&name))
    {
        if interactive
            && matches!(
                name.as_str(),
                "usb" | "phone" | "screen" | "control" | "remote"
            )
        {
            if let Some(remote) = &crate::application::SERVICES.remote {
                let mut args = match arguments(arg) {
                    Ok(v) => v,
                    Err(e) => return Response::Message(e.to_string()),
                };
                let action = if name == "remote" && !args.is_empty() {
                    args.remove(0)
                } else {
                    name.clone()
                };
                if matches!(action.as_str(), "usb" | "phone" | "screen" | "control")
                    && !args.iter().any(|a| matches!(a.as_str(), "-h" | "--help"))
                {
                    if app.busy {
                        return Response::Message("Wait for the current task to finish.".into());
                    }
                    match (remote.device)(&action, &args) {
                        Ok(Some(flow)) => {
                            app.modal = crate::ui::app::Modal::Device {
                                flow,
                                input: Default::default(),
                            };
                            return Response::View;
                        }
                        Ok(None) => (),
                        Err(e) => return Response::Message(format!("{e:#}")),
                    }
                }
            }
        }
        return Response::Message(remote(&app.cwd, &name, arg).unwrap_or_else(|e| e.to_string()));
    }
    if interactive && !app.busy && app.state.standard_commands() && arg.is_empty() {
        match name.as_str() {
            "search" => {
                app.modal = Modal::Prompt { title: "Search the session".into(), value: String::new() };
                return Response::View;
            }
            "import" => {
                let items = match app::saved_sessions() {
                    Ok(paths) => paths.into_iter().filter_map(|path| {
                        Some((path.file_name()?.to_str()?.to_owned(), path.to_str()?.to_owned()))
                    }).collect::<Vec<_>>(),
                    Err(error) => return Response::Message(error.to_string()),
                };
                if items.is_empty() {
                    return Response::Message("No saved sessions".into());
                }
                app.modal = Modal::Picker { items, cursor: 0, filter: String::new() };
                return Response::View;
            }
            "revert" if !ctx.patches.read().unwrap().patches().is_empty() => {
                app.modal = Modal::YesNo { title: "Restore modified files".into(), body: "Restore all tracked changes?".into() };
                return Response::View;
            }
            _ => {}
        }
    }
    if !interactive {
        app.record_prompt(text.trim());
    }
    let result = app::execute(app, &name, arg, ctx);
    if interactive || matches!(result, Response::Quit) {
        return result;
    }
    let output = match name.as_str() {
        "params" => ctx
            .params
            .params
            .iter()
            .map(|p| format!("{} = {}", p.name, p.value))
            .collect::<Vec<_>>()
            .join("\n"),
        _ if matches!(result, Response::View) => match app.view {
            View::Help => super::help(&app.state),
            View::Changes => {
                let changes = ctx.patches.read().unwrap().summary();
                if changes.is_empty() {
                    "No changes".into()
                } else {
                    changes
                        .iter()
                        .map(|(path, kind, ..)| format!("{} {}", kind.label(), path.display()))
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            View::Sessions => format!("session {} · {}", app.session_id, app.cwd.display()),
            _ => return result,
        },
        _ => return result,
    };
    Response::Message(output)
}

pub fn resolve_modal<S: Presentation>(
    app: &mut App<S>,
    outcome: KeyOutcome,
    ctx: &Context<impl Extension<S>>,
) -> Response {
    let modal = std::mem::replace(&mut app.modal, Modal::None);
    match (modal, outcome) {
        (Modal::YesNo { .. }, KeyOutcome::YesNoModal(true)) => app::execute(app, "revert", "", ctx),
        (Modal::YesNo { .. }, KeyOutcome::YesNoModal(false)) => Response::Message("Restore cancelled".into()),
        (Modal::Prompt { .. }, KeyOutcome::PromptSubmit(value)) => app::execute(app, "search", value.trim(), ctx),
        (Modal::Picker { items, .. }, KeyOutcome::PickerPick(index)) => match items.get(index) {
            Some((_, path)) => app::execute(app, "import", path, ctx),
            None => Response::Message("No session selected".into()),
        },
        _ => Response::View,
    }
}

// Pass arguments directly to Clivaris. Quoting groups paths without shell expansion.
fn arguments(input: &str) -> std::io::Result<Vec<String>> {
    let mut args = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    for c in input.chars() {
        if escaped {
            word.push(c);
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if quote.is_none() && c.is_whitespace() {
            if !word.is_empty() {
                args.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if escaped || quote.is_some() {
        return Err(std::io::Error::other("Incomplete argument"));
    }
    if !word.is_empty() {
        args.push(word);
    }
    Ok(args)
}
fn remote(cwd: &std::path::Path, name: &str, arg: &str) -> std::io::Result<String> {
    use std::process::Command;
    let exe = std::env::current_exe()?;
    let mut args = arguments(arg)?;
    if name != "remote" {
        args.insert(0, name.to_owned());
    }
    let cmd = args.first().map(String::as_str).unwrap_or("");
    if matches!(cmd, "dev" | "terminal" | "root")
        && !args.iter().any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        Command::new("x-terminal-emulator")
            .arg("-e")
            .arg(exe)
            .arg("remote")
            .args(args)
            .current_dir(cwd)
            .spawn()?;
        return Ok("Opening remote terminal".into());
    }
    if cmd == "pair"
        && !args
            .iter()
            .any(|a| a == "--fingerprint" || a.starts_with("--fingerprint=") || a == "--help")
    {
        return Ok("Use /pair ALIAS FILE --fingerprint FINGERPRINT · Verify the fingerprint through a separate channel.".into());
    }
    let mut child = Command::new(exe);
    if cmd != "desktop" {
        child.arg("remote");
    }
    let output = child.args(args).current_dir(cwd).output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let clean: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    if !output.status.success() {
        return Err(std::io::Error::other(if clean.is_empty() {
            format!("Failed · {}", output.status)
        } else {
            clean
        }));
    }
    Ok(if clean.is_empty() {
        "Command completed".into()
    } else {
        clean
    })
}
