use super::session::Message;
use core::{alloc::GlobalAlloc, fmt};
use primaris::{scratch::string::Utf8String, GateAllocError};

pub enum InferenceError<A: GlobalAlloc + Copy> {
    Unavailable(&'static str),
    Message(Utf8String<A>),
    Allocation(GateAllocError),
}
impl<A: GlobalAlloc + Copy> From<GateAllocError> for InferenceError<A> {
    fn from(error: GateAllocError) -> Self {
        Self::Allocation(error)
    }
}
impl<A: GlobalAlloc + Copy> fmt::Display for InferenceError<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(text) => out.write_str(text),
            Self::Message(text) => out.write_str(text),
            Self::Allocation(error) => write!(out, "Inference allocation failed: {error:?}"),
        }
    }
}
impl<A: GlobalAlloc + Copy> fmt::Debug for InferenceError<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, out)
    }
}
impl<A: GlobalAlloc + Copy> core::error::Error for InferenceError<A> {}

/// The host supplies its resident inference engine and synchronous streaming callbacks.
pub trait LlmClient<A: GlobalAlloc + Copy>: Send + Sync {
    fn model_name(&self) -> &str;
    fn complete(
        &self,
        messages: &[Message<A>],
        system: &str,
        on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
        allocator: A,
    ) -> Result<Utf8String<A>, InferenceError<A>>;
    fn complete_with_progress(
        &self,
        messages: &[Message<A>],
        system: &str,
        on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
        _progress: &(dyn Fn(&str) + Send + Sync),
        allocator: A,
    ) -> Result<Utf8String<A>, InferenceError<A>> {
        self.complete(messages, system, on_delta, allocator)
    }
}

/// No implicit inference backend is started by the library.
pub struct NotWired;
impl<A: GlobalAlloc + Copy> LlmClient<A> for NotWired {
    fn model_name(&self) -> &str {
        "disconnected"
    }
    fn complete(
        &self,
        _messages: &[Message<A>],
        _system: &str,
        _on_delta: Option<&(dyn Fn(&str) + Send + Sync)>,
        _: A,
    ) -> Result<Utf8String<A>, InferenceError<A>> {
        Err(InferenceError::Unavailable("No inference engine connected.\nImplement LlmClient::complete for your local engine in src/services/ai/llm.rs."))
    }
}
