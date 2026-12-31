use crate::runtime::config::{AskMode, Config, PermissionRule};
use core::{alloc::GlobalAlloc, fmt, fmt::Write};
use primaris::{scratch::string::Utf8String, GateAllocError, Vector};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    No,
    Yes,
    YesAlways,
}

pub enum Decision<A: GlobalAlloc + Copy> {
    Allow,
    Ask {
        reason: Utf8String<A>,
        remembered: bool,
    },
    Deny(Utf8String<A>),
}
impl<A: GlobalAlloc + Copy> PartialEq for Decision<A> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Allow, Self::Allow) => true,
            (Self::Deny(a), Self::Deny(b)) => a == b,
            (
                Self::Ask {
                    reason: a,
                    remembered: x,
                },
                Self::Ask {
                    reason: b,
                    remembered: y,
                },
            ) => a == b && x == y,
            _ => false,
        }
    }
}
impl<A: GlobalAlloc + Copy> Eq for Decision<A> {}
impl<A: GlobalAlloc + Copy> fmt::Debug for Decision<A> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allow => out.write_str("Allow"),
            Self::Deny(reason) => out.debug_tuple("Deny").field(reason).finish(),
            Self::Ask { reason, remembered } => out
                .debug_struct("Ask")
                .field("reason", reason)
                .field("remembered", remembered)
                .finish(),
        }
    }
}

pub struct PermissionEngine<A: GlobalAlloc + Copy> {
    rules: Vector<PermissionRule<A>, A>,
    default: AskMode,
    read_only: Vector<Utf8String<A>, A>,
    session_grants: Vector<(Utf8String<A>, Option<Utf8String<A>>), A>,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> PermissionEngine<A> {
    pub fn new(cfg: &Config<A>) -> Result<Self, GateAllocError> {
        let p = cfg.permissions.try_clone()?;
        let allocator = p.allocator();
        Ok(Self {
            rules: p.rules,
            default: p.default,
            read_only: p.read_only,
            session_grants: Vector::new(allocator),
            allocator,
        })
    }
    pub fn evaluate(&self, tool: &str, target: &str) -> Result<Decision<A>, GateAllocError> {
        let a = self.allocator;
        let mut norm = Utf8String::try_with_capacity(target.len(), a)?;
        for ch in target.chars() {
            norm.try_push(if ch == '\\' { '/' } else { ch })?;
        }
        if !target.is_empty() {
            for pattern in &self.read_only {
                if glob_match(pattern, &norm, a)? {
                    return Ok(Decision::Deny(reason(
                        format_args!("read-only path · {target}"),
                        a,
                    )?));
                }
            }
        }
        let target_opt = if target.is_empty() {
            None
        } else {
            Some(norm.as_str())
        };
        for (t, p) in &self.session_grants {
            if t.as_str() == tool && patterns_match(p.as_deref(), target_opt, a)? {
                return Ok(Decision::Allow);
            }
        }
        let display = if target.is_empty() {
            "environment"
        } else {
            target
        };
        for rule in &self.rules {
            if rule.tool.as_str() != tool && rule.tool.as_str() != "*" {
                continue;
            }
            if !patterns_match(rule.pattern.as_deref(), target_opt, a)? {
                continue;
            }
            return Ok(match rule.mode {
                AskMode::Allow => Decision::Allow,
                AskMode::Deny => Decision::Deny(reason(
                    format_args!(
                        "blocked by rule · {} {}",
                        rule.tool,
                        rule.pattern.as_deref().unwrap_or("")
                    ),
                    a,
                )?),
                AskMode::Ask => Decision::Ask {
                    reason: reason(format_args!("allow {tool} on {display}?"), a)?,
                    remembered: rule.session_scoped,
                },
            });
        }
        Ok(match self.default {
            AskMode::Allow => Decision::Allow,
            AskMode::Deny => {
                Decision::Deny(reason(format_args!("{tool} denied by default policy"), a)?)
            }
            AskMode::Ask => Decision::Ask {
                reason: reason(format_args!("allow {tool} on {display}?"), a)?,
                remembered: true,
            },
        })
    }
    pub fn remember(
        &mut self,
        tool: &str,
        target: &str,
        allow: bool,
    ) -> Result<(), GateAllocError> {
        if !allow {
            return Ok(());
        }
        let key = if target.is_empty() {
            None
        } else {
            Some(target)
        };
        if !self
            .session_grants
            .iter()
            .any(|(t, p)| t.as_str() == tool && p.as_deref() == key)
        {
            let a = self.allocator;
            self.session_grants.try_push((
                Utf8String::try_from_str(tool, a)?,
                key.map(|v| Utf8String::try_from_str(v, a)).transpose()?,
            ))?;
        }
        Ok(())
    }
    pub fn revoke(&mut self, tool: Option<&str>, target: Option<&str>) {
        for i in (0..self.session_grants.len()).rev() {
            let (t, p) = &self.session_grants[i];
            if tool.is_none_or(|v| t.as_str() == v)
                && target.is_none_or(|v| p.as_deref() == Some(v))
            {
                self.session_grants.remove(i);
            }
        }
    }
    pub fn policy(&self) -> (AskMode, &[PermissionRule<A>], &[Utf8String<A>]) {
        (self.default, &self.rules, &self.read_only)
    }
    pub fn grants(&self) -> &[(Utf8String<A>, Option<Utf8String<A>>)] {
        &self.session_grants
    }
}
fn reason<A: GlobalAlloc + Copy>(
    args: fmt::Arguments<'_>,
    allocator: A,
) -> Result<Utf8String<A>, GateAllocError> {
    let mut text = Utf8String::new(allocator);
    text.write_fmt(args)
        .map_err(|_| GateAllocError::AllocationFailed)?;
    Ok(text)
}
fn patterns_match<A: GlobalAlloc + Copy>(
    pattern: Option<&str>,
    target: Option<&str>,
    allocator: A,
) -> Result<bool, GateAllocError> {
    match (pattern, target) {
        (None, _) => Ok(true),
        (Some(p), Some(t)) => glob_match(p, t, allocator),
        (Some(_), None) => Ok(false),
    }
}

/// Minimal glob: `*`, `?`, `**`, and `{a,b}` alternation.
/// Allocation failure is reported rather than treating a protected path as unmatched.
pub fn glob_match<A: GlobalAlloc + Copy>(
    pattern: &str,
    text: &str,
    allocator: A,
) -> Result<bool, GateAllocError> {
    if let Some(open) = pattern.find('{') {
        if let Some(close) = pattern[open..].find('}').map(|i| i + open) {
            let prefix = &pattern[..open];
            let suffix = &pattern[close + 1..];
            let inner = &pattern[open + 1..close];
            for alt in inner.split(',') {
                let expanded = reason(format_args!("{prefix}{alt}{suffix}"), allocator)?;
                if glob_match(&expanded, text, allocator)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
    }
    glob_inner(pattern.as_bytes(), text.as_bytes(), allocator)
}
fn glob_inner<A: GlobalAlloc + Copy>(
    mut pat: &[u8],
    text: &[u8],
    allocator: A,
) -> Result<bool, GateAllocError> {
    let size = text
        .len()
        .checked_add(1)
        .ok_or(GateAllocError::InvalidLayout)?;
    let mut matched = Vector::try_from_iter(core::iter::repeat_n(false, size), allocator)?;
    matched[0] = true;
    while let Some((&token, rest)) = pat.split_first() {
        pat = rest;
        if token == b'*' {
            let recursive = pat.starts_with(b"*");
            if recursive {
                pat = &pat[1..];
                pat = pat.strip_prefix(b"/").unwrap_or(pat);
            }
            for (i, &byte) in text.iter().enumerate() {
                matched[i + 1] |= matched[i] && (recursive || byte != b'/');
            }
        } else {
            for (i, &byte) in text.iter().enumerate().rev() {
                matched[i + 1] = matched[i] && (token == b'?' || token.eq_ignore_ascii_case(&byte));
            }
            matched[0] = false;
        }
    }
    Ok(matched[text.len()])
}
