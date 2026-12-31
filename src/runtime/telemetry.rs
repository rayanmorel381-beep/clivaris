use core::ops::Deref;
use core::{alloc::GlobalAlloc, fmt::Write};
use logaris::logger::{
    BackpressurePolicy, LogContext, LogError, LogEvent, LogLevel, Logger, MemoryLogger,
};
use primaris::scratch::{TryMutex, TryMutexGuard};
use primaris::scratch::string::Utf8String;
use primaris::{GateAllocError, Vector};

/// Severity floor for the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MinLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl MinLevel {
    pub fn label(&self) -> &'static str {
        match self {
            MinLevel::Trace => "all",
            MinLevel::Debug => "debug+",
            MinLevel::Info => "info+",
            MinLevel::Warn => "warn+",
            MinLevel::Error => "errors",
        }
    }

    /// Next level up, wrapping to the floor.
    pub fn tighter(&self) -> Self {
        match self {
            MinLevel::Trace => MinLevel::Trace,
            MinLevel::Debug => MinLevel::Trace,
            MinLevel::Info => MinLevel::Debug,
            MinLevel::Warn => MinLevel::Info,
            MinLevel::Error => MinLevel::Warn,
        }
    }

    pub fn looser(&self) -> Self {
        match self {
            MinLevel::Trace => MinLevel::Debug,
            MinLevel::Debug => MinLevel::Info,
            MinLevel::Info => MinLevel::Warn,
            MinLevel::Warn => MinLevel::Error,
            MinLevel::Error => MinLevel::Error,
        }
    }

    pub fn allows(&self, level: LogLevel) -> bool {
        let rank = |l: LogLevel| match l {
            LogLevel::Trace => 0,
            LogLevel::Debug => 1,
            LogLevel::Info => 2,
            LogLevel::Warn => 3,
            LogLevel::Error => 4,
            LogLevel::Fatal => 5,
        };
        rank(level)
            >= rank(match self {
                MinLevel::Trace => LogLevel::Trace,
                MinLevel::Debug => LogLevel::Debug,
                MinLevel::Info => LogLevel::Info,
                MinLevel::Warn => LogLevel::Warn,
                MinLevel::Error => LogLevel::Error,
            })
    }
}

pub struct LogBus<A: GlobalAlloc + Copy, S> {
    events: TryMutex<MemoryLogger<A>>,
    min_level: TryMutex<MinLevel>,
    mirror: TryMutex<Option<S>>,
    allocator: A,
    wait: fn(),
}

pub trait LogSink<A: GlobalAlloc + Copy>: Send + Sync {
    fn accept(&self, event: &LogEvent<A>);
}

impl<A: GlobalAlloc + Copy, S: Deref> LogBus<A, S>
where
    S::Target: LogSink<A>,
{
    pub fn new(
        capacity: usize,
        allocator: A,
        wait: fn(),
    ) -> core::result::Result<Self, GateAllocError> {
        Ok(Self {
            events: TryMutex::new(MemoryLogger::with_capacity(
                capacity,
                BackpressurePolicy::DropOldest,
                allocator,
            )?),
            min_level: TryMutex::new(MinLevel::Trace),
            mirror: TryMutex::new(None),
            allocator,
            wait,
        })
    }

    pub fn attach_sink(&self, sink: S) -> core::result::Result<(), GateAllocError> {
        let mut mirror = lock(&self.mirror, self.wait);
        let backlog = {
            let events = lock(&self.events, self.wait);
            let mut backlog = Vector::try_with_capacity(events.events().len(), self.allocator)?;
            for event in events.events() {
                backlog.try_push(event.try_clone()?)?;
            }
            backlog
        };
        for event in &backlog {
            sink.accept(event);
        }
        *mirror = Some(sink);
        Ok(())
    }

    pub fn emit(&self, event: LogEvent<A>) -> core::result::Result<(), LogError> {
        self.emit_ref(&event)
    }

    fn emit_ref(&self, event: &LogEvent<A>) -> core::result::Result<(), LogError> {
        if !lock(&self.min_level, self.wait).allows(event.level) {
            return Ok(());
        }
        let mirror = lock(&self.mirror, self.wait);
        let result = lock(&self.events, self.wait).emit(event);
        if let Some(sink) = mirror.as_ref() {
            sink.accept(event);
        }
        result
    }

    pub fn display(&self, event: LogEvent<A>) -> core::result::Result<(), LogError> {
        lock(&self.events, self.wait).emit(&event)
    }

    pub fn log(&self, level: LogLevel, component: &str, code: &str, detail: &str) {
        let _ = LogEvent::new(level, component, code, detail, self.allocator)
            .map_err(LogError::from)
            .and_then(|event| self.emit(event));
    }

    pub fn log_ctx(
        &self,
        event: LogEvent<A>,
        ctx: LogContext<A>,
    ) -> core::result::Result<(), LogError> {
        self.emit(event.with_context(ctx))
    }

    pub fn trace(&self, c: &str, code: &str, d: &str) {
        self.log(LogLevel::Trace, c, code, d)
    }
    pub fn debug(&self, c: &str, code: &str, d: &str) {
        self.log(LogLevel::Debug, c, code, d)
    }
    pub fn info(&self, c: &str, code: &str, d: &str) {
        self.log(LogLevel::Info, c, code, d)
    }
    pub fn warn(&self, c: &str, code: &str, d: &str) {
        self.log(LogLevel::Warn, c, code, d)
    }
    pub fn error(&self, c: &str, code: &str, d: &str) {
        self.log(LogLevel::Error, c, code, d)
    }

    pub fn snapshot(&self) -> core::result::Result<Vector<LogEvent<A>, A>, GateAllocError> {
        let min = self.min_level();
        let guard = lock(&self.events, self.wait);
        let mut result = Vector::new(self.allocator);
        for event in guard.events().iter().filter(|e| min.allows(e.level)) {
            result.try_push(event.try_clone()?)?;
        }
        Ok(result)
    }

    pub fn set_min_level(&self, min: MinLevel) {
        *lock(&self.min_level, self.wait) = min;
    }
    pub fn min_level(&self) -> MinLevel {
        *lock(&self.min_level, self.wait)
    }
    pub fn cycle_min_level(&self) -> MinLevel {
        let mut min = lock(&self.min_level, self.wait);
        *min = min.looser();
        *min
    }
    pub fn len(&self) -> usize {
        lock(&self.events, self.wait).events().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn dropped(&self) -> u64 {
        lock(&self.events, self.wait).metrics().dropped
    }
    pub fn clear(&self) {
        lock(&self.events, self.wait).clear();
    }
}

impl<A: GlobalAlloc + Copy, S: Deref + Send + Sync> LogSink<A> for LogBus<A, S>
where
    A: Send + Sync,
    S::Target: LogSink<A>,
{
    fn accept(&self, event: &LogEvent<A>) {
        let _ = self.emit_ref(event);
    }
}

pub struct BusLogger<'a, A: GlobalAlloc + Copy, S> {
    pub bus: &'a LogBus<A, S>,
}
impl<A: GlobalAlloc + Copy, S: Deref> Logger<A> for BusLogger<'_, A, S>
where
    S::Target: LogSink<A>,
{
    fn emit(&mut self, event: &LogEvent<A>) -> core::result::Result<(), LogError> {
        self.bus.emit_ref(event)
    }
}

pub fn drain_memory<A: GlobalAlloc + Copy, S: Deref>(memory: &MemoryLogger<A>, bus: &LogBus<A, S>)
where
    S::Target: LogSink<A>,
{
    for event in memory.events() {
        let _ = bus.emit_ref(event);
    }
}

pub fn render_line<A: GlobalAlloc + Copy>(
    event: &LogEvent<A>,
) -> core::result::Result<Utf8String<A>, LogError> {
    let level = match event.level {
        LogLevel::Trace => "TRC",
        LogLevel::Debug => "DBG",
        LogLevel::Info => "INF",
        LogLevel::Warn => "WRN",
        LogLevel::Error => "ERR",
        LogLevel::Fatal => "FTL",
    };
    let mut text = Utf8String::new(event.allocator());
    write!(
        &mut text,
        "{level} {:<12} {:<22} {}",
        event.component.as_str(),
        event.code.as_str(),
        event.detail.as_str()
    )?;
    let ctx = &event.context;
    let mut first = true;
    let mut add = |name: &str, value: &dyn core::fmt::Display| -> core::fmt::Result {
        text.write_str(if first { "  " } else { " " })?;
        first = false;
        write!(&mut text, "{name}={value}")
    };
    for (name, value) in [
        ("stage", &ctx.stage),
        ("op", &ctx.operation),
        ("phase", &ctx.phase),
        ("outcome", &ctx.outcome),
        ("error", &ctx.error_kind),
    ] {
        if let Some(value) = value {
            add(name, value)?;
        }
    }
    if let Some(value) = ctx.duration_ms {
        add("ms", &value)?;
    }
    if let Some(value) = ctx.exit_code {
        add("exit", &value)?;
    }
    if let Some(value) = ctx.retry_count {
        add("retry", &value)?;
    }
    if let (Some(done), Some(total)) = (ctx.progress_completed, ctx.progress_total) {
        add(
            "progress",
            &format_args!(
                "{done}/{total}{}",
                ctx.progress_unit.as_deref().unwrap_or("")
            ),
        )?;
    }
    for (name, value) in &ctx.attributes {
        add(name, value)?;
    }
    for (name, value) in &ctx.fields {
        match value.as_borrowed() {
            logaris::logger::LogFieldValue::Text(v) => add(name, &v)?,
            logaris::logger::LogFieldValue::Bool(v) => add(name, &v)?,
            logaris::logger::LogFieldValue::I64(v) => add(name, &v)?,
            logaris::logger::LogFieldValue::U64(v) => add(name, &v)?,
            logaris::logger::LogFieldValue::F64(v) => add(name, &v)?,
        }
    }
    Ok(text)
}

fn lock<T>(mutex: &TryMutex<T>, wait: fn()) -> TryMutexGuard<'_, T> {
    loop {
        if let Some(guard) = mutex.try_lock() {
            return guard;
        }
        wait();
    }
}
