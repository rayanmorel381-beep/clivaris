pub use crate::services::ai::agent::AgentEvent;

#[derive(Debug)]
pub enum UiEvent<E = AgentEvent> {
    Closed,
    Key(crate::input::KeyEvent),
    Tick,
    Resize,
    Paste(String),
    Agent(E),
}
