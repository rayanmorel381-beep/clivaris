//! Shared by application callers and the interactive terminal.
use super::{app::Extension, Entry};
use crate::{services::ai::presentation::State, session::Message};
use std::sync::{Arc, Mutex};

pub const COMMANDS: &[Entry] = &[("/model", "show the connected model")];

#[derive(Default, Clone)]
pub struct Conversation(pub Arc<Mutex<Vec<Message<std::alloc::System>>>>);

impl Extension<State> for Conversation {
    fn transcript(&self) -> Vec<Vec<String>> {
        use crate::session::Role;
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|m| match m.role {
                Role::User => Some(vec!["user".into(), m.content.as_str().to_owned()]),
                Role::Assistant => Some(vec!["assistant".into(), m.content.as_str().to_owned()]),
                _ => None,
            })
            .collect()
    }
    fn restore(&self, state: &mut State, messages: Vec<(String, String)>) {
        let restored: Vec<_> = messages
            .into_iter()
            .map(|(role, text)| {
                if role == "user" {
                    Message::user(text, std::alloc::System).expect("message allocation")
                } else {
                    Message::assistant(text, std::alloc::System).expect("message allocation")
                }
            })
            .collect();
        state.history = restored.clone();
        *self.0.lock().unwrap() = restored;
    }
    fn reset(&self, state: &mut State) {
        self.0.lock().unwrap().clear();
        state.history.clear();
    }
    fn messages(&self, _: usize) -> usize {
        self.0.lock().unwrap().len()
    }
    fn command(&self, name: &str, model: &str, arg: &str) -> Option<String> {
        (name == "model").then(|| {
            if arg.is_empty() {
                format!("Current model · {model}")
            } else {
                format!("Current model · {model} · This connector cannot switch models")
            }
        })
    }
}
