use crate::runtime::files::{json_field, json_object};
use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::{scratch::string::Utf8String, GateAllocError};

pub struct AgentConfig<A: GlobalAlloc + Copy> {
    pub model: Utf8String<A>,
    pub endpoint: Utf8String<A>,
    pub temperature: f64,
    pub max_tokens: u32,
    pub context_size: u32,
    pub max_iterations: u32,
    pub system_prompt: Utf8String<A>,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> AgentConfig<A> {
    pub fn new(allocator: A) -> Result<Self, GateAllocError> {
        Ok(Self {
            model: Utf8String::try_from_str("qwen2.5-coder:7b", allocator)?,
            endpoint: Utf8String::try_from_str("http://127.0.0.1:11434", allocator)?,
            temperature: 0.2,
            max_tokens: 4096,
            context_size: 32768,
            max_iterations: 12,
            system_prompt: Utf8String::try_from_str(DEFAULT_SYSTEM_PROMPT, allocator)?,
            allocator,
        })
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        let a = self.allocator;
        Ok(Self {
            model: Utf8String::try_from_str(&self.model, a)?,
            endpoint: Utf8String::try_from_str(&self.endpoint, a)?,
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            context_size: self.context_size,
            max_iterations: self.max_iterations,
            system_prompt: Utf8String::try_from_str(&self.system_prompt, a)?,
            allocator: a,
        })
    }
}
impl<A: GlobalAlloc + Copy> Clone for AgentConfig<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("agent configuration allocation")
    }
}
impl<A: GlobalAlloc + Copy + Default> Default for AgentConfig<A> {
    fn default() -> Self {
        Self::new(A::default()).expect("agent configuration allocation")
    }
}

pub const DEFAULT_SYSTEM_PROMPT: &str = r#"You are Clivaris, a fully local coding agent operating inside a terminal.

Environment:
- You run on the user's machine. Nothing is sent to the cloud.
- You act through tools. You never claim to have changed a file without calling a tool.

Tool protocol:
Respond with a single JSON object when you want to act:

{"tool":"edit","args":{"path":"src/main.rs","old":"...","new":"..."}}

After each tool result you will be given the outcome and asked again. Keep going until
the task is complete, then reply with prose and no JSON.

Rules:
- Prefer `edit` over `write` for existing files; `edit` fails if `old` is not found verbatim.
- Read a file before editing it. Never guess its contents.
- Make the smallest change that solves the task.
- Explain what you changed and why, in your final message.
"#;

impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for AgentConfig<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("model", self.model.as_str().encode(allocator)?, allocator)?;
        v.try_insert(
            "endpoint",
            self.endpoint.as_str().encode(allocator)?,
            allocator,
        )?;
        v.try_insert(
            "temperature",
            self.temperature.encode(allocator)?,
            allocator,
        )?;
        v.try_insert("max_tokens", self.max_tokens.encode(allocator)?, allocator)?;
        v.try_insert(
            "context_size",
            self.context_size.encode(allocator)?,
            allocator,
        )?;
        v.try_insert(
            "max_iterations",
            self.max_iterations.encode(allocator)?,
            allocator,
        )?;
        v.try_insert(
            "system_prompt",
            self.system_prompt.as_str().encode(allocator)?,
            allocator,
        )?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for AgentConfig<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        Ok(Self {
            model: json_field(&mut fields, "model", allocator)?,
            endpoint: json_field(&mut fields, "endpoint", allocator)?,
            temperature: json_field(&mut fields, "temperature", allocator)?,
            max_tokens: json_field(&mut fields, "max_tokens", allocator)?,
            context_size: json_field(&mut fields, "context_size", allocator)?,
            max_iterations: json_field(&mut fields, "max_iterations", allocator)?,
            system_prompt: json_field(&mut fields, "system_prompt", allocator)?,
            allocator,
        })
    }
}
