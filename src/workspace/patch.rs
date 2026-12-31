use std::path::{Path, PathBuf};

/// A reversible record of a file mutation.
#[derive(Debug, Clone)]
pub struct Patch {
    pub id: String,
    pub path: PathBuf,
    pub tool: String,
    /// None when the file did not exist before the change.
    pub before: Option<String>,
    pub after: Option<String>,
    pub at: std::time::SystemTime,
    pub applied: bool,
}

impl Patch {
    pub fn kind(&self) -> PatchKind {
        match (&self.before, &self.after) {
            (None, Some(_)) => PatchKind::Create,
            (Some(_), None) => PatchKind::Delete,
            _ => PatchKind::Modify,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchKind {
    Create,
    Modify,
    Delete,
}

impl PatchKind {
    pub fn label(&self) -> &'static str {
        match self {
            PatchKind::Create => "created",
            PatchKind::Modify => "modified",
            PatchKind::Delete => "deleted",
        }
    }
}

/// A single hunk in a unified diff.
#[derive(Debug, Clone)]
pub struct Hunk {
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub marker: char,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub text: String,
}

impl DiffLine {
    pub fn style(&self) -> DiffStyle {
        match self.marker {
            '+' => DiffStyle::Add,
            '-' => DiffStyle::Remove,
            '@' => DiffStyle::Header,
            _ => DiffStyle::Context,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStyle {
    Add,
    Remove,
    Header,
    Context,
}

pub fn diff(before: &str, after: &str) -> Vec<Hunk> {
    let a: Vec<_> = before.lines().collect();
    let b: Vec<_> = after.lines().collect();
    let mut matched = Vec::new();
    matches_in(&a, &b, 0, 0, &mut matched);
    let mut lines = Vec::new();
    let (mut old, mut new) = (0, 0);
    for (i, j) in matched.into_iter().chain([(a.len(), b.len())]) {
        while old < i {
            lines.push(DiffLine {
                marker: '-',
                old_no: Some(old + 1),
                new_no: None,
                text: a[old].into(),
            });
            old += 1;
        }
        while new < j {
            lines.push(DiffLine {
                marker: '+',
                old_no: None,
                new_no: Some(new + 1),
                text: b[new].into(),
            });
            new += 1;
        }
        if i < a.len() {
            lines.push(DiffLine {
                marker: ' ',
                old_no: Some(i + 1),
                new_no: Some(j + 1),
                text: a[i].into(),
            });
            old += 1;
            new += 1;
        }
    }
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.marker == ' ' {
            continue;
        }
        let start = i.saturating_sub(3);
        let end = (i + 4).min(lines.len());
        if let Some(last) = ranges.last_mut().filter(|last| last.end >= start) {
            last.end = end;
        } else {
            ranges.push(start..end);
        }
    }
    let (mut prev, mut old_start, mut new_start) = (0, 1, 1);
    ranges
        .into_iter()
        .map(|range| {
            old_start += range.start - prev;
            new_start += range.start - prev;
            prev = range.end;
            let lines = lines[range].to_vec();
            let old_len = lines.iter().filter(|l| l.old_no.is_some()).count();
            let new_len = lines.iter().filter(|l| l.new_no.is_some()).count();
            let h = Hunk {
                old_start,
                new_start,
                old_len,
                new_len,
                lines,
            };
            old_start += old_len;
            new_start += new_len;
            h
        })
        .collect()
}

// Hirschberg split: only retain the most recent row in each direction.
fn scores(a: &[&str], b: &[&str], reverse: bool) -> Vec<usize> {
    let mut row = vec![0; b.len() + 1];
    for i in 0..a.len() {
        let mut diagonal = 0;
        let left = a[if reverse { a.len() - 1 - i } else { i }];
        for j in 0..b.len() {
            let above = row[j + 1];
            row[j + 1] = if left == b[if reverse { b.len() - 1 - j } else { j }] {
                diagonal + 1
            } else {
                above.max(row[j])
            };
            diagonal = above;
        }
    }
    row
}
fn matches_in(a: &[&str], b: &[&str], x: usize, y: usize, out: &mut Vec<(usize, usize)>) {
    let first = a.iter().zip(b).take_while(|(l, r)| l == r).count();
    out.extend((0..first).map(|i| (x + i, y + i)));
    let last = a[first..]
        .iter()
        .rev()
        .zip(b[first..].iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    let (left, right) = (&a[first..a.len() - last], &b[first..b.len() - last]);
    if left.len() == 1 {
        if let Some(j) = right.iter().position(|v| v == &left[0]) {
            out.push((x + first, y + first + j));
        }
    } else if !left.is_empty() && !right.is_empty() {
        let mid = left.len() / 2;
        let cut = {
            let f = scores(&left[..mid], right, false);
            let g = scores(&left[mid..], right, true);
            (0..=right.len())
                .max_by_key(|j| f[*j] + g[right.len() - j])
                .unwrap()
        };
        matches_in(&left[..mid], &right[..cut], x + first, y + first, out);
        matches_in(
            &left[mid..],
            &right[cut..],
            x + first + mid,
            y + first + cut,
            out,
        );
    }
    out.extend((1..=last).rev().map(|i| (x + a.len() - i, y + b.len() - i)));
}

pub struct PatchStore {
    patches: Vec<Patch>,
    undone: Vec<Patch>,
    cwd: PathBuf,
    limit: usize,
}

impl PatchStore {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            patches: vec![],
            undone: vec![],
            cwd,
            limit: 200,
        }
    }

    pub fn patches(&self) -> &[Patch] {
        &self.patches
    }

    /// Record a change and apply it to disk.
    pub fn apply(
        &mut self,
        path: &Path,
        tool: &str,
        after: Option<String>,
    ) -> std::io::Result<Patch> {
        let abs = self.absolute(path);
        let before = std::fs::read_to_string(&abs).ok();
        let patch = Patch {
            id: crate::platform::id(),
            path: abs.clone(),
            tool: tool.to_string(),
            before,
            after,
            at: std::time::SystemTime::now(),
            applied: true,
        };
        self.write_disk(&abs, patch.after.as_deref())?;
        self.undone.clear();
        self.patches.push(patch);
        if self.patches.len() > self.limit {
            self.patches.remove(0);
        }
        Ok(self.patches.last().cloned().unwrap())
    }

    /// Revert the newest change. Returns the patch that was undone.
    pub fn undo(&mut self) -> Option<Patch> {
        let idx = self.patches.iter().rposition(|p| p.applied)?;
        let patch = self.patches[idx].clone();
        if self
            .write_disk(&patch.path, patch.before.as_deref())
            .is_ok()
        {
            self.patches.remove(idx);
            self.undone.push(patch.clone());
            Some(patch)
        } else {
            None
        }
    }

    /// Re-apply the most recently undone change.
    pub fn redo(&mut self, patch: &Patch) -> std::io::Result<()> {
        let current = match std::fs::read_to_string(&patch.path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if current != patch.before {
            return Err(std::io::Error::other("File changed since undo"));
        }
        self.write_disk(&patch.path, patch.after.as_deref())?;
        if self.undone.last().is_some_and(|p| p.id == patch.id) {
            self.undone.pop();
            self.patches.push(patch.clone());
        }
        Ok(())
    }

    pub fn redo_latest(&mut self) -> std::io::Result<Option<PathBuf>> {
        let Some(patch) = self.undone.last().cloned() else {
            return Ok(None);
        };
        self.redo(&patch)?;
        Ok(Some(patch.path))
    }

    pub fn set_cwd(&mut self, cwd: PathBuf) {
        self.cwd = cwd;
    }
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn revert_all(&mut self) -> Vec<PathBuf> {
        let mut touched = vec![];
        while let Some(p) = self.undo() {
            touched.push(p.path);
        }
        touched
    }

    /// Files changed during this session, with a condensed stat line.
    pub fn summary(&self) -> Vec<(PathBuf, PatchKind, usize, usize)> {
        let mut per_file: std::collections::BTreeMap<PathBuf, (usize, usize, PatchKind)> =
            Default::default();
        for p in &self.patches {
            let e = per_file.entry(p.path.clone()).or_insert((0, 0, p.kind()));
            let d = diff(
                p.before.as_deref().unwrap_or(""),
                p.after.as_deref().unwrap_or(""),
            );
            for h in d {
                for l in h.lines {
                    match l.style() {
                        DiffStyle::Add => e.0 += 1,
                        DiffStyle::Remove => e.1 += 1,
                        _ => {}
                    }
                }
            }
            if p.kind() == PatchKind::Create {
                e.2 = PatchKind::Create;
            }
        }
        per_file
            .into_iter()
            .map(|(k, v)| (k, v.2, v.0, v.1))
            .collect()
    }

    pub fn absolute(&self, p: &Path) -> PathBuf {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.cwd.join(p)
        }
    }

    pub fn relative(&self, p: &Path) -> String {
        p.strip_prefix(&self.cwd).unwrap_or(p).display().to_string()
    }

    fn write_disk(&self, abs: &Path, content: Option<&str>) -> std::io::Result<()> {
        match content {
            Some(text) => {
                if let Some(parent) = abs.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(abs, text)
            }
            None => match std::fs::remove_file(abs) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            },
        }
    }
}

use clivaris::runtime::files::{json_field, json_object, json_optional};
use core::alloc::GlobalAlloc;
use omnifile::{
    api::ConvertError,
    desktop::json::document::{Decode, Encode, Value},
};
use primaris::{scratch::string::Utf8String, Vector};

impl<A: GlobalAlloc + Copy> Encode<A> for Patch {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert("id", self.id.as_str().encode(allocator)?, allocator)?;
        v.try_insert("path", self.path.to_str().encode(allocator)?, allocator)?;
        v.try_insert("tool", self.tool.as_str().encode(allocator)?, allocator)?;
        v.try_insert(
            "before",
            self.before.as_deref().encode(allocator)?,
            allocator,
        )?;
        v.try_insert("after", self.after.as_deref().encode(allocator)?, allocator)?;
        let mut time = Value::Null;
        if let Ok(t) = self.at.duration_since(std::time::UNIX_EPOCH) {
            time.try_insert(
                "secs_since_epoch",
                t.as_secs().encode(allocator)?,
                allocator,
            )?;
            time.try_insert(
                "nanos_since_epoch",
                t.subsec_nanos().encode(allocator)?,
                allocator,
            )?;
        }
        v.try_insert("at", time, allocator)?;
        v.try_insert("applied", self.applied.encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for Patch {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            id: json_field::<Utf8String<A>, _>(&mut f, "id", allocator)?
                .as_str()
                .to_owned(),
            path: PathBuf::from(
                json_field::<Utf8String<A>, _>(&mut f, "path", allocator)?.as_str(),
            ),
            tool: json_field::<Utf8String<A>, _>(&mut f, "tool", allocator)?
                .as_str()
                .to_owned(),
            before: json_optional::<Utf8String<A>, _>(&mut f, "before", allocator)?
                .map(|v| v.as_str().to_owned()),
            after: json_optional::<Utf8String<A>, _>(&mut f, "after", allocator)?
                .map(|v| v.as_str().to_owned()),
            at: {
                let mut time = json_object(
                    f.remove("at")
                        .ok_or_else(|| ConvertError::structure("Missing patch time"))?, allocator,
                )?;
                let seconds = json_field::<u64, _>(&mut time, "secs_since_epoch", allocator)?;
                let nanos = json_field::<u32, _>(&mut time, "nanos_since_epoch", allocator)?;
                if nanos >= 1_000_000_000 {
                    return Err(ConvertError::structure("Invalid patch time"));
                }
                std::time::UNIX_EPOCH
                    .checked_add(std::time::Duration::new(seconds, nanos))
                    .ok_or_else(|| ConvertError::structure("Patch time out of range"))?
            },
            applied: json_field(&mut f, "applied", allocator)?,
        })
    }
}
impl<A: GlobalAlloc + Copy> Encode<A> for PatchStore {
    fn encode(&self, allocator: A) -> Result<Value<A>, ConvertError> {
        let mut v = Value::Null;
        v.try_insert(
            "patches",
            self.patches.as_slice().encode(allocator)?,
            allocator,
        )?;
        v.try_insert(
            "undone",
            self.undone.as_slice().encode(allocator)?,
            allocator,
        )?;
        v.try_insert("cwd", self.cwd.to_str().encode(allocator)?, allocator)?;
        v.try_insert("limit", self.limit.encode(allocator)?, allocator)?;
        Ok(v)
    }
}
impl<A: GlobalAlloc + Copy> Decode<A> for PatchStore {
    fn decode(value: Value<A>, allocator: A) -> Result<Self, ConvertError> {
        let mut f = json_object(value, allocator)?;
        Ok(Self {
            patches: json_field::<Vector<Patch, A>, _>(&mut f, "patches", allocator)?
                .into_iter()
                .collect(),
            undone: json_field::<Vector<Patch, A>, _>(&mut f, "undone", allocator)?
                .into_iter()
                .collect(),
            cwd: PathBuf::from(json_field::<Utf8String<A>, _>(&mut f, "cwd", allocator)?.as_str()),
            limit: json_field(&mut f, "limit", allocator)?,
        })
    }
}
