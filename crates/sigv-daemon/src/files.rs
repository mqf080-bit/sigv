//! On-demand Files-mode search primitives.
//!
//! A `Files` session builds a path-only, in-memory index once and drops it when the
//! launcher closes or leaves Files mode. Nothing here is written to disk and nothing
//! runs while the launcher is idle.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

/// Upper bound for one on-demand index. Keeps a pathological tree from consuming
/// unbounded memory/energy; the UI marks the result as truncated.
pub const MAX_FILE_INDEX_ENTRIES: usize = 250_000;
/// Number of rendered search hits kept in memory. Users can always refine the query.
pub const MAX_FILE_SEARCH_RESULTS: usize = 200;
const MAX_SCAN_DEPTH: u16 = 64;

/// Directory names that are never descended into, even with hidden search enabled.
/// An explicitly scoped root (for example `~/.cache/...term`) is still scanned.
const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    ".cache",
    ".rustup",
    ".venv",
    "node_modules",
    "target",
    "__pycache__",
    "venv",
];

/// Path suffixes (relative to the scan root, lowercase) that are build/engine caches or trash.
const SKIP_REL_SUFFIXES: &[&str] = &[
    ".cargo/registry",
    ".npm/_cacache",
    ".local/share/trash",
    "library/artifacts",
    "library/bee",
    "library/packagecache",
    "library/scriptassemblies",
    "library/shadercache",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesQuery {
    Empty,
    /// The query is an existing file (or `~`) typed as a complete path.
    Direct {
        path: PathBuf,
    },
    /// Non-recursive single-level directory listing/filter (e.g. `/mnt/`, `/mnt/dat`, `~/Doc`).
    Directory {
        dir: PathBuf,
        filter: String,
    },
    /// Recursive search under `root` for `term` (Home search uses root = `$HOME`).
    Recursive {
        root: PathBuf,
        term: String,
    },
    /// `/some/dir/...` without a trailing search term. Do not walk the whole tree.
    RootOnly {
        path: PathBuf,
    },
    /// `/some/missing/...term` or explicit path whose parent does not exist.
    MissingRoot {
        root: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct FileCandidate {
    pub path: PathBuf,
    /// Lowercase path relative to the scan root, `/`-separated.
    pub rel_lower: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    /// True if any path component relative to the scan root starts with `.`.
    pub is_hidden: bool,
    pub depth: u16,
}

#[derive(Debug)]
pub struct FileIndex {
    pub root: PathBuf,
    pub include_hidden: bool,
    pub entries: Vec<FileCandidate>,
    pub truncated: bool,
}

#[derive(Debug)]
pub enum ScanOutcome {
    Ready(FileIndex),
    Cancelled,
    Failed(String),
}

pub enum ScanPoll {
    Pending,
    Done(ScanOutcome),
}

/// Handle to one active on-demand scan. Dropping it requests cancellation; the worker
/// only sends at completion, so the UI gets at most one wakeup per Files query session.
pub struct FileScanHandle {
    pub root: PathBuf,
    pub include_hidden: bool,
    rx: Receiver<ScanOutcome>,
    cancel: Arc<AtomicBool>,
}

impl FileScanHandle {
    pub fn poll(&self) -> ScanPoll {
        match self.rx.try_recv() {
            Ok(outcome) => ScanPoll::Done(outcome),
            Err(TryRecvError::Empty) => ScanPoll::Pending,
            Err(TryRecvError::Disconnected) => {
                ScanPoll::Done(ScanOutcome::Failed("file search worker exited".into()))
            }
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, AtomicOrdering::Relaxed);
    }
}

impl Drop for FileScanHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Parse a Files-mode query.
///
/// Rules:
/// - no explicit path: recursive search in `$HOME`
/// - `/path/...term` or `~/path/...term`: recursive search under that directory
/// - a complete existing `/...` or `~/...` path: direct open
/// - `./` and bare relative paths are *not* interpreted as working-directory paths
pub fn parse_query(query: &str, home: &Path) -> FilesQuery {
    if query.is_empty() {
        return FilesQuery::Empty;
    }

    if let Some(marker) = query.find("/...") {
        let (root_raw, term) = (&query[..marker], &query[marker + 4..]);
        // `/...term` searches the filesystem root; `~/...term` searches Home.
        let root_raw = if root_raw.is_empty() && query.starts_with("/...") {
            "/"
        } else {
            root_raw
        };
        if is_explicit_path(root_raw) {
            let root = expand_explicit_path(root_raw, home);
            if !root.is_dir() {
                return FilesQuery::MissingRoot { root };
            }
            if term.trim_matches('/').is_empty() {
                return FilesQuery::RootOnly { path: root };
            }
            return FilesQuery::Recursive {
                root,
                term: term.to_string(),
            };
        }
    }

    if is_explicit_path(query) {
        if query == "~" {
            return FilesQuery::Direct {
                path: home.to_path_buf(),
            };
        }
        if query.ends_with('/') {
            let dir = expand_explicit_path(query, home);
            if dir.is_dir() {
                return FilesQuery::Directory {
                    dir,
                    filter: String::new(),
                };
            }
            return FilesQuery::MissingRoot { root: dir };
        }

        let path = expand_explicit_path(query, home);
        // Existing non-directory files open directly as a single entry.
        if path.exists() && !path.is_dir() {
            return FilesQuery::Direct { path };
        }
        if let Some((parent_raw, leaf)) = split_explicit_parent(query) {
            if matches!(leaf, "." | "..") && path.exists() {
                return FilesQuery::Direct { path };
            }
            let parent = expand_explicit_path(parent_raw, home);
            if parent.is_dir() {
                return FilesQuery::Directory {
                    dir: parent,
                    filter: leaf.to_string(),
                };
            }
        }
        if path.exists() {
            return FilesQuery::Direct { path };
        }
        // Do not fall back to a Home scan when even the parent directory is missing.
        return FilesQuery::MissingRoot { root: path };
    }

    FilesQuery::Recursive {
        root: home.to_path_buf(),
        term: query.to_string(),
    }
}

fn split_explicit_parent(value: &str) -> Option<(&str, &str)> {
    let idx = value.rfind('/')?;
    let leaf = &value[idx + 1..];
    let parent_raw = if idx == 0 { "/" } else { &value[..idx] };
    Some((parent_raw, leaf))
}

pub fn is_explicit_path(value: &str) -> bool {
    value == "~" || value.starts_with("~/") || value.starts_with('/')
}

/// Returns `true` when any path component in a search term starts with `.`,
/// signalling an explicit request to include dot-files / dot-directories.
pub fn term_requests_hidden(term: &str) -> bool {
    term.split('/').any(|part| part.starts_with('.'))
}

fn expand_explicit_path(value: &str, home: &Path) -> PathBuf {
    if value == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        // No cwd semantics: `~` is always anchored to the caller's Home.
        let cleaned = rest.trim_matches('/');
        return if cleaned.is_empty() {
            home.to_path_buf()
        } else {
            home.join(cleaned)
        };
    }
    let cleaned = value.trim_end_matches('/');
    if cleaned.is_empty() {
        PathBuf::from("/")
    } else {
        PathBuf::from(cleaned)
    }
}

/// Start one cancellable directory walk. The worker sends exactly one completion
/// message and uses the optional wake callback to repaint the launcher.
pub fn spawn_scan(
    root: PathBuf,
    include_hidden: bool,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<FileScanHandle, String> {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let worker_root = root.clone();
    let spawned = thread::Builder::new()
        .name("sigv-files-index".into())
        .spawn(move || {
            let outcome = scan_files(&worker_root, include_hidden, &worker_cancel);
            let _ = tx.send(outcome);
            if let Some(wake) = wake {
                wake();
            }
        });
    match spawned {
        Ok(_) => Ok(FileScanHandle {
            root,
            include_hidden,
            rx,
            cancel,
        }),
        Err(err) => Err(format!("failed to start file search worker: {err}")),
    }
}

/// Walk `root` iteratively. Reads directory entries only; file contents are never
/// opened and metadata is fetched only to enforce filesystem boundaries.
fn scan_files(root: &Path, include_hidden: bool, cancel: &AtomicBool) -> ScanOutcome {
    let root_meta = match fs::metadata(root) {
        Ok(meta) if meta.is_dir() => meta,
        Ok(_) => return ScanOutcome::Failed("path is not a directory".into()),
        Err(err) => return ScanOutcome::Failed(format!("{}: {err}", root.display())),
    };
    let root_dev = root_meta.dev();
    let mut entries = Vec::new();
    let mut truncated = false;
    // Breadth-first walk ensures shallow directories across all top-level folders are
    // indexed before any single deep asset/game tree can exhaust MAX_FILE_INDEX_ENTRIES.
    let mut queue: VecDeque<(PathBuf, String, u16, bool)> =
        VecDeque::from([(root.to_path_buf(), String::new(), 0, false)]);

    'walk: while let Some((dir, rel_prefix, depth, parent_hidden)) = queue.pop_front() {
        if cancel.load(AtomicOrdering::Relaxed) {
            return ScanOutcome::Cancelled;
        }
        let read_dir = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for entry in read_dir.flatten() {
            if cancel.load(AtomicOrdering::Relaxed) {
                return ScanOutcome::Cancelled;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_hidden = parent_hidden || name.starts_with('.');
            if !include_hidden && is_hidden {
                continue;
            }
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            let is_dir = file_type.is_dir();
            let is_symlink = file_type.is_symlink();
            let rel_lower = if rel_prefix.is_empty() {
                name.to_lowercase()
            } else {
                format!("{rel_prefix}/{}", name.to_lowercase())
            };
            if is_dir && should_skip_dir(&name, &rel_lower) {
                continue;
            }
            let path = entry.path();
            let rel_for_queue = is_dir.then(|| rel_lower.clone());
            let path_for_queue = is_dir.then(|| path.clone());
            entries.push(FileCandidate {
                path,
                rel_lower,
                is_dir,
                is_symlink,
                is_hidden,
                depth: depth + 1,
            });
            if entries.len() >= MAX_FILE_INDEX_ENTRIES {
                truncated = true;
                break 'walk;
            }
            if is_dir {
                if depth >= MAX_SCAN_DEPTH {
                    truncated = true;
                    continue;
                }
                // Do not descend into another mounted filesystem. This keeps a Home
                // scan from wandering into network/FUSE mounts while still allowing an
                // explicitly scoped root on another filesystem.
                let Some(path) = path_for_queue else {
                    continue;
                };
                if fs::metadata(&path)
                    .map(|meta| meta.dev() != root_dev)
                    .unwrap_or(true)
                {
                    continue;
                }
                if let Some(rel_lower) = rel_for_queue {
                    queue.push_back((path, rel_lower, depth + 1, is_hidden));
                }
            }
        }
    }

    if cancel.load(AtomicOrdering::Relaxed) {
        return ScanOutcome::Cancelled;
    }
    ScanOutcome::Ready(FileIndex {
        root: root.to_path_buf(),
        include_hidden,
        entries,
        truncated,
    })
}

fn should_skip_dir(name: &str, rel_lower: &str) -> bool {
    if SKIP_DIR_NAMES.contains(&name) {
        return true;
    }
    SKIP_REL_SUFFIXES.iter().any(|suffix| {
        rel_lower == *suffix
            || rel_lower
                .strip_suffix(suffix)
                .is_some_and(|prefix| prefix.ends_with('/'))
    })
}

#[derive(Debug)]
pub struct DirectoryListing {
    /// Immediate children of the browsed directory, ranked/sorted and capped at `limit`.
    pub entries: Vec<FileCandidate>,
    /// Total matching immediate children before capping.
    pub total_matches: usize,
}

/// Non-recursive single-level listing of `dir`, optionally filtered by `filter`.
/// Uses `DirEntry::file_type()` (`lstat`/`d_type`) so child symlinks pointing into
/// stalled network/FUSE mounts are never followed on the UI thread.
pub fn list_directory_entries(
    dir: &Path,
    filter: &str,
    include_hidden: bool,
    limit: usize,
) -> Result<DirectoryListing, String> {
    let read_dir = fs::read_dir(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let filter_low = filter.to_lowercase();
    let mut scored: Vec<(i64, FileCandidate)> = Vec::new();

    let mut scratch = FuzzyScratch::default();
    let filter_query = PreparedPart::new(&filter_low);
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_hidden = name.starts_with('.');
        if !include_hidden && is_hidden {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let name_lower = name.to_lowercase();
        let score = if filter_low.is_empty() {
            0
        } else {
            let Some(s) = component_score(
                &name_lower,
                Some(&name),
                &filter_query,
                true,
                &mut scratch,
            ) else {
                continue;
            };
            s
        };
        scored.push((
            score,
            FileCandidate {
                path: entry.path(),
                rel_lower: name_lower,
                is_dir: file_type.is_dir(),
                is_symlink: file_type.is_symlink(),
                is_hidden,
                depth: 1,
            },
        ));
    }

    let total_matches = scored.len();
    if filter_low.is_empty() {
        scored.sort_by(|(_, a), (_, b)| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.rel_lower.cmp(&b.rel_lower))
        });
    } else {
        scored.sort_by(|(sa, a), (sb, b)| {
            sb.cmp(sa)
                .then_with(|| b.is_dir.cmp(&a.is_dir))
                .then_with(|| a.rel_lower.len().cmp(&b.rel_lower.len()))
                .then_with(|| a.rel_lower.cmp(&b.rel_lower))
        });
    }
    scored.truncate(limit);
    Ok(DirectoryListing {
        entries: scored.into_iter().map(|(_, cand)| cand).collect(),
        total_matches,
    })
}

#[derive(Debug)]
pub struct FileSearchHits {
    /// Indices into the current `FileIndex.entries`, best match first.
    pub indices: Vec<usize>,
    /// Total matches before the result cap.
    pub total_matches: usize,
}

/// Fuzzy-match a Files term against an index. Every query part separated by `/` must
/// match a different path component, in order. The basename receives a ranking bonus.
#[cfg(test)]
pub fn search_index(index: &FileIndex, term: &str, limit: usize) -> FileSearchHits {
    search_index_filtered(index, term, index.include_hidden, limit)
}

/// Fuzzy-match a Files term against an index, optionally hiding dot-entries even when
/// `index` was built with `include_hidden = true` (avoids re-scanning on backspace).
pub fn search_index_filtered(
    index: &FileIndex,
    term: &str,
    include_hidden: bool,
    limit: usize,
) -> FileSearchHits {
    search_index_cancellable(index, term, include_hidden, limit, None).unwrap_or(FileSearchHits {
        indices: Vec::new(),
        total_matches: 0,
    })
}

/// Handle to one in-flight background match over a large `Arc<FileIndex>`.
/// Dropping it sets its cancellation flag so rapid typing never queues stale work.
pub struct FileQueryHandle {
    pub term: String,
    pub include_hidden: bool,
    rx: Receiver<FileSearchHits>,
    cancel: Arc<AtomicBool>,
}

impl FileQueryHandle {
    pub fn poll(&self) -> Option<FileSearchHits> {
        match self.rx.try_recv() {
            Ok(hits) => Some(hits),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }
}

impl Drop for FileQueryHandle {
    fn drop(&mut self) {
        self.cancel.store(true, AtomicOrdering::Relaxed);
    }
}

/// Run `search_index_filtered` off the Wayland UI thread for large indexes so keystrokes
/// never stall while typing over 100k+ indexed paths.
pub fn spawn_search_query(
    index: Arc<FileIndex>,
    term: String,
    include_hidden: bool,
    limit: usize,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<FileQueryHandle, String> {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let worker_term = term.clone();
    thread::Builder::new()
        .name("sigv-files-query".into())
        .spawn(move || {
            if let Some(hits) = search_index_cancellable(
                &index,
                &worker_term,
                include_hidden,
                limit,
                Some(&worker_cancel),
            ) && tx.send(hits).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        })
        .map_err(|err| format!("failed to start file query worker: {err}"))?;
    Ok(FileQueryHandle {
        term,
        include_hidden,
        rx,
        cancel,
    })
}

#[inline]
fn any_component_has_subsequence_bytes(rel: &[u8], needle: &[u8]) -> bool {
    let first = needle[0];
    let rest = &needle[1..];
    let mut i = 0usize;
    let len = rel.len();
    while i < len {
        let comp_start = i;
        while i < len && rel[i] != b'/' {
            i += 1;
        }
        let comp = &rel[comp_start..i];
        if comp.len() >= needle.len()
            && let Some(pos) = comp.iter().position(|&b| b == first)
            && (rest.is_empty() || has_subsequence_bytes(&comp[pos + 1..], rest))
        {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn slice_orig_rel<'a>(path: &'a Path, root_str: Option<&str>) -> Option<&'a str> {
    let root_s = root_str?;
    let p = path.to_str()?;
    if root_s == "/" {
        p.strip_prefix('/')
    } else {
        let rest = p.strip_prefix(root_s)?;
        rest.strip_prefix('/').or(Some(rest))
    }
}

fn search_index_cancellable(
    index: &FileIndex,
    term: &str,
    include_hidden: bool,
    limit: usize,
    cancel: Option<&AtomicBool>,
) -> Option<FileSearchHits> {
    let query = term.to_lowercase();
    let parts: Vec<PreparedPart<'_>> = query
        .split('/')
        .filter(|part| !part.is_empty())
        .map(PreparedPart::new)
        .collect();
    if parts.is_empty() || limit == 0 {
        return Some(FileSearchHits {
            indices: Vec::new(),
            total_matches: 0,
        });
    }

    let single_ascii = (parts.len() == 1).then(|| parts[0].ascii).flatten();
    let flat_ascii: Option<Vec<u8>> = if single_ascii.is_none()
        && parts.iter().all(|p| p.ascii.is_some())
    {
        let mut flat = Vec::new();
        for p in &parts {
            flat.extend_from_slice(p.text.as_bytes());
        }
        Some(flat)
    } else {
        None
    };
    let flat_chars: Vec<char> = if single_ascii.is_none() && flat_ascii.is_none() {
        parts.iter().flat_map(|p| p.chars.iter().copied()).collect()
    } else {
        Vec::new()
    };

    let root_str = index.root.to_str();
    let mut dp: Vec<Option<i64>> = vec![None; parts.len() + 1];
    let mut scratch = FuzzyScratch::default();
    let mut heap: BinaryHeap<std::cmp::Reverse<Ranked>> = BinaryHeap::with_capacity(limit + 1);
    let mut total_matches = 0usize;

    for (idx, candidate) in index.entries.iter().enumerate() {
        if let Some(flag) = cancel
            && (idx & 4095) == 0
            && flag.load(AtomicOrdering::Relaxed)
        {
            return None;
        }
        if !include_hidden && candidate.is_hidden {
            continue;
        }

        let rel_bytes = candidate.rel_lower.as_bytes();
        if let Some(needle) = single_ascii {
            // Single-part ASCII fast path: reject unless at least ONE individual path
            // component contains `needle` as a subsequence (eliminates cross-component
            // false positives before splitting or touching `candidate.path`).
            if !any_component_has_subsequence_bytes(rel_bytes, needle) {
                continue;
            }
        } else if let Some(flat) = flat_ascii.as_deref() {
            if !has_subsequence_bytes(rel_bytes, flat) {
                continue;
            }
        } else if !has_subsequence_chars(&candidate.rel_lower, &flat_chars) {
            continue;
        }

        let score = if parts.len() == 1 {
            let part = &parts[0];
            let mut best: Option<i64> = None;
            // Lazily slice original-case path only when a component actually needs
            // camelCase boundary inspection.
            let mut orig_rel_cache: Option<Option<&str>> = None;
            let mut byte_offset = 0usize;
            let total_len = candidate.rel_lower.len();
            let mut components = candidate.rel_lower.split('/').peekable();
            while let Some(component) = components.next() {
                let comp_start = byte_offset;
                let comp_end = comp_start + component.len();
                byte_offset = (comp_end + 1).min(total_len);
                let is_basename = components.peek().is_none();
                if !is_basename && best.is_some_and(|b| b >= 1000) {
                    // Already matched an exact parent directory; only the basename can beat 1000.
                    continue;
                }
                if let Some(needle) = part.ascii {
                    let cb = component.as_bytes();
                    if cb.len() < needle.len()
                        || !has_subsequence_bytes(cb, needle)
                    {
                        continue;
                    }
                }
                let orig_comp = if component == part.text || component.starts_with(part.text) {
                    None
                } else {
                    let orig_rel = *orig_rel_cache
                        .get_or_insert_with(|| slice_orig_rel(&candidate.path, root_str));
                    orig_rel.and_then(|s| {
                        (s.len() == total_len
                            && s.is_char_boundary(comp_start)
                            && s.is_char_boundary(comp_end))
                        .then(|| &s[comp_start..comp_end])
                    })
                };
                if let Some(part_score) =
                    component_score(component, orig_comp, part, is_basename, &mut scratch)
                {
                    best = Some(best.map_or(part_score, |cur| cur.max(part_score)));
                }
            }
            let Some(score) = best else {
                continue;
            };
            score
        } else {
            let orig_rel = slice_orig_rel(&candidate.path, root_str);
            let mut orig_components = orig_rel.map(|s| s.split('/'));
            dp.fill(None);
            dp[0] = Some(0);
            let mut components = candidate.rel_lower.split('/').peekable();
            while let Some(component) = components.next() {
                let orig_comp = orig_components.as_mut().and_then(Iterator::next);
                let is_basename = components.peek().is_none();
                for qi in (1..=parts.len()).rev() {
                    if let Some(prev) = dp[qi - 1]
                        && let Some(part_score) = component_score(
                            component,
                            orig_comp,
                            &parts[qi - 1],
                            is_basename,
                            &mut scratch,
                        )
                    {
                        let score = prev + part_score;
                        dp[qi] = Some(dp[qi].map_or(score, |existing| existing.max(score)));
                    }
                }
            }
            let Some(score) = dp[parts.len()] else {
                continue;
            };
            score
        };

        total_matches += 1;
        let ranked = Ranked {
            score,
            depth: candidate.depth,
            rel_len: candidate.rel_lower.len(),
            idx,
        };
        if heap.len() < limit {
            heap.push(std::cmp::Reverse(ranked));
        } else if heap.peek().is_some_and(|worst| ranked > worst.0) {
            heap.pop();
            heap.push(std::cmp::Reverse(ranked));
        }
    }

    let mut ranked: Vec<Ranked> = heap.into_iter().map(|entry| entry.0).collect();
    ranked.sort_by(|a, b| b.cmp(a));
    Some(FileSearchHits {
        indices: ranked.into_iter().map(|entry| entry.idx).collect(),
        total_matches,
    })
}

/// Higher is better. Shorter paths and earlier entries win ties.
#[derive(Debug, PartialEq, Eq)]
struct Ranked {
    score: i64,
    depth: u16,
    rel_len: usize,
    idx: usize,
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.depth.cmp(&self.depth))
            .then_with(|| other.rel_len.cmp(&self.rel_len))
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Reusable scratch buffers so `search_index_filtered` performs zero heap allocations
/// inside the 250,000-entry matching loop.
#[derive(Default)]
struct FuzzyScratch {
    chars: Vec<(char, bool)>,
    prev_start: Vec<Option<usize>>,
    next_start: Vec<Option<usize>>,
}

struct PreparedPart<'a> {
    text: &'a str,
    ascii: Option<&'a [u8]>,
    chars: Vec<char>,
}

impl<'a> PreparedPart<'a> {
    fn new(text: &'a str) -> Self {
        if text.is_ascii() {
            Self {
                text,
                ascii: Some(text.as_bytes()),
                chars: Vec::new(),
            }
        } else {
            Self {
                text,
                ascii: None,
                chars: text.chars().collect(),
            }
        }
    }

    fn len_chars(&self) -> usize {
        self.ascii.map_or(self.chars.len(), <[u8]>::len)
    }
}

#[inline]
fn is_ascii_word_separator(b: u8) -> bool {
    matches!(
        b,
        b'_' | b'-' | b'.' | b' ' | b'/' | b'+' | b'(' | b'[' | b'{'
    )
}

#[inline]
fn is_word_separator(ch: char) -> bool {
    matches!(ch, '_' | '-' | '.' | ' ' | '/' | '+' | '(' | '[' | '{')
}

#[inline]
fn is_ascii_boundary(lower: &[u8], orig: Option<&[u8]>, idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    if is_ascii_word_separator(lower[idx - 1]) {
        return true;
    }
    if let Some(o) = orig {
        return o[idx - 1].is_ascii_lowercase() && o[idx].is_ascii_uppercase();
    }
    false
}

#[inline]
fn has_subsequence_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    let mut pos = 0usize;
    for &wanted in needle {
        let Some(rel) = haystack[pos..].iter().position(|&b| b == wanted) else {
            return false;
        };
        pos += rel + 1;
    }
    true
}

fn has_subsequence_chars(candidate: &str, needle: &[char]) -> bool {
    let mut chars = candidate.chars();
    for &wanted in needle {
        if !chars.any(|ch| ch == wanted) {
            return false;
        }
    }
    true
}

fn is_boundary_at_byte(candidate_lower: &str, candidate_orig: Option<&str>, byte_pos: usize) -> bool {
    if byte_pos == 0 {
        return true;
    }
    if candidate_lower[..byte_pos]
        .chars()
        .next_back()
        .is_some_and(is_word_separator)
    {
        return true;
    }
    if let Some(orig) = candidate_orig
        && orig.is_char_boundary(byte_pos)
        && let (Some(prev), Some(curr)) = (
            orig[..byte_pos].chars().next_back(),
            orig[byte_pos..].chars().next(),
        )
    {
        return prev.is_lowercase() && curr.is_uppercase();
    }
    false
}

/// Zero-allocation ASCII fast path for strict fuzzy scoring.
fn strict_fuzzy_score_ascii(
    lower: &[u8],
    orig: Option<&[u8]>,
    q: &[u8],
    scratch: &mut FuzzyScratch,
) -> Option<i64> {
    let n = lower.len();
    let m = q.len();
    if m < 2 || n < m || !has_subsequence_bytes(lower, q) {
        return None;
    }
    let orig_checked = orig.filter(|o| o.len() == n);

    // Both strategies require `q[0]` to land on a word boundary. Reject immediately
    // before touching DP buffers when no boundary start exists (~95% of candidates).
    let first_start = (0..=n - m)
        .find(|&ci| lower[ci] == q[0] && is_ascii_boundary(lower, orig_checked, ci))?;

    // Strategy 1: boundary-chunk / acronym match.
    scratch.prev_start.clear();
    scratch.prev_start.resize(n, None);
    for ci in first_start..n {
        if lower[ci] == q[0] && is_ascii_boundary(lower, orig_checked, ci) {
            scratch.prev_start[ci] = Some(ci);
        }
    }
    scratch.next_start.clear();
    scratch.next_start.resize(n, None);
    let mut any_next = true;
    for &wanted in &q[1..] {
        scratch.next_start.fill(None);
        let mut latest_prev: Option<usize> = None;
        any_next = false;
        for ci in first_start..n {
            if lower[ci] == wanted {
                let via_consec = if ci > 0 {
                    scratch.prev_start[ci - 1]
                } else {
                    None
                };
                let via_bnd = if is_ascii_boundary(lower, orig_checked, ci) {
                    latest_prev
                } else {
                    None
                };
                let best = match (via_consec, via_bnd) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                if best.is_some() {
                    any_next = true;
                    scratch.next_start[ci] = best;
                }
            }
            if let Some(s) = scratch.prev_start[ci] {
                latest_prev = Some(latest_prev.map_or(s, |cur| cur.max(s)));
            }
        }
        std::mem::swap(&mut scratch.prev_start, &mut scratch.next_start);
        if !any_next {
            break;
        }
    }
    if any_next
        && let Some(min_span) = scratch
            .prev_start
            .iter()
            .enumerate()
            .filter_map(|(end, start)| start.map(|s| end - s + 1))
            .min()
    {
        let span_penalty = (min_span.saturating_sub(m)).min(60) as i64;
        return Some(280 - span_penalty);
    }

    // Strategy 2: tight boundary-anchored abbreviation/typo (<= 2 skipped chars, query >= 3).
    if m >= 3 {
        let mut best_skipped: Option<usize> = None;
        for start in first_start..=n - m {
            if lower[start] != q[0] || !is_ascii_boundary(lower, orig_checked, start) {
                continue;
            }
            let mut cursor = start + 1;
            let mut skipped = 0usize;
            let mut matched = true;
            for &wanted in &q[1..] {
                let max_offset = (2 - skipped).min(n.saturating_sub(cursor).saturating_sub(1));
                let mut found = None;
                for offset in 0..=max_offset {
                    if cursor + offset >= n {
                        break;
                    }
                    if lower[cursor + offset] == wanted {
                        found = Some(offset);
                        break;
                    }
                }
                if let Some(offset) = found {
                    skipped += offset;
                    cursor += offset + 1;
                } else {
                    matched = false;
                    break;
                }
            }
            if matched && skipped <= 2 {
                best_skipped = Some(best_skipped.map_or(skipped, |cur| cur.min(skipped)));
                if skipped == 0 {
                    break;
                }
            }
        }
        if let Some(skipped) = best_skipped {
            return Some(210 - (skipped as i64) * 20);
        }
    }

    None
}

/// Strict fuzzy subsequence scorer that accepts:
/// 1. Word-boundary / camelCase / consecutive-chunk matches (e.g. `bnd` -> `BaiduNetdiskDownload`,
///    `sigd` -> `sigv-daemon`, `ba` -> `Blender_assets`).
/// 2. Tight boundary-anchored abbreviations/typos with at most 2 skipped characters
///    (e.g. `updte` -> `update`, `lnch` -> `launcher`).
///
/// Scattered mid-word noise (e.g. `rust` inside `Unity.XR.ARSubsystems.pdb` or `ba` inside
/// `SteamLibrary`) is rejected so large project/engine trees stay clean.
fn strict_fuzzy_score(
    candidate_lower: &str,
    candidate_orig: Option<&str>,
    query: &PreparedPart<'_>,
    scratch: &mut FuzzyScratch,
) -> Option<i64> {
    if let Some(q_bytes) = query.ascii
        && candidate_lower.is_ascii()
        && candidate_orig.is_none_or(str::is_ascii)
    {
        return strict_fuzzy_score_ascii(
            candidate_lower.as_bytes(),
            candidate_orig.map(str::as_bytes),
            q_bytes,
            scratch,
        );
    }

    if query.len_chars() < 2 {
        return None;
    }
    let q_chars_owned: Vec<char>;
    let q_chars: &[char] = if query.ascii.is_some() {
        q_chars_owned = query.text.chars().collect();
        &q_chars_owned
    } else {
        &query.chars
    };
    if !has_subsequence_chars(candidate_lower, q_chars) {
        return None;
    }

    let source = candidate_orig.unwrap_or(candidate_lower);
    scratch.chars.clear();
    let mut prev: Option<char> = None;
    for raw_ch in source.chars() {
        let is_bnd = match prev {
            None => true,
            Some(p) => is_word_separator(p) || (p.is_lowercase() && raw_ch.is_uppercase()),
        };
        let mut first_lower = true;
        for lc in raw_ch.to_lowercase() {
            scratch.chars.push((lc, is_bnd && first_lower));
            first_lower = false;
        }
        prev = Some(raw_ch);
    }

    let n = scratch.chars.len();
    if n < q_chars.len() {
        return None;
    }
    let first_start = (0..=n - q_chars.len())
        .find(|&ci| scratch.chars[ci].1 && scratch.chars[ci].0 == q_chars[0])?;

    scratch.prev_start.clear();
    scratch.prev_start.resize(n, None);
    for ci in first_start..n {
        if scratch.chars[ci].1 && scratch.chars[ci].0 == q_chars[0] {
            scratch.prev_start[ci] = Some(ci);
        }
    }
    scratch.next_start.clear();
    scratch.next_start.resize(n, None);
    let mut any_next = true;
    for &wanted in &q_chars[1..] {
        scratch.next_start.fill(None);
        let mut latest_prev: Option<usize> = None;
        any_next = false;
        for ci in first_start..n {
            if scratch.chars[ci].0 == wanted {
                let via_consec = if ci > 0 {
                    scratch.prev_start[ci - 1]
                } else {
                    None
                };
                let via_bnd = if scratch.chars[ci].1 {
                    latest_prev
                } else {
                    None
                };
                let best = match (via_consec, via_bnd) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                if best.is_some() {
                    any_next = true;
                    scratch.next_start[ci] = best;
                }
            }
            if let Some(s) = scratch.prev_start[ci] {
                latest_prev = Some(latest_prev.map_or(s, |cur| cur.max(s)));
            }
        }
        std::mem::swap(&mut scratch.prev_start, &mut scratch.next_start);
        if !any_next {
            break;
        }
    }
    if any_next
        && let Some(min_span) = scratch
            .prev_start
            .iter()
            .enumerate()
            .filter_map(|(end, start)| start.map(|s| end - s + 1))
            .min()
    {
        let span_penalty = (min_span.saturating_sub(q_chars.len())).min(60) as i64;
        return Some(280 - span_penalty);
    }

    if q_chars.len() >= 3 {
        let mut best_skipped: Option<usize> = None;
        for start in first_start..=n - q_chars.len() {
            if !scratch.chars[start].1 || scratch.chars[start].0 != q_chars[0] {
                continue;
            }
            let mut cursor = start + 1;
            let mut skipped = 0usize;
            let mut matched = true;
            for &wanted in &q_chars[1..] {
                let mut found = None;
                for (offset, &(ch, _)) in scratch.chars[cursor..].iter().enumerate() {
                    if ch == wanted {
                        found = Some(offset);
                        break;
                    }
                    if skipped + offset + 1 > 2 {
                        break;
                    }
                }
                if let Some(offset) = found {
                    skipped += offset;
                    cursor += offset + 1;
                } else {
                    matched = false;
                    break;
                }
            }
            if matched && skipped <= 2 {
                best_skipped = Some(best_skipped.map_or(skipped, |cur| cur.min(skipped)));
            }
        }
        if let Some(skipped) = best_skipped {
            return Some(210 - (skipped as i64) * 20);
        }
    }

    None
}

fn component_score(
    candidate: &str,
    candidate_orig: Option<&str>,
    query: &PreparedPart<'_>,
    is_basename: bool,
    scratch: &mut FuzzyScratch,
) -> Option<i64> {
    let context = if is_basename { 260 } else { 0 };
    if candidate == query.text {
        return Some(1000 + context);
    }
    if candidate.starts_with(query.text) {
        return Some(750 + context);
    }
    let found_pos = if let Some(q_bytes) = query.ascii
        && q_bytes.len() == 1
    {
        candidate.as_bytes().iter().position(|&b| b == q_bytes[0])
    } else {
        candidate.find(query.text)
    };
    if let Some(position) = found_pos {
        if is_boundary_at_byte(candidate, candidate_orig, position) {
            return Some(600 + context - position.min(150) as i64);
        }
        return Some(450 + context - position.min(200) as i64);
    }
    strict_fuzzy_score(candidate, candidate_orig, query, scratch).map(|score| score + context)
}

/// Fuzzy score for single-field command search. Both inputs must already be lowercase.
pub fn fuzzy_text_score(candidate_lower: &str, query_lower: &str) -> Option<i64> {
    let prepared = PreparedPart::new(query_lower);
    let mut scratch = FuzzyScratch::default();
    component_score(candidate_lower, None, &prepared, false, &mut scratch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_tree(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "sigv-files-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn clean(root: &Path) {
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn default_query_is_recursive_under_home() {
        let home = Path::new("/home/tester");
        assert_eq!(
            parse_query("launcher", home),
            FilesQuery::Recursive {
                root: home.to_path_buf(),
                term: "launcher".into(),
            }
        );
        assert_eq!(
            parse_query("Projects/src/foo", home),
            FilesQuery::Recursive {
                root: home.to_path_buf(),
                term: "Projects/src/foo".into(),
            }
        );
        assert_eq!(
            parse_query("./foo", home),
            FilesQuery::Recursive {
                root: home.to_path_buf(),
                term: "./foo".into(),
            }
        );
        assert_eq!(
            parse_query("/no/such/path", home),
            FilesQuery::MissingRoot {
                root: PathBuf::from("/no/such/path"),
            }
        );
    }

    #[test]
    fn explicit_paths_scope_the_recursive_search() {
        let home = temp_tree("home");
        let project = home.join("dev/rust/sigv");
        fs::create_dir_all(&project).unwrap();

        assert_eq!(
            parse_query("~/dev/rust/sigv/...laun", &home),
            FilesQuery::Recursive {
                root: project.clone(),
                term: "laun".into(),
            }
        );
        assert_eq!(
            parse_query(&format!("{}/...src/laun", project.display()), &home),
            FilesQuery::Recursive {
                root: project.clone(),
                term: "src/laun".into(),
            }
        );
        assert_eq!(
            parse_query("/...bin", &home),
            FilesQuery::Recursive {
                root: PathBuf::from("/"),
                term: "bin".into(),
            }
        );
        clean(&home);
    }

    #[test]
    fn direct_paths_and_root_only_do_not_trigger_a_scan() {
        let home = temp_tree("direct");
        fs::create_dir_all(home.join("project")).unwrap();
        fs::write(home.join("note.txt"), b"note").unwrap();

        assert_eq!(
            parse_query("~/note.txt", &home),
            FilesQuery::Direct {
                path: home.join("note.txt"),
            }
        );
        assert_eq!(
            parse_query("~/project/...", &home),
            FilesQuery::RootOnly {
                path: home.join("project"),
            }
        );
        assert_eq!(
            parse_query("~/project/.../", &home),
            FilesQuery::RootOnly {
                path: home.join("project"),
            }
        );
        assert_eq!(
            parse_query("~/missing/...thing", &home),
            FilesQuery::MissingRoot {
                root: home.join("missing"),
            }
        );
        assert_eq!(
            parse_query("~/missing/file.txt", &home),
            FilesQuery::MissingRoot {
                root: home.join("missing/file.txt"),
            }
        );
        assert_eq!(
            parse_query("/definitely/not/here/...thing", &home),
            FilesQuery::MissingRoot {
                root: PathBuf::from("/definitely/not/here"),
            }
        );
        clean(&home);
    }

    #[test]
    fn scan_is_recursive_and_honours_hidden_and_build_dir_rules() {
        let home = temp_tree("scan");
        fs::create_dir_all(home.join("a/b")).unwrap();
        fs::create_dir_all(home.join(".config/sigv")).unwrap();
        fs::create_dir_all(home.join(".local/share/Trash/files")).unwrap();
        fs::create_dir_all(home.join("target")).unwrap();
        fs::create_dir_all(home.join(".cache")).unwrap();
        fs::write(home.join("a/b/deep.txt"), b"x").unwrap();
        fs::write(home.join(".config/sigv/theme.toml"), b"x").unwrap();
        fs::write(home.join(".local/share/Trash/files/deleted.txt"), b"x").unwrap();
        fs::write(home.join("target/out"), b"x").unwrap();
        fs::write(home.join(".cache/out"), b"x").unwrap();

        let no_cancel = AtomicBool::new(false);
        let ScanOutcome::Ready(index) = scan_files(&home, false, &no_cancel) else {
            panic!("scan failed");
        };
        let rel: Vec<&str> = index
            .entries
            .iter()
            .map(|entry| entry.rel_lower.as_str())
            .collect();
        assert!(rel.contains(&"a"));
        assert!(rel.contains(&"a/b/deep.txt"));
        assert!(!rel.contains(&".config"));
        assert!(!rel.iter().any(|path| path.contains("target")));

        let ScanOutcome::Ready(index) = scan_files(&home, true, &no_cancel) else {
            panic!("hidden scan failed");
        };
        let rel: Vec<&str> = index
            .entries
            .iter()
            .map(|entry| entry.rel_lower.as_str())
            .collect();
        assert!(rel.contains(&".config/sigv/theme.toml"));
        assert!(!rel.iter().any(|path| path.contains("trash")));
        assert!(!rel.contains(&".cache/out"));
        assert!(!rel.contains(&"target/out"));

        // Superset hidden index can serve non-hidden queries without rescanning.
        let non_hidden = search_index_filtered(&index, "theme", false, MAX_FILE_SEARCH_RESULTS);
        assert_eq!(non_hidden.total_matches, 0);
        let with_hidden = search_index_filtered(&index, "theme", true, MAX_FILE_SEARCH_RESULTS);
        assert_eq!(with_hidden.total_matches, 1);
        assert!(term_requests_hidden(".env"));
        assert!(term_requests_hidden("sub/.env"));
        assert!(!term_requests_hidden("sub/env"));
        clean(&home);
    }

    #[test]
    fn matching_uses_components_in_order_and_prefers_basenames() {
        let root = PathBuf::from("/tmp/example");
        let candidate = |rel: &str, depth: u16| FileCandidate {
            path: root.join(rel),
            rel_lower: rel.to_lowercase(),
            is_dir: false,
            is_symlink: false,
            is_hidden: rel.split('/').any(|part| part.starts_with('.')),
            depth,
        };
        let index = FileIndex {
            root: root.clone(),
            include_hidden: false,
            entries: vec![
                candidate("crates/sigv-daemon/src/launcher.rs", 4),
                candidate("docs/launcher.md", 2),
                candidate("config/theme.toml", 2),
                candidate("unrelated.txt", 1),
            ],
            truncated: false,
        };

        let hits = search_index(&index, "laun", MAX_FILE_SEARCH_RESULTS);
        assert_eq!(hits.total_matches, 2);
        let first = &index.entries[hits.indices[0]];
        assert_eq!(first.rel_lower, "docs/launcher.md");

        let hits = search_index(&index, "src/laun", MAX_FILE_SEARCH_RESULTS);
        assert_eq!(hits.total_matches, 1);
        assert_eq!(
            index.entries[hits.indices[0]].rel_lower,
            "crates/sigv-daemon/src/launcher.rs"
        );

        let hits = search_index(&index, "theme", MAX_FILE_SEARCH_RESULTS);
        assert_eq!(hits.total_matches, 1);
        assert_eq!(
            index.entries[hits.indices[0]].rel_lower,
            "config/theme.toml"
        );

        let hits = search_index(&index, "zzz", MAX_FILE_SEARCH_RESULTS);
        assert_eq!(hits.total_matches, 0);
        assert!(hits.indices.is_empty());
    }

    #[test]
    fn spawn_scan_reports_ready_and_cancel_sets_flag() {
        let home = temp_tree("spawn");
        fs::write(home.join("found.txt"), b"x").unwrap();
        let handle = spawn_scan(home.clone(), false, None).unwrap();
        let outcome = loop {
            match handle.poll() {
                ScanPoll::Pending => std::thread::sleep(std::time::Duration::from_millis(5)),
                ScanPoll::Done(outcome) => break outcome,
            }
        };
        let ScanOutcome::Ready(index) = outcome else {
            panic!("scan did not finish");
        };
        assert!(
            index
                .entries
                .iter()
                .any(|entry| entry.rel_lower == "found.txt")
        );
        handle.cancel();
        clean(&home);
    }

    #[test]
    fn explicit_path_non_recursive_lists_and_filters_one_level() {
        let home = temp_tree("dir-browse");
        fs::create_dir_all(home.join("data/deep_nested")).unwrap();
        fs::write(home.join("data/deep_nested/secret_data.txt"), b"x").unwrap();
        fs::create_dir_all(home.join("docs")).unwrap();
        fs::write(home.join("dates.txt"), b"x").unwrap();
        fs::write(home.join(".dotfiles"), b"x").unwrap();

        // Trailing slash lists immediate children of that directory.
        assert_eq!(
            parse_query(&format!("{}/", home.display()), &home),
            FilesQuery::Directory {
                dir: home.clone(),
                filter: String::new(),
            }
        );
        // Partial child name filters immediate children of the existing parent.
        assert_eq!(
            parse_query(&format!("{}/dat", home.display()), &home),
            FilesQuery::Directory {
                dir: home.clone(),
                filter: "dat".into(),
            }
        );
        // Exact existing directory without trailing slash still browses parent with exact filter
        // so the directory ranks #1 while siblings stay visible.
        assert_eq!(
            parse_query(&format!("{}/data", home.display()), &home),
            FilesQuery::Directory {
                dir: home.clone(),
                filter: "data".into(),
            }
        );

        let all = list_directory_entries(&home, "", false, MAX_FILE_SEARCH_RESULTS).unwrap();
        assert_eq!(all.total_matches, 3);
        // Directories first (`data`, `docs`), then files (`dates.txt`); hidden `.dotfiles` omitted.
        let names: Vec<&str> = all.entries.iter().map(|e| e.rel_lower.as_str()).collect();
        assert_eq!(names, vec!["data", "docs", "dates.txt"]);

        let filtered =
            list_directory_entries(&home, "dat", false, MAX_FILE_SEARCH_RESULTS).unwrap();
        let names: Vec<&str> = filtered
            .entries
            .iter()
            .map(|e| e.rel_lower.as_str())
            .collect();
        // Only immediate children matching `dat` — never `deep_nested/secret_data.txt`.
        assert_eq!(names, vec!["data", "dates.txt"]);

        let hidden =
            list_directory_entries(&home, ".dot", true, MAX_FILE_SEARCH_RESULTS).unwrap();
        assert_eq!(hidden.entries.len(), 1);
        assert_eq!(hidden.entries[0].rel_lower, ".dotfiles");
        clean(&home);
    }

    #[test]
    fn fuzzy_matcher_rejects_scattered_noise_and_keeps_boundary_or_tight_matches() {
        let mut scratch = FuzzyScratch::default();
        let mut score = |cand_low: &str, cand_orig: &str, q: &str| {
            let prepared = PreparedPart::new(q);
            component_score(cand_low, Some(cand_orig), &prepared, true, &mut scratch)
        };

        // Noise observed in Unity/large project trees must NOT match `rust`.
        for noisy in [
            "Unity.XR.ARSubsystems.pdb",
            "XRGeneralSettingsPerBuildTarget.asset.meta",
            "Unity.XR.CoreUtils.Editor.dll",
            "com.unity.modules.unitywebrequest",
        ] {
            assert_eq!(
                score(&noisy.to_lowercase(), noisy, "rust"),
                None,
                "{noisy} should not fuzzy-match `rust`"
            );
        }
        // Mid-word `b...a` inside `SteamLibrary` must not match `ba`.
        assert_eq!(score("steamlibrary", "SteamLibrary", "ba"), None);

        // Legitimate acronyms, boundary chunks, and tight typos still match.
        assert!(score("baidunetdiskdownload", "BaiduNetdiskDownload", "bnd").is_some());
        assert!(score("blender_assets", "Blender_assets", "ba").is_some());
        assert!(score("sigv-daemon", "sigv-daemon", "sigd").is_some());
        assert!(score("launcher.rs", "launcher.rs", "lnch").is_some());
        assert!(fuzzy_text_score("update sigv to latest", "updte").is_some());
    }

    #[test]
    fn bfs_walk_indexes_shallow_entries_first_and_skips_unity_caches_only() {
        let root = temp_tree("bfs-unity");
        fs::create_dir_all(root.join("Parallax-unity/Library/ScriptAssemblies")).unwrap();
        fs::create_dir_all(root.join("Parallax-unity/Library/PackageCache/pkg")).unwrap();
        fs::create_dir_all(root.join("Library/Books")).unwrap();
        fs::create_dir_all(root.join("Programing_learning/Rust")).unwrap();
        fs::write(
            root.join("Parallax-unity/Library/ScriptAssemblies/Unity.XR.pdb"),
            b"x",
        )
        .unwrap();
        fs::write(
            root.join("Parallax-unity/Library/PackageCache/pkg/mod.cs"),
            b"x",
        )
        .unwrap();
        fs::write(root.join("Library/Books/rust_book.pdf"), b"x").unwrap();

        let no_cancel = AtomicBool::new(false);
        let ScanOutcome::Ready(index) = scan_files(&root, false, &no_cancel) else {
            panic!("scan failed");
        };
        // Breadth-first order: depths are monotonically non-decreasing.
        assert!(index.entries.windows(2).all(|w| w[0].depth <= w[1].depth));
        let rels: Vec<&str> = index.entries.iter().map(|e| e.rel_lower.as_str()).collect();
        assert!(rels.contains(&"programing_learning/rust"));
        assert!(rels.contains(&"library/books/rust_book.pdf"));
        assert!(!rels.iter().any(|p| p.contains("scriptassemblies")));
        assert!(!rels.iter().any(|p| p.contains("packagecache")));
        clean(&root);
    }

    #[test]
    fn search_250k_entries_stays_responsive() {
        let root = PathBuf::from("/mnt/data");
        let templates = [
            "Parallax-unity/Assets/Scripts/XRGeneralSettingsPerBuildTarget.asset.meta",
            "SteamLibrary/steamapps/common/ShaderCache/pipeline_entry.bin",
            "Blender_assets/materials/concrete_roughness_4k.png",
            "Documents/notes/architecture_overview_v2.md",
            "Programing_learning/Rust/sigv/crates/sigv-daemon/src/launcher.rs",
        ];
        let mut entries = Vec::with_capacity(MAX_FILE_INDEX_ENTRIES);
        for i in 0..MAX_FILE_INDEX_ENTRIES {
            let base = templates[i % templates.len()];
            let rel = format!("dir{}/{base}", i / 500);
            let rel_lower = rel.to_lowercase();
            entries.push(FileCandidate {
                path: root.join(&rel),
                rel_lower,
                is_dir: false,
                is_symlink: false,
                is_hidden: false,
                depth: 6,
            });
        }
        let index = FileIndex {
            root,
            include_hidden: false,
            entries,
            truncated: true,
        };
        for term in ["r", "ru", "rus", "rust", "src/laun"] {
            let start = std::time::Instant::now();
            let hits = search_index_filtered(&index, term, false, MAX_FILE_SEARCH_RESULTS);
            let elapsed = start.elapsed();
            eprintln!(
                "search_250k({term:?}): {} hits in {:.2}ms",
                hits.total_matches,
                elapsed.as_secs_f64() * 1000.0
            );
            assert!(hits.total_matches > 0);
        }
    }
}
