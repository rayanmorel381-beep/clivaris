use crate::runtime::files::JsonFailure;
use core::{alloc::GlobalAlloc, fmt, fmt::Write, time::Duration};
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::{scratch::string::Utf8String, GateAllocError, Vector};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

pub struct ToolCall<A: GlobalAlloc + Copy> {
    pub id: Utf8String<A>,
    pub name: Utf8String<A>,
    pub raw_args: Utf8String<A>,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> ToolCall<A> {
    pub fn new(id: &str, name: &str, raw_args: &str, allocator: A) -> Result<Self, GateAllocError> {
        Ok(Self {
            id: Utf8String::try_from_str(id, allocator)?,
            name: Utf8String::try_from_str(name, allocator)?,
            raw_args: Utf8String::try_from_str(raw_args, allocator)?,
            allocator,
        })
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        Self::new(&self.id, &self.name, &self.raw_args, self.allocator)
    }
}
impl<A: GlobalAlloc + Copy> Clone for ToolCall<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("tool call allocation")
    }
}
impl<A: GlobalAlloc + Copy> fmt::Debug for ToolCall<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("ToolCall")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("raw_args", &self.raw_args)
            .finish()
    }
}

pub struct Message<A: GlobalAlloc + Copy> {
    pub role: Role,
    pub content: Utf8String<A>,
    pub tool_calls: Vector<ToolCall<A>, A>,
    pub tool_call_id: Option<Utf8String<A>>,
    pub name: Option<Utf8String<A>>,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> Message<A> {
    pub fn new(role: Role, content: &str, allocator: A) -> Result<Self, GateAllocError> {
        Ok(Self {
            role,
            content: Utf8String::try_from_str(content, allocator)?,
            tool_calls: Vector::new(allocator),
            tool_call_id: None,
            name: None,
            allocator,
        })
    }
    pub fn system(content: impl AsRef<str>, allocator: A) -> Result<Self, GateAllocError> {
        Self::new(Role::System, content.as_ref(), allocator)
    }
    pub fn user(content: impl AsRef<str>, allocator: A) -> Result<Self, GateAllocError> {
        Self::new(Role::User, content.as_ref(), allocator)
    }
    pub fn assistant(content: impl AsRef<str>, allocator: A) -> Result<Self, GateAllocError> {
        Self::new(Role::Assistant, content.as_ref(), allocator)
    }
    pub fn tool_result(
        id: impl AsRef<str>,
        name: impl AsRef<str>,
        content: impl AsRef<str>,
        allocator: A,
    ) -> Result<Self, GateAllocError> {
        let mut message = Self::new(Role::Tool, content.as_ref(), allocator)?;
        message.tool_call_id = Some(Utf8String::try_from_str(id.as_ref(), allocator)?);
        message.name = Some(Utf8String::try_from_str(name.as_ref(), allocator)?);
        Ok(message)
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        let mut result = Self::new(self.role, &self.content, self.allocator)?;
        for call in &self.tool_calls {
            result.tool_calls.try_push(call.try_clone()?)?;
        }
        result.tool_call_id = self
            .tool_call_id
            .as_deref()
            .map(|text| Utf8String::try_from_str(text, self.allocator))
            .transpose()?;
        result.name = self
            .name
            .as_deref()
            .map(|text| Utf8String::try_from_str(text, self.allocator))
            .transpose()?;
        Ok(result)
    }
    pub fn to_wire<B: GlobalAlloc + Copy>(&self, allocator: B) -> Result<Value<B>, JsonFailure<B>> {
        let mut object = Value::Null;
        let role = match self.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        };
        object
            .try_insert(
                "role",
                role.encode(allocator)
                    .map_err(|e| JsonFailure::from_codec(e, allocator))?,
                allocator,
            )
            .map_err(|e| JsonFailure::from_codec(e, allocator))?;
        object
            .try_insert(
                "content",
                self.content
                    .as_str()
                    .encode(allocator)
                    .map_err(|e| JsonFailure::from_codec(e, allocator))?,
                allocator,
            )
            .map_err(|e| JsonFailure::from_codec(e, allocator))?;
        Ok(object)
    }
}
impl<A: GlobalAlloc + Copy> Clone for Message<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("message allocation")
    }
}
impl<A: GlobalAlloc + Copy> fmt::Debug for Message<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Message")
            .field("role", &self.role)
            .field("content", &self.content)
            .field("tool_calls", &self.tool_calls.as_slice())
            .field("tool_call_id", &self.tool_call_id)
            .field("name", &self.name)
            .finish()
    }
}

pub struct Session<A: GlobalAlloc + Copy> {
    pub id: Utf8String<A>,
    pub title: Utf8String<A>,
    pub cwd: Utf8String<A>,
    pub messages: Vector<Message<A>, A>,
    pub created_at: Duration,
    pub updated_at: Duration,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> Session<A> {
    pub fn new(id: &str, cwd: &str, now: Duration, allocator: A) -> Result<Self, GateAllocError> {
        Ok(Self {
            id: Utf8String::try_from_str(id, allocator)?,
            title: Utf8String::try_from_str("start a new session", allocator)?,
            cwd: Utf8String::try_from_str(cwd, allocator)?,
            messages: Vector::new(allocator),
            created_at: now,
            updated_at: now,
            allocator,
        })
    }
    pub fn push(&mut self, message: Message<A>, now: Duration) -> Result<(), GateAllocError> {
        self.messages.try_push(message)?;
        self.updated_at = now;
        Ok(())
    }
    pub fn summary(&self) -> Result<Utf8String<A>, GateAllocError> {
        let mut summary = Utf8String::new(self.allocator);
        write!(&mut summary, "{} msg · ", self.messages.len())
            .map_err(|_| GateAllocError::AllocationFailed)?;
        for ch in self.id.chars().take(8) {
            summary.try_push(ch)?;
        }
        Ok(summary)
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        let mut result = Self::new(&self.id, &self.cwd, self.created_at, self.allocator)?;
        result.title = Utf8String::try_from_str(&self.title, self.allocator)?;
        result.updated_at = self.updated_at;
        for message in &self.messages {
            result.messages.try_push(message.try_clone()?)?;
        }
        Ok(result)
    }
}
impl<A: GlobalAlloc + Copy> Clone for Session<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("session allocation")
    }
}

impl<A: GlobalAlloc + Copy> Encode<A> for Role {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        match self {
            Self::System => "System",
            Self::User => "User",
            Self::Assistant => "Assistant",
            Self::Tool => "Tool",
        }
        .encode(allocator)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Role {
    fn decode(value: Value<A>, _: A) -> Result<Self, ConvertError> {
        match value.as_str() {
            Some("System") => Ok(Self::System),
            Some("User") => Ok(Self::User),
            Some("Assistant") => Ok(Self::Assistant),
            Some("Tool") => Ok(Self::Tool),
            _ => Err(ConvertError::structure("Unknown Role")),
        }
    }
}

impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for ToolCall<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut object = Value::Null;
        for (key, text) in [
            ("id", &self.id),
            ("name", &self.name),
            ("raw_args", &self.raw_args),
        ] {
            object.try_insert(key, text.as_str().encode(allocator)?, allocator)?;
        }
        Ok(object)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for ToolCall<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let Value::Object(mut fields) = value else {
            return Err(ConvertError::structure("Expected ToolCall object"));
        };
        let id = Utf8String::decode(
            fields
                .remove("id")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: id"))?,
            allocator,
        )?;
        let name = Utf8String::decode(
            fields
                .remove("name")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: name"))?,
            allocator,
        )?;
        let raw_args = Utf8String::decode(
            fields
                .remove("raw_args")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: raw_args"))?,
            allocator,
        )?;
        Ok(Self {
            id,
            name,
            raw_args,
            allocator,
        })
    }
}
impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for Message<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut object = Value::Null;
        object.try_insert("role", self.role.encode(allocator)?, allocator)?;
        object.try_insert(
            "content",
            self.content.as_str().encode(allocator)?,
            allocator,
        )?;
        object.try_insert(
            "tool_calls",
            self.tool_calls.as_slice().encode(allocator)?,
            allocator,
        )?;
        object.try_insert(
            "tool_call_id",
            self.tool_call_id.as_deref().encode(allocator)?,
            allocator,
        )?;
        object.try_insert("name", self.name.as_deref().encode(allocator)?, allocator)?;
        Ok(object)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Message<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let Value::Object(mut fields) = value else {
            return Err(ConvertError::structure("Expected Message object"));
        };
        let role = Role::decode(
            fields
                .remove("role")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: role"))?,
            allocator,
        )?;
        let content = Utf8String::decode(
            fields
                .remove("content")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: content"))?,
            allocator,
        )?;
        let tool_calls = Vector::decode(
            fields
                .remove("tool_calls")
                .ok_or_else(|| ConvertError::structure("Missing JSON field: tool_calls"))?,
            allocator,
        )?;
        let tool_call_id = match fields.remove("tool_call_id") {
            None | Some(Value::Null) => None,
            Some(v) => Some(Utf8String::decode(v, allocator)?),
        };
        let name = match fields.remove("name") {
            None | Some(Value::Null) => None,
            Some(v) => Some(Utf8String::decode(v, allocator)?),
        };
        Ok(Self {
            role,
            content,
            tool_calls,
            tool_call_id,
            name,
            allocator,
        })
    }
}

pub fn encode_session_rows<'a, A: GlobalAlloc + Copy>(
    rows: impl IntoIterator<Item = impl IntoIterator<Item = &'a str>>,
    allocator: A,
) -> Result<Vector<u8, A>, JsonFailure<A>> {
    let mut array = Vector::new(allocator);
    for row in rows {
        let mut fields = Vector::new(allocator);
        for field in row {
            fields.try_push(
                field
                    .encode(allocator)
                    .map_err(|e| JsonFailure::from_codec(e, allocator))?,
            )?;
        }
        array.try_push(Value::Array(fields))?;
    }
    omnifile::desktop::json::document::to_vec_pretty(&Value::Array(array), allocator)
        .map_err(|e| JsonFailure::from_codec(e, allocator))
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnifile::desktop::json::document;
    use std::alloc::System;
    #[test]
    fn message_json_roundtrip_preserves_native_tool_calls() {
        let mut original = Message::assistant("échange", System).unwrap();
        original
            .tool_calls
            .try_push(ToolCall::new("call-1", "read", r#"{"path":"file.txt"}"#, System).unwrap())
            .unwrap();
        let bytes = document::to_vec(&original, System).unwrap();
        let output: Message<System> = document::from_slice(&bytes, System).unwrap();
        assert_eq!(output.role, Role::Assistant);
        assert_eq!(output.content.as_str(), "échange");
        assert_eq!(
            output.tool_calls[0].raw_args,
            original.tool_calls[0].raw_args
        );
        assert_eq!(
            document::to_vec(&output, System).unwrap().as_slice(),
            bytes.as_slice()
        );
        let wire = original.to_wire(System).unwrap();
        assert_eq!(wire.get("role").and_then(Value::as_str), Some("assistant"));
        assert_eq!(wire.get("content").and_then(Value::as_str), Some("échange"));
    }
    #[test]
    fn optional_fields_and_invalid_roles() {
        let output: Message<System> = document::from_slice(
            br#"{"role":"User","content":"hello","tool_calls":[]}"#,
            System,
        )
        .unwrap();
        assert!(output.name.is_none() && output.tool_call_id.is_none());
        assert!(document::from_slice::<Message<System>, _>(
            br#"{"role":"Unknown","content":"hello","tool_calls":[]}"#,
            System
        )
        .is_err());
        assert!(document::from_slice::<Message<System>, _>(
            br#"{"role":"User","content":"hello"}"#,
            System
        )
        .is_err());
    }
    #[test]
    fn session_allocates_and_uses_supplied_time() {
        let mut session =
            Session::new("123456789", "/work", Duration::from_secs(1), System).unwrap();
        session
            .push(
                Message::user("hello", System).unwrap(),
                Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(session.summary().unwrap().as_str(), "1 msg · 12345678");
        let cloned = session.try_clone().unwrap();
        assert_eq!(cloned.updated_at, Duration::from_secs(2));
        assert_eq!(cloned.messages[0].content.as_str(), "hello");
    }
}
