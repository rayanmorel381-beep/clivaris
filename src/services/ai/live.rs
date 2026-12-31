//! Optional in-memory handoff for an embedded assistant. The host chooses
//! when a validated update is ready and owns the private transfer channel.
use clivaris::services::ai::session::Message;
use super::presentation::State;
use clivaris::runtime::files::{json_field, json_object};
use crate::{
    patch::PatchStore,
    ui::app::{App, Line, LineKind, Modal, ToolEntry, View},
};
use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{self, Decode, Encode, Value},
};
use primaris::{scratch::string::Utf8String, Vector};
use std::{
    io,
    time::{Duration, Instant},
};

pub trait Updates {
    /// Wake the UI when an update is ready. Retry while the user is busy.
    fn start(&mut self, wake: Box<dyn Fn() -> bool + Send>) -> io::Result<Option<Vec<u8>>>;
    fn pending(&mut self) -> bool;
    /// Optional explicit terminal command, outside of the agent history.
    fn command(&self, _command: &str) -> Option<String> {
        None
    }
    /// Only a successful handoff can ask the terminal to leave raw mode.
    fn stage(&mut self, bytes: Vec<u8>) -> io::Result<()>;
}

pub(super) fn can_transfer(app: &App<State>, last_key: Option<Instant>) -> bool {
    !app.busy
        && app.streaming.is_empty()
        && matches!(app.modal, Modal::None)
        && last_key.is_none_or(|t| t.elapsed() >= Duration::from_millis(450))
}

// Keep the rendered transcript distinct from the LLM messages. For example,
// command output belongs to the former and tool-call IDs to the latter.
// The next process always loads its own configuration and permissions.
struct Snapshot {
    session_id: String,
    messages: Vec<Message<std::alloc::System>>,
    lines: Vec<Line>,
    tools: Vec<ToolEntry>,
    view: View,
    patches: PatchStore,
    input: String,
    cursor: usize,
    prompt_history: Vec<String>,
    prompt_cursor: usize,
    prompt_draft: String,
    messages_sent: usize,
    sidebar: bool,
    timestamps: bool,
    scroll: u16,
}

pub(super) fn capture(app: &App<State>, patches: &PatchStore) -> io::Result<Vec<u8>> {
    let allocator = std::alloc::System;
    let encoded = || -> Result<Vector<u8, std::alloc::System>, clivaris::runtime::files::JsonFailure<std::alloc::System>> {
        let mut report = Value::Null;
        let compact=|error|clivaris::runtime::files::JsonFailure::from_codec(error,allocator);
        let mut history = Vector::try_with_capacity(app.prompt_history.len(), allocator)?;
        for entry in &app.prompt_history {
            history.try_push(entry.as_str())?;
        }
        report.try_insert(
            "session_id",
            app.session_id.as_str().encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert(
            "messages",
            app.state.history.as_slice().encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert("lines", app.lines.as_slice().encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("tools", app.tools.as_slice().encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("view", app.view.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("patches", patches.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("input", app.input.as_str().encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("cursor", app.cursor.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert("prompt_history", history.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert(
            "prompt_cursor",
            app.prompt_cursor.encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert(
            "prompt_draft",
            app.prompt_draft.as_str().encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert(
            "messages_sent",
            app.messages_sent.encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert("sidebar", app.sidebar_visible.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        report.try_insert(
            "timestamps",
            app.show_timestamps.encode(allocator).map_err(compact)?,
            allocator,
        ).map_err(compact)?;
        report.try_insert("scroll", app.chat_scroll.encode(allocator).map_err(compact)?, allocator).map_err(compact)?;
        document::to_vec(&report, allocator).map_err(compact)
    };
    Ok(encoded().map_err(io::Error::other)?.as_slice().to_vec())
}

pub(super) fn restore(
    bytes: &[u8],
    app: &mut App<State>,
    patches: &mut PatchStore,
) -> io::Result<()> {
    let state: Snapshot =
        document::from_slice(bytes, std::alloc::System).map_err(io::Error::other)?;
    if !state.input.is_char_boundary(state.cursor)
        || state.prompt_cursor > state.prompt_history.len()
    {
        return Err(io::Error::other("Invalid saved prompt cursor"));
    }
    app.session_id = state.session_id;
    app.state.history = state.messages;
    app.lines = state.lines;
    app.tools = state.tools;
    app.view = state.view;
    app.input = state.input;
    app.cursor = state.cursor;
    app.prompt_history = state.prompt_history;
    app.prompt_cursor = state.prompt_cursor;
    app.prompt_draft = state.prompt_draft;
    app.messages_sent = state.messages_sent;
    app.sidebar_visible = state.sidebar;
    app.show_timestamps = state.timestamps;
    app.chat_scroll = state.scroll;
    *patches = state.patches;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::ToolCall;
    #[test]
    fn transfer_preserves_draft_messages_and_undo_but_waits_for_the_turn() {
        let dir = crate::runtime::platform::TemporaryDirectory::new().unwrap();
        let cwd = dir.path().to_owned();
        let mut a = App::with_state(cwd.clone(), "before".into(), State::default());
        let mut p = PatchStore::new(cwd.clone());
        let path = cwd.join("example.txt");
        p.apply(&path, "write", Some("hello".into())).unwrap();
        a.state.history.push(Message::user("été", std::alloc::System).expect("message allocation"));
        let mut m = Message::assistant("ok", std::alloc::System).expect("message allocation");
        m.tool_calls.try_push(ToolCall::new("id42", "inspect", "{}", std::alloc::System).unwrap()).unwrap();
        a.state.history.push(m);
        a.state
            .history
            .push(Message::tool_result("id42", "inspect", "test", std::alloc::System).unwrap());
        a.push(LineKind::User, "été");
        a.input = "Brouillon 🦀".into();
        a.cursor = a.input.len();
        a.busy = true;
        assert!(!can_transfer(&a, None));
        a.busy = false;
        assert!(!can_transfer(&a, Some(Instant::now())));
        assert!(can_transfer(&a, None));
        a.modal = Modal::YesNo {
            title: "pending".into(),
            body: "?".into(),
        };
        assert!(!can_transfer(&a, None));
        a.modal = Modal::None;
        let bytes = capture(&a, &p).unwrap();
        let mut b = App::with_state(cwd.clone(), "after".into(), State::default());
        let mut other = PatchStore::new(cwd);
        assert!(restore(&bytes[..bytes.len() / 2], &mut b, &mut other).is_err());
        restore(&bytes, &mut b, &mut other).unwrap();
        assert_eq!(b.session_id, a.session_id);
        assert_eq!(b.model, "after");
        assert_eq!(b.cursor, b.input.len());
        assert_eq!(b.input, a.input);
        assert_eq!(b.lines[0].text, "été");
        assert_eq!(b.state.history[1].tool_calls[0].id.as_str(), "id42");
        assert_eq!(b.state.history[2].tool_call_id.as_deref(), Some("id42"));
        other.undo().unwrap();
        assert!(!path.exists());
    }
}

/// Save only submitted conversation and visible inference errors in the same
/// format as /save. No draft, tool arguments, grants, patch contents or logs.
pub(super) fn save_dialogue(app: &App<State>, dir: &std::path::Path) -> io::Result<()> {
    use crate::{session::Role, ui::app::LineKind};
    use std::{fs, io::Write, os::unix::fs::DirBuilderExt};
    if app.session_id.is_empty()
        || !app
            .session_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(io::Error::other("Invalid session ID"));
    }
    let mut rows = vec![vec!["clivaris-session-v1".to_owned()]];
    let mut add = |kind: &str, text: &str| {
        let safe: String = text
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
            .collect();
        rows.push(vec![kind.to_owned(), safe]);
    };
    for line in &app.lines {
        match line.kind {
            LineKind::User => {
                add("prompt", &line.text);
                add("User", &line.text);
            }
            LineKind::Assistant => add("Assistant", &line.text),
            LineKind::ToolErr => add("ToolErr", &line.text),
            _ => (),
        }
    }
    // Preserve partial display text without feeding unfinished replies back
    // into the model after an import.
    if !app.streaming.is_empty() {
        add("Assistant", &app.streaming);
    }
    for msg in &app.state.history {
        match msg.role {
            Role::User => add("user", &msg.content),
            Role::Assistant if msg.tool_calls.is_empty() => add("assistant", &msg.content),
            _ => (),
        }
    }
    let allocator = std::alloc::System;
    let bytes = crate::session::encode_session_rows(rows.iter().map(|row| row.iter().map(String::as_str)), allocator).map_err(io::Error::other)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(io::Error::other("Session exceeds Clivaris import size"));
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let path = dir.join(format!("veyma-{}.json", app.session_id));
    let mut tmp = crate::runtime::platform::TemporaryFile::new_in(dir)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_data()?;
    tmp.persist(path)?;
    Ok(())
}

#[test]
fn autosave_keeps_failed_stream_visible_and_draft_private() {
    use crate::ui::app::LineKind;
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::runtime::platform::TemporaryDirectory::new().unwrap();
    let mut a = App::with_state(dir.path().to_owned(), "test".into(), State::default());
    a.input = "draft-must-not-leak".into();
    a.push(LineKind::User, "une question");
    a.streaming = "réponse en cours".into();
    a.state.history.push(Message::user("une question", std::alloc::System).expect("message allocation"));
    save_dialogue(&a, dir.path()).unwrap();
    a.flush_stream();
    a.push(LineKind::ToolErr, "génération interrompue");
    save_dialogue(&a, dir.path()).unwrap();
    let path = dir.path().join(format!("veyma-{}.json", a.session_id));
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let text = std::fs::read_to_string(path).unwrap();
    let rows: Vector<
        Vector<Utf8String<std::alloc::System>, std::alloc::System>,
        std::alloc::System,
    > = document::from_str(&text, std::alloc::System).unwrap();
    assert_eq!(rows[0][0].as_str(), "clivaris-session-v1");
    assert!(rows
        .iter()
        .any(|r| r[0].as_str() == "Assistant" && r[1].as_str() == "réponse en cours"));
    assert!(rows.iter().any(|r| r[0].as_str() == "ToolErr"));
    assert!(!rows.iter().any(|r| r[0].as_str() == "assistant"));
    assert!(!text.contains("draft-must-not-leak"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

impl<A: GlobalAlloc + Copy> Encode<A> for Line {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("kind", self.kind.encode(allocator)?, allocator)?;
        v.try_insert("text", self.text.as_str().encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Line {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            kind: json_field(&mut f, "kind", allocator)?,
            text: json_field::<Utf8String<A>, _>(&mut f, "text", allocator)?
                .as_str()
                .to_owned(),
        })
    }
}
impl<A: GlobalAlloc + Copy> Encode<A> for ToolEntry {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("name", self.name.as_str().encode(allocator)?, allocator)?;
        v.try_insert(
            "summary",
            self.summary.as_str().encode(allocator)?,
            allocator,
        )?;
        v.try_insert("ok", self.ok.encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for ToolEntry {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            name: json_field::<Utf8String<A>, _>(&mut f, "name", allocator)?
                .as_str()
                .to_owned(),
            summary: json_field::<Utf8String<A>, _>(&mut f, "summary", allocator)?
                .as_str()
                .to_owned(),
            ok: json_field(&mut f, "ok", allocator)?,
        })
    }
}
impl<A: GlobalAlloc + Copy> Encode<A> for View {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        match self {
            Self::Chat => "Chat",
            Self::Params => "Params",
            Self::Changes => "Changes",
            Self::Sessions => "Sessions",
            Self::Help => "Help",
        }
        .encode(allocator)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for View {
    fn decode(value: Value<A>, _: A) -> Result<Self, ConvertError> {
        match value.as_str() {
            Some("Chat") => Ok(Self::Chat),
            Some("Params") => Ok(Self::Params),
            Some("Changes") => Ok(Self::Changes),
            Some("Sessions") => Ok(Self::Sessions),
            Some("Help") => Ok(Self::Help),
            _ => Err(ConvertError::structure("Unknown View")),
        }
    }
}
impl<A: GlobalAlloc + Copy> Encode<A> for LineKind {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        match self {
            Self::User => "User",
            Self::Assistant => "Assistant",
            Self::Reasoning => "Reasoning",
            Self::ToolOk => "ToolOk",
            Self::ToolErr => "ToolErr",
            Self::ToolDenied => "ToolDenied",
            Self::System => "System",
            Self::Block(text) => {
                let mut v = Value::Null;
                v.try_insert("Block", text.as_str().encode(allocator)?, allocator)?;
                return Ok(v);
            }
        }
        .encode(allocator)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for LineKind {
    fn decode(value: Value<A>, _: A) -> Result<Self, ConvertError> {
        if let Value::Object(mut fields) = value {
            if fields.len() == 1 {
                if let Some(Value::String(text)) = fields.remove("Block") {
                    return Ok(Self::Block(text.as_str().to_owned()));
                }
            }
            return Err(ConvertError::structure("Unknown LineKind"));
        }
        match value.as_str() {
            Some("User") => Ok(Self::User),
            Some("Assistant") => Ok(Self::Assistant),
            Some("Reasoning") => Ok(Self::Reasoning),
            Some("ToolOk") => Ok(Self::ToolOk),
            Some("ToolErr") => Ok(Self::ToolErr),
            Some("ToolDenied") => Ok(Self::ToolDenied),
            Some("System") => Ok(Self::System),
            _ => Err(ConvertError::structure("Unknown LineKind")),
        }
    }
}
impl Decode<std::alloc::System> for Snapshot {
    fn decode(value: Value<std::alloc::System>, allocator: std::alloc::System) -> Result<Self, ConvertError> {
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            session_id: json_field::<Utf8String<std::alloc::System>, _>(&mut f, "session_id", allocator)?
                .as_str()
                .to_owned(),
            messages: json_field::<Vector<Message<std::alloc::System>, std::alloc::System>, _>(&mut f, "messages", allocator)?
                .into_iter()
                .collect(),
            lines: json_field::<Vector<Line, std::alloc::System>, _>(&mut f, "lines", allocator)?
                .into_iter()
                .collect(),
            tools: json_field::<Vector<ToolEntry, std::alloc::System>, _>(&mut f, "tools", allocator)?
                .into_iter()
                .collect(),
            view: json_field(&mut f, "view", allocator)?,
            patches: json_field(&mut f, "patches", allocator)?,
            input: json_field::<Utf8String<std::alloc::System>, _>(&mut f, "input", allocator)?
                .as_str()
                .to_owned(),
            cursor: json_field(&mut f, "cursor", allocator)?,
            prompt_history: json_field::<Vector<Utf8String<std::alloc::System>, std::alloc::System>, _>(
                &mut f,
                "prompt_history",
                allocator,
            )?
            .into_iter()
            .map(|v| v.as_str().to_owned())
            .collect(),
            prompt_cursor: json_field(&mut f, "prompt_cursor", allocator)?,
            prompt_draft: json_field::<Utf8String<std::alloc::System>, _>(&mut f, "prompt_draft", allocator)?
                .as_str()
                .to_owned(),
            messages_sent: json_field(&mut f, "messages_sent", allocator)?,
            sidebar: json_field(&mut f, "sidebar", allocator)?,
            timestamps: json_field(&mut f, "timestamps", allocator)?,
            scroll: json_field(&mut f, "scroll", allocator)?,
        })
    }
}
