use crate::permissions::PermissionEngine;
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
pub(crate) fn checked(
    engine: &PermissionEngine<std::alloc::System>,
    cwd: &Path,
    path: &Path,
    tool: &str,
) -> io::Result<()> {
    for target in [path.strip_prefix(cwd).unwrap_or(path), path] {
        let target = target.to_string_lossy();
        let target = if target.is_empty() { "." } else { &target };
        match engine
            .evaluate(tool, target)
            .map_err(|e| io::Error::other(format!("Permission evaluation failed: {e:?}")))?
        {
            crate::permissions::Decision::Allow => {}
            crate::permissions::Decision::Deny(msg) => {
                return Err(io::Error::other(msg.as_str().to_owned()))
            }
            crate::permissions::Decision::Ask { reason, .. } => {
                return Err(io::Error::other(format!(
                    "Confirmation required · {reason}"
                )))
            }
        }
    }
    Ok(())
}
pub(crate) fn read_text(path: &Path, limit: u64) -> io::Result<String> {
    if !path.is_file() {
        return Err(io::Error::other("A regular file is required"));
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(io::Error::other("File too large"));
    }
    Ok(text)
}

use std::{
    fs::{File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

#[cfg(any(feature = "remote", test))]
use std::os::unix::fs::DirBuilderExt;

pub(crate) struct TemporaryFile {
    file: File,
    path: Option<PathBuf>,
}

impl TemporaryFile {
    pub(crate) fn new() -> io::Result<Self> {
        Self::new_in(&std::env::temp_dir())
    }

    pub(crate) fn new_in(parent: &Path) -> io::Result<Self> {
        for _ in 0..16 {
            let path = parent.join(format!(".clivaris-tmp-{}", crate::runtime::platform::id()));
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(file) => {
                    return Ok(Self {
                        file,
                        path: Some(path),
                    })
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Could not reserve temporary file",
        ))
    }

    pub(crate) fn path(&self) -> &Path {
        self.path.as_deref().expect("uncommitted temporary file")
    }

    pub(crate) fn as_file(&self) -> &File {
        &self.file
    }

    #[cfg(feature = "remote")]
    pub(crate) fn as_file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    pub(crate) fn persist(mut self, dest: impl AsRef<Path>) -> io::Result<()> {
        self.file.sync_data()?;
        fs::rename(self.path(), dest)?;
        self.path = None;
        Ok(())
    }
}

impl Write for TemporaryFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(any(feature = "remote", test))]
pub(crate) struct TemporaryDirectory(PathBuf);

#[cfg(any(feature = "remote", test))]
impl TemporaryDirectory {
    pub(crate) fn new() -> io::Result<Self> {
        let parent = std::env::temp_dir();
        for _ in 0..16 {
            let path = parent.join(format!("clivaris-{}", crate::runtime::platform::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Could not reserve temporary directory",
        ))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}
#[cfg(any(feature = "remote", test))]
impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct LogFileWriter {
    path: PathBuf,
    file: Option<File>,
}
impl LogFileWriter {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, file: None }
    }
    fn file(&mut self) -> core::result::Result<&mut File, primaris::scratch::stream::StreamError> {
        if self.file.is_none() {
            self.file = Some(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)
                    .map_err(|_| primaris::scratch::stream::StreamError::InvalidPosition)?,
            );
        }
        self.file
            .as_mut()
            .ok_or(primaris::scratch::stream::StreamError::InvalidPosition)
    }
}
impl primaris::scratch::stream::ByteWrite for LogFileWriter {
    fn write(
        &mut self,
        input: &[u8],
    ) -> core::result::Result<usize, primaris::scratch::stream::StreamError> {
        self.file()?
            .write(input)
            .map_err(|_| primaris::scratch::stream::StreamError::InvalidProgress)
    }
}
impl logaris::logger::LogWriter for LogFileWriter {
    fn flush(&mut self) -> core::result::Result<(), primaris::scratch::stream::StreamError> {
        let result = self
            .file()?
            .flush()
            .map_err(|_| primaris::scratch::stream::StreamError::InvalidProgress);
        self.file.take();
        result
    }
    fn sync(&mut self) -> core::result::Result<(), primaris::scratch::stream::StreamError> {
        let result = self
            .file()?
            .sync_all()
            .map_err(|_| primaris::scratch::stream::StreamError::InvalidProgress);
        self.file.take();
        result
    }
    fn rotate(&mut self) -> core::result::Result<(), primaris::scratch::stream::StreamError> {
        // Clivaris retains an append-only log; rotation is not configured.
        Err(primaris::scratch::stream::StreamError::InvalidPosition)
    }
}

fn directory(key: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
}
pub fn config_dir() -> Option<PathBuf> {
    directory("XDG_CONFIG_HOME", ".config")
}
pub fn data_local_dir() -> Option<PathBuf> {
    directory("XDG_DATA_HOME", ".local/share")
}
pub fn id() -> String {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .expect("random source unavailable");
    bytes[6] = bytes[6] & 15 | 64;
    bytes[8] = bytes[8] & 63 | 128;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

pub(crate) const BASE64: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[cfg(feature = "remote")]
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(result, "{b:02x}").expect("String format");
    }
    result
}

#[cfg(feature = "remote")]
pub(crate) fn decode_base64(text: &str) -> std::io::Result<Vec<u8>> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid base64");
    if !text.len().is_multiple_of(4) {
        return Err(bad());
    }
    let mut output = Vec::with_capacity(text.len() / 4 * 3);
    let digit = |c| {
        BASE64
            .iter()
            .position(|&b| b == c)
            .map(|v| v as u32)
            .ok_or_else(bad)
    };
    let total = text.len() / 4;
    for (i, g) in text.as_bytes().chunks_exact(4).enumerate() {
        let a = digit(g[0])?;
        let b = digit(g[1])?;
        let (c, d, pad) = if g[2] == b'=' && g[3] == b'=' && i + 1 == total && b & 15 == 0 {
            (0, 0, 2)
        } else if g[3] == b'=' && i + 1 == total {
            let c = digit(g[2])?;
            if c & 3 != 0 {
                return Err(bad());
            }
            (c, 0, 1)
        } else {
            (digit(g[2])?, digit(g[3])?, 0)
        };
        let bytes = ((a << 18) | (b << 12) | (c << 6) | d).to_be_bytes();
        output.extend_from_slice(&bytes[1..4 - pad]);
    }
    Ok(output)
}

#[cfg(feature = "remote")]
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = usize::from(chunk[0]);
        let b = usize::from(*chunk.get(1).unwrap_or(&0));
        let c = usize::from(*chunk.get(2).unwrap_or(&0));
        for ch in [
            BASE64[a >> 2],
            BASE64[(a & 3) << 4 | b >> 4],
            if chunk.len() > 1 {
                BASE64[(b & 15) << 2 | c >> 6]
            } else {
                b'='
            },
            if chunk.len() > 2 {
                BASE64[c & 63]
            } else {
                b'='
            },
        ] {
            out.push(char::from(ch));
        }
    }
    out
}

pub fn sessions_dir() -> std::path::PathBuf {
    data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("clivaris")
        .join("sessions")
}

use omnifile::desktop::json::document::{self, Encode, Value};
use std::io::{Error, ErrorKind};
pub fn config_path() -> PathBuf {
    crate::platform::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("clivaris")
        .join("config.json")
}

pub fn load_config() -> io::Result<clivaris::runtime::config::Config<std::alloc::System>> {
    let path = config_path();
    if !path.exists() {
        return Ok(clivaris::runtime::config::Config::default());
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| std::io::Error::new(e.kind(), format!("read {}: {e}", path.display())))?;
    let cfg: clivaris::runtime::config::Config<std::alloc::System> =
        document::from_str(&raw, std::alloc::System).map_err(|e| {
            Error::new(
                ErrorKind::InvalidData,
                format!("parse {}: {e}", path.display()),
            )
        })?;
    Ok(cfg)
}

pub fn save_config(
    config: &clivaris::runtime::config::Config<std::alloc::System>,
) -> io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let allocator = std::alloc::System;
    let mut data = config.encode(allocator).map_err(Error::other)?;
    if path.exists() {
        let previous: Value<_> = document::from_slice(&std::fs::read(&path)?, allocator)
            .map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
        if let (Value::Object(existing), Value::Object(current)) = (previous, &mut data) {
            for (key, value) in existing.into_entries() {
                if !current.contains_key(key.as_str()) {
                    current
                        .try_insert(key, value)
                        .map_err(|e| Error::other(format!("{e:?}")))?;
                }
            }
        }
    }
    std::fs::write(
        &path,
        document::to_vec_pretty(&data, allocator)
            .map_err(Error::other)?
            .as_slice(),
    )?;
    Ok(())
}

use clivaris::runtime::telemetry::{LogBus, LogSink};
use core::alloc::GlobalAlloc;
use logaris::logger::{FileLogger, LogEvent, LogFormat};
use std::sync::Mutex;
pub struct FileSink {
    inner: Mutex<FileLogger<crate::runtime::platform::LogFileWriter>>,
}
impl FileSink {
    pub fn new(path: impl Into<std::path::PathBuf>, output: LogFormat) -> Self {
        Self {
            inner: Mutex::new(FileLogger::new(
                crate::runtime::platform::LogFileWriter::new(path.into()),
                output,
            )),
        }
    }
}
impl<A: GlobalAlloc + Copy> LogSink<A> for FileSink {
    fn accept(&self, event: &LogEvent<A>) {
        let _ = self.inner.lock().unwrap().try_emit(event);
    }
}

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(crate) trait Context<T> {
    fn context(self, message: impl std::fmt::Display) -> Result<T>;
    #[cfg(feature = "remote")]
    fn with_context(self, message: impl FnOnce() -> String) -> Result<T>;
}
impl<T, E: std::fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context(self, message: impl std::fmt::Display) -> Result<T> {
        self.map_err(|e| std::io::Error::other(format!("{message}: {e}")).into())
    }
    #[cfg(feature = "remote")]
    fn with_context(self, message: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|e| std::io::Error::other(format!("{}: {e}", message())).into())
    }
}
impl<T> Context<T> for Option<T> {
    fn context(self, message: impl std::fmt::Display) -> Result<T> {
        self.ok_or_else(|| std::io::Error::other(message.to_string()).into())
    }
    #[cfg(feature = "remote")]
    fn with_context(self, message: impl FnOnce() -> String) -> Result<T> {
        self.ok_or_else(|| std::io::Error::other(message()).into())
    }
}

pub(crate) fn log_bus(
    capacity: usize,
) -> core::result::Result<
    LogBus<std::alloc::System, Box<dyn LogSink<std::alloc::System>>>,
    primaris::GateAllocError,
> {
    LogBus::new(capacity, std::alloc::System, std::thread::yield_now)
}

/// Collect host-only invocation details for the portable parameter API.
pub(crate) fn parameters(
    cfg: &clivaris::runtime::config::Config<std::alloc::System>,
    argv: &[String],
    cwd: &Path,
    model: &str,
    ai: bool,
) -> clivaris::runtime::params::ParamSet<std::alloc::System> {
    let executable = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "clivaris".into());
    let args = if argv.is_empty() {
        "—".to_owned()
    } else {
        argv.join(" ")
    };
    clivaris::runtime::params::ParamSet::from_runtime(
        cfg,
        clivaris::runtime::params::Invocation {
            executable: &executable,
            arguments: &args,
            directory: &cwd.to_string_lossy(),
            config_file: &config_path().to_string_lossy(),
            model,
            ai,
        },
        std::alloc::System,
    )
    .expect("parameter allocation")
}
pub(crate) fn seed_params(
    bus: &LogBus<std::alloc::System, Box<dyn LogSink<std::alloc::System>>>,
    cfg: &clivaris::runtime::config::Config<std::alloc::System>,
    argv: &[String],
    cwd: &Path,
    model: &str,
    params: &clivaris::runtime::params::ParamSet<std::alloc::System>,
) {
    let args = if argv.is_empty() {
        "—".to_owned()
    } else {
        argv.join(" ")
    };
    if let Err(error) =
        clivaris::runtime::params::seed(bus, cfg, &args, &cwd.to_string_lossy(), model, params)
    {
        bus.error("terminal", "params.allocation", &format!("{error:?}"));
    }
}
