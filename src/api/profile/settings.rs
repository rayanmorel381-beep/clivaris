use crate::runtime::{
    config::{EditorConfig, PermissionsConfig},
    files::json_object,
};
pub use crate::services::ai::settings::{AgentConfig, DEFAULT_SYSTEM_PROMPT};
use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::GateAllocError;

pub struct Config<A: GlobalAlloc + Copy> {
    pub agent: AgentConfig<A>,
    pub permissions: PermissionsConfig<A>,
    pub editor: EditorConfig,
}
impl<A: GlobalAlloc + Copy> Config<A> {
    pub fn new(allocator: A) -> Result<Self, GateAllocError> {
        Ok(Self {
            agent: AgentConfig::new(allocator)?,
            permissions: PermissionsConfig::new(allocator)?,
            editor: EditorConfig::default(),
        })
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        Ok(Self {
            agent: self.agent.try_clone()?,
            permissions: self.permissions.try_clone()?,
            editor: self.editor.clone(),
        })
    }
}
impl<A: GlobalAlloc + Copy> Clone for Config<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("configuration allocation")
    }
}
impl<A: GlobalAlloc + Copy + Default> Default for Config<A> {
    fn default() -> Self {
        Self::new(A::default()).expect("configuration allocation")
    }
}
impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for Config<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("agent", self.agent.encode(allocator)?, allocator)?;
        v.try_insert(
            "permissions",
            self.permissions.encode(allocator)?,
            allocator,
        )?;
        v.try_insert("editor", self.editor.encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Config<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        Ok(Self {
            agent: match fields.remove("agent") {
                Some(v) => AgentConfig::decode(v, allocator)?,
                None => AgentConfig::new(allocator)?,
            },
            permissions: match fields.remove("permissions") {
                Some(v) => PermissionsConfig::decode(v, allocator)?,
                None => PermissionsConfig::new(allocator)?,
            },
            editor: match fields.remove("editor") {
                Some(v) => EditorConfig::decode(v, allocator)?,
                None => EditorConfig::default(),
            },
        })
    }
}
