use crate::runtime::{
    config::{AskMode, Config},
    telemetry::{LogBus, LogSink},
};
use core::{alloc::GlobalAlloc, fmt, fmt::Write, ops::Deref};
use logaris::logger::{LogContext, LogEvent, LogLevel};
use primaris::{scratch::string::Utf8String, GateAllocError, Vector};

pub struct Param<A: GlobalAlloc + Copy> {
    pub group: &'static str,
    pub name: &'static str,
    pub value: Utf8String<A>,
    pub help: &'static str,
}
impl<A: GlobalAlloc + Copy> Param<A> {
    pub fn new(
        group: &'static str,
        name: &'static str,
        value: &str,
        help: &'static str,
        allocator: A,
    ) -> Result<Self, GateAllocError> {
        Ok(Self {
            group,
            name,
            value: Utf8String::try_from_str(value, allocator)?,
            help,
        })
    }
}

/// The host supplies its actual invocation instead of the library reading process state.
pub struct Invocation<'a> {
    pub executable: &'a str,
    pub arguments: &'a str,
    pub directory: &'a str,
    pub config_file: &'a str,
    pub model: &'a str,
    pub ai: bool,
}
pub struct ParamSet<A: GlobalAlloc + Copy> {
    pub params: Vector<Param<A>, A>,
    allocator: A,
}
impl<A: GlobalAlloc + Copy> ParamSet<A> {
    pub const fn new(allocator: A) -> Self {
        Self {
            params: Vector::new(allocator),
            allocator,
        }
    }
    pub fn from_runtime(
        cfg: &Config<A>,
        invocation: Invocation<'_>,
        allocator: A,
    ) -> Result<Self, GateAllocError> {
        let mut result = Self::new(allocator);
        let mut add = |group, name, value: &str, help| {
            result
                .params
                .try_push(Param::new(group, name, value, help, allocator)?)
        };
        add("invocation", "binary", invocation.executable, "executable")?;
        add(
            "invocation",
            "args",
            invocation.arguments,
            "command-line arguments",
        )?;
        add(
            "invocation",
            "cwd",
            invocation.directory,
            "agent working directory",
        )?;
        add(
            "invocation",
            "config",
            invocation.config_file,
            "configuration file",
        )?;
        if invocation.ai {
            add(
                "model",
                "engine",
                invocation.model,
                "active LlmClient implementation",
            )?;
            add(
                "model",
                "temperature",
                &formatted(format_args!("{}", cfg.agent.temperature), allocator)?,
                "creativity, 0 = deterministic",
            )?;
            add(
                "model",
                "max tokens",
                &formatted(format_args!("{}", cfg.agent.max_tokens), allocator)?,
                "generation limit",
            )?;
            add(
                "model",
                "context",
                &formatted(format_args!("{}", cfg.agent.context_size), allocator)?,
                "window size",
            )?;
            add(
                "model",
                "iterations",
                &formatted(format_args!("{}", cfg.agent.max_iterations), allocator)?,
                "maximum tool loops per turn",
            )?;
        } else {
            add(
                "runtime",
                "engine",
                invocation.model,
                "terminal application",
            )?;
        }
        add(
            "permissions",
            "default",
            mode(cfg.permissions.default),
            "used when no rule matches",
        )?;
        add(
            "permissions",
            "rules",
            &formatted(format_args!("{}", cfg.permissions.rules.len()), allocator)?,
            "configured rules",
        )?;
        add(
            "permissions",
            "read only",
            &formatted(
                format_args!("{}", cfg.permissions.read_only.len()),
                allocator,
            )?,
            "paths that cannot be changed",
        )?;
        add(
            "display",
            "max diff",
            &formatted(format_args!("{}", cfg.editor.max_diff_lines), allocator)?,
            "diff truncation",
        )?;
        add("display", "panel", "log + settings", "left panel")?;
        Ok(result)
    }
    pub fn set(
        &mut self,
        group: &'static str,
        name: &'static str,
        value: impl AsRef<str>,
    ) -> Result<(), GateAllocError> {
        let value = Utf8String::try_from_str(value.as_ref(), self.allocator)?;
        for p in &mut self.params {
            if p.group == group && p.name == name {
                p.value = value;
                return Ok(());
            }
        }
        self.params.try_push(Param {
            group: "runtime",
            name,
            value,
            help: "added at runtime",
        })
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.value.as_str())
    }
    pub fn groups(&self) -> Result<Vector<&'static str, A>, GateAllocError> {
        let mut seen = Vector::new(self.allocator);
        for p in &self.params {
            if !seen.contains(&p.group) {
                seen.try_push(p.group)?;
            }
        }
        Ok(seen)
    }
    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Param<A>> {
        self.params.iter().filter(move |p| p.group == group)
    }
    pub fn try_clone(&self) -> Result<Self, GateAllocError> {
        let mut result = Self::new(self.allocator);
        for p in &self.params {
            result.params.try_push(Param::new(
                p.group,
                p.name,
                &p.value,
                p.help,
                self.allocator,
            )?)?;
        }
        Ok(result)
    }
    pub fn allocator(&self) -> A {
        self.allocator
    }
}
impl<A: GlobalAlloc + Copy> Clone for ParamSet<A> {
    fn clone(&self) -> Self {
        self.try_clone().expect("parameter allocation")
    }
}
impl<A: GlobalAlloc + Copy + Default> Default for ParamSet<A> {
    fn default() -> Self {
        Self::new(A::default())
    }
}
fn mode(value: AskMode) -> &'static str {
    match value {
        AskMode::Allow => "allow",
        AskMode::Ask => "ask",
        AskMode::Deny => "deny",
    }
}
fn formatted<A: GlobalAlloc + Copy>(
    args: fmt::Arguments<'_>,
    allocator: A,
) -> Result<Utf8String<A>, GateAllocError> {
    let mut text = Utf8String::new(allocator);
    text.write_fmt(args)
        .map_err(|_| GateAllocError::AllocationFailed)?;
    Ok(text)
}

pub fn seed<A: GlobalAlloc + Copy, S: Deref>(
    bus: &LogBus<A, S>,
    cfg: &Config<A>,
    arguments: &str,
    cwd: &str,
    model: &str,
    params: &ParamSet<A>,
) -> Result<(), GateAllocError>
where
    S::Target: LogSink<A>,
{
    let a = params.allocator();
    let context = LogContext::new(a)
        .with_attribute("args", arguments)?
        .with_attribute("model", model)?;
    let event = LogEvent::new(
        LogLevel::Info,
        "terminal",
        "boot",
        &formatted(format_args!("starting in {cwd}"), a)?,
        a,
    )?;
    let _ = bus.log_ctx(event, context);
    for p in &params.params {
        let event = LogEvent::new(LogLevel::Trace, "params", p.name, &p.value, a)?;
        let ctx = LogContext::new(a).with_attribute("group", p.group)?;
        let _ = bus.log_ctx(event, ctx);
    }
    bus.debug(
        "permissions",
        "policy",
        &formatted(
            format_args!("default = {}", mode(cfg.permissions.default)),
            a,
        )?,
    );
    for r in &cfg.permissions.rules {
        let detail = formatted(
            format_args!(
                "{} {} -> {}",
                r.tool,
                r.pattern.as_deref().unwrap_or("*"),
                mode(r.mode)
            ),
            a,
        )?;
        let event = LogEvent::new(LogLevel::Debug, "permissions", "rule", &detail, a)?;
        let ctx = LogContext::new(a).with_attribute("tool", &r.tool)?;
        let _ = bus.log_ctx(event, ctx);
    }
    for p in &cfg.permissions.read_only {
        bus.warn("permissions", "readonly", p);
    }
    Ok(())
}
