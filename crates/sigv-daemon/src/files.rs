//! On-demand Files-mode search primitives.
//!
//! A `Files` session builds a path-only, in-memory index once and drops it when the
//! launcher closes or leaves Files mode. Nothing here is written to disk and nothing
//! runs while the launcher is idle.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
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

/// Path suffixes (relative to the scan root) that are build caches rather than user data.
const SKIP_REL_SUFFIXES: &[&str] = &[".cargo/registry", ".npm/_cacache", ".local/share/Trash"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesQuery {
    Empty,
    /// The query is an existing file or directory typed as a complete path.
    Direct {
        path: PathBuf,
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
    /// `/some/missing/...term` — report a missing explicit root instead of falling back home.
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
            if term.is_empty() {
                return FilesQuery::RootOnly { path: root };
            }
            return FilesQuery::Recursive {
                root,
                term: term.to_string(),
            };
        }
    }

    if is_explicit_path(query) {
        let path = expand_explicit_path(query, home);
        if path.exists() {
            return FilesQuery::Direct { path };
        }
        // Do not fall back to a Home scan while the user is still typing an
        // absolute/`~/` path: a transient nonexistent prefix would otherwise start
        // an expensive scan and yield confusing results.
        return FilesQuery::MissingRoot { root: path };
    }

    FilesQuery::Recursive {
        root: home.to_path_buf(),
        term: query.to_string(),
    }
}

pub fn is_explicit_path(value: &str) -> bool {
    value == "~" || value.starts_with("~/") || value.starts_with('/')
}

fn expand_explicit_path(value: &str, home: &Path) -> PathBuf {
    if value == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = value.strip_prefix("~/") {
        // No cwd semantics: `~` is always anchored to the caller's Home.
        return home.join(rest.trim_start_matches('/'));
    }
    PathBuf::from(value)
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
    let mut stack: Vec<(PathBuf, String, u16)> = vec![(root.to_path_buf(), String::new(), 0)];

    'walk: while let Some((dir, rel_prefix, depth)) = stack.pop() {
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
            if !include_hidden && name.starts_with('.') {
                continue;
            }
            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            let is_dir = file_type.is_dir();
            let rel_lower = if rel_prefix.is_empty() {
                name.to_lowercase()
            } else {
                format!("{rel_prefix}/{}", name.to_lowercase())
            };
            if is_dir && should_skip_dir(&name, &rel_lower) {
                continue;
            }
            let path = entry.path();
            let rel_for_stack = is_dir.then(|| rel_lower.clone());
            let path_for_stack = is_dir.then(|| path.clone());
            entries.push(FileCandidate {
                path,
                rel_lower,
                is_dir,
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
                let Some(path) = path_for_stack else {
                    continue;
                };
                if fs::metadata(&path)
                    .map(|meta| meta.dev() != root_dev)
                    .unwrap_or(true)
                {
                    continue;
                }
                if let Some(rel_lower) = rel_for_stack {
                    stack.push((path, rel_lower, depth + 1));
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
pub struct FileSearchHits {
    /// Indices into the current `FileIndex.entries`, best match first.
    pub indices: Vec<usize>,
    /// Total matches before the result cap.
    pub total_matches: usize,
}

/// Fuzzy-match a Files term against an index. Every query part separated by `/` must
/// match a different path component, in order. The basename receives a ranking bonus.
pub fn search_index(index: &FileIndex, term: &str, limit: usize) -> FileSearchHits {
    let query = term.to_lowercase();
    let parts: Vec<&str> = query.split('/').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() || limit == 0 {
        return FileSearchHits {
            indices: Vec::new(),
            total_matches: 0,
        };
    }

    let mut dp: Vec<Option<i64>> = vec![None; parts.len() + 1];
    let mut heap: BinaryHeap<std::cmp::Reverse<Ranked>> = BinaryHeap::new();
    let mut total_matches = 0usize;

    for (idx, candidate) in index.entries.iter().enumerate() {
        dp.fill(None);
        dp[0] = Some(0);
        let mut components = candidate.rel_lower.split('/').peekable();
        while let Some(component) = components.next() {
            let is_basename = components.peek().is_none();
            for qi in (1..=parts.len()).rev() {
                if let Some(prev) = dp[qi - 1]
                    && let Some(part_score) = component_score(component, parts[qi - 1], is_basename)
                {
                    let score = prev + part_score;
                    dp[qi] = Some(dp[qi].map_or(score, |existing| existing.max(score)));
                }
            }
        }
        let Some(score) = dp[parts.len()] else {
            continue;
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
    FileSearchHits {
        indices: ranked.into_iter().map(|entry| entry.idx).collect(),
        total_matches,
    }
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

fn component_score(candidate: &str, query: &str, is_basename: bool) -> Option<i64> {
    let context = if is_basename { 260 } else { 0 };
    if candidate == query {
        return Some(1000 + context);
    }
    if candidate.starts_with(query) {
        return Some(700 + context);
    }
    if let Some(position) = candidate.find(query) {
        return Some(450 + context - position.min(200) as i64);
    }
    let mut candidate_chars = candidate.chars();
    for wanted in query.chars() {
        loop {
            let ch = candidate_chars.next()?;
            if ch == wanted {
                break;
            }
        }
    }
    Some(180 + context)
}

/// Fuzzy score for single-field command search. Both inputs must already be lowercase.
pub fn fuzzy_text_score(candidate_lower: &str, query_lower: &str) -> Option<i64> {
    component_score(candidate_lower, query_lower, false)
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
        fs::create_dir_all(home.join("target")).unwrap();
        fs::create_dir_all(home.join(".cache")).unwrap();
        fs::write(home.join("a/b/deep.txt"), b"x").unwrap();
        fs::write(home.join(".config/sigv/theme.toml"), b"x").unwrap();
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
        assert!(!rel.contains(&".cache/out"));
        assert!(!rel.contains(&"target/out"));
        clean(&home);
    }

    #[test]
    fn matching_uses_components_in_order_and_prefers_basenames() {
        let root = PathBuf::from("/tmp/example");
        let candidate = |rel: &str, depth: u16| FileCandidate {
            path: root.join(rel),
            rel_lower: rel.to_lowercase(),
            is_dir: false,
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
}
