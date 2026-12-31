pub use crate::api::profile::settings::*;
use crate::runtime::files::{json_field, json_object, json_optional};
use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::{scratch::string::Utf8String, GateAllocError, Vector};

pub struct PermissionsConfig<A: GlobalAlloc + Copy> {
    pub rules: Vector<PermissionRule<A>, A>,
    pub default: AskMode,
    pub read_only: Vector<Utf8String<A>, A>,
    allocator: A,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskMode {
    Allow,
    Ask,
    Deny,
}
pub struct PermissionRule<A: GlobalAlloc + Copy> {
    pub tool: Utf8String<A>,
    pub pattern: Option<Utf8String<A>>,
    pub mode: AskMode,
    pub session_scoped: bool,
}
impl<A: GlobalAlloc + Copy> PermissionRule<A> {
    pub fn new(
        tool: &str,
        pattern: Option<&str>,
        mode: AskMode,
        session_scoped: bool,
        allocator: A,
    ) -> Result<Self, GateAllocError> {
        Ok(Self {
            tool: Utf8String::try_from_str(tool, allocator)?,
            pattern: pattern
                .map(|v| Utf8String::try_from_str(v, allocator))
                .transpose()?,
            mode,
            session_scoped,
        })
    }
    pub fn try_clone(&self, allocator: A) -> Result<Self, GateAllocError> {
        Self::new(
            &self.tool,
            self.pattern.as_deref(),
            self.mode,
            self.session_scoped,
            allocator,
        )
    }
}
#[derive(Debug, Clone)]
pub struct EditorConfig {
    pub show_line_numbers: bool,
    pub wrap: bool,
    pub max_diff_lines: usize,
}
impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            show_line_numbers: true,
            wrap: true,
            max_diff_lines: 200,
        }
    }
}
impl<A: GlobalAlloc + Copy> PermissionsConfig<A> {
    pub fn new(allocator: A) -> Result<Self, GateAllocError> {
        let mut rules = Vector::new(allocator);
        for (tool, mode) in [
            ("read", AskMode::Allow),
            ("list", AskMode::Allow),
            ("glob", AskMode::Allow),
            ("grep", AskMode::Allow),
            ("write", AskMode::Ask),
            ("edit", AskMode::Ask),
            ("bash", AskMode::Ask),
        ] {
            rules.try_push(PermissionRule::new(tool, None, mode, false, allocator)?)?;
        }
        let mut read_only = Vector::new(allocator);
        for path in [
            "**/.git/**",
            "**/node_modules/**",
            "**/target/**",
            "**/*.key",
            "**/*.pem",
            "**/.env",
        ] {
            read_only.try_push(Utf8String::try_from_str(path, allocator)?)?;
        }
        Ok(Self {
            rules,
            default: AskMode::Ask,
            read_only,
            allocator,
        })
    }
    pub fn allocator(&self) -> A {
        self.allocator
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        let a = self.allocator;
        let mut rules = Vector::try_with_capacity(self.rules.len(), a)?;
        for rule in &self.rules {
            rules.try_push(rule.try_clone(a)?)?;
        }
        let mut read_only = Vector::try_with_capacity(self.read_only.len(), a)?;
        for path in &self.read_only {
            read_only.try_push(Utf8String::try_from_str(path, a)?)?;
        }
        Ok(Self {
            rules,
            default: self.default,
            read_only,
            allocator: a,
        })
    }
}
impl<A: GlobalAlloc + Copy> Clone for PermissionsConfig<A> {
    fn clone(&self) -> Self {
        self.try_clone()
            .expect("permission configuration allocation")
    }
}
impl<A: GlobalAlloc + Copy + Default> Default for PermissionsConfig<A> {
    fn default() -> Self {
        Self::new(A::default()).expect("permission configuration allocation")
    }
}

impl<A: GlobalAlloc + Copy> Encode<A> for AskMode {
    fn encode(&self, allocator: A) -> core::result::Result<Value<A>, ConvertError> {
        match self {
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Deny => "deny",
        }
        .encode(allocator)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for AskMode {
    fn decode(value: Value<A>, _: A) -> core::result::Result<Self, ConvertError> {
        match value.as_str() {
            Some("allow") => Ok(Self::Allow),
            Some("ask") => Ok(Self::Ask),
            Some("deny") => Ok(Self::Deny),
            _ => Err(ConvertError::structure("invalid permission mode")),
        }
    }
}

impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for PermissionRule<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("tool", self.tool.as_str().encode(allocator)?, allocator)?;
        v.try_insert("mode", self.mode.encode(allocator)?, allocator)?;
        v.try_insert(
            "pattern",
            self.pattern.as_deref().encode(allocator)?,
            allocator,
        )?;
        v.try_insert(
            "session_scoped",
            self.session_scoped.encode(allocator)?,
            allocator,
        )?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for PermissionRule<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        Ok(Self {
            tool: json_field(&mut fields, "tool", allocator)?,
            mode: json_field(&mut fields, "mode", allocator)?,
            pattern: json_optional(&mut fields, "pattern", allocator)?,
            session_scoped: match fields.remove("session_scoped") {
                Some(v) => bool::decode(v, allocator)?,
                None => false,
            },
        })
    }
}
impl<A: GlobalAlloc + Copy, B: GlobalAlloc + Copy> Encode<B> for PermissionsConfig<A> {
    fn encode(&self, allocator: B) -> Result<Value<B>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("default", self.default.encode(allocator)?, allocator)?;
        v.try_insert("rules", self.rules.as_slice().encode(allocator)?, allocator)?;
        let mut paths = Vector::try_with_capacity(self.read_only.len(), allocator)?;
        for path in &self.read_only {
            paths.try_push(path.as_str())?;
        }
        v.try_insert("read_only", paths.encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for PermissionsConfig<A> {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        Ok(Self {
            default: json_field(&mut fields, "default", allocator)?,
            rules: json_field(&mut fields, "rules", allocator)?,
            read_only: json_field(&mut fields, "read_only", allocator)?,
            allocator,
        })
    }
}
impl<A: GlobalAlloc + Copy> Encode<A> for EditorConfig {
    fn encode(&self, allocator: A) -> core::result::Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert(
            "show_line_numbers",
            self.show_line_numbers.encode(allocator)?,
            allocator,
        )?;
        v.try_insert("wrap", self.wrap.encode(allocator)?, allocator)?;
        v.try_insert(
            "max_diff_lines",
            self.max_diff_lines.encode(allocator)?,
            allocator,
        )?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for EditorConfig {
    fn decode(value: Value<A>, allocator: A) -> core::result::Result<Self, ConvertError> {
        let mut fields = json_object(value, allocator)?;
        Ok(Self {
            show_line_numbers: json_field(&mut fields, "show_line_numbers", allocator)?,
            wrap: json_field(&mut fields, "wrap", allocator)?,
            max_diff_lines: json_field(&mut fields, "max_diff_lines", allocator)?,
        })
    }
}

#[test]
fn config_roundtrip() {
    use omnifile::desktop::json::document;
    let a = std::alloc::System;
    let bytes = document::to_vec_pretty(&Config::new(a).unwrap(), a).unwrap();
    let decoded: Config<_> = document::from_slice(&bytes, a).unwrap();
    assert_eq!(
        document::to_vec_pretty(&decoded, a).unwrap().as_slice(),
        bytes.as_slice()
    );
}
#[test]
fn permission_codec_keeps_defaults_and_rejects_bad_rules() {
    use omnifile::desktop::json::document;
    let a = std::alloc::System;
    let config: Config<_> = document::from_str("{}", a).unwrap();
    assert!(matches!(config.permissions.default, AskMode::Ask));
    assert!(config
        .permissions
        .read_only
        .iter()
        .any(|path| path.as_str() == "**/.git/**"));
    let rule: PermissionRule<_> =
        document::from_str(r#"{"tool":"write","mode":"deny"}"#, a).unwrap();
    assert_eq!(rule.mode, AskMode::Deny);
    assert!(rule.pattern.is_none() && !rule.session_scoped);
    assert!(
        document::from_str::<PermissionRule<_>, _>(r#"{"tool":"write","mode":"invalid"}"#, a)
            .is_err()
    );
}
