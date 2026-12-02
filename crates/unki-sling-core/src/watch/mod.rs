//! Filesystem watching with debounce and coalescing.
//!
//! A single background thread owns the notify watcher and a debounce loop.
//! Bursts of events for the same target are collapsed into one trigger after
//! 500 ms of quiet.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecursiveMode, Watcher};

use crate::config::models::{Project, Target};
use crate::error::{Error, Result};
use crate::source::PathMatcher;

const DEBOUNCE: Duration = Duration::from_millis(500);
const TICK: Duration = Duration::from_millis(100);

/// Called when a debounced burst is ready.
pub trait WatchTrigger: Send + Sync {
    fn trigger(&self, target_id: &str, paths: &[PathBuf]);
}

#[derive(Debug)]
struct WatchedTarget {
    name: String,
    root: PathBuf,
    matcher: PathMatcher,
}

struct Inner {
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    targets: Mutex<HashMap<String, WatchedTarget>>,
    trigger: Arc<dyn WatchTrigger>,
    paused: AtomicBool,
}

struct Pending {
    last: Instant,
    paths: BTreeSet<PathBuf>,
}

/// Manages watchers for one or more targets.
pub struct WatchService {
    inner: Arc<Inner>,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl std::fmt::Debug for WatchService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchService")
            .field("watching", &self.watching())
            .field("paused", &self.is_paused())
            .finish()
    }
}

impl WatchService {
    pub fn new(trigger: Arc<dyn WatchTrigger>) -> Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let watcher = notify::recommended_watcher(move |result| {
            let _ = sender.send(result);
        })
        .map_err(|error| Error::Watch(format!("could not create filesystem watcher: {error}")))?;

        let inner = Arc::new(Inner {
            watcher: Mutex::new(Some(watcher)),
            targets: Mutex::new(HashMap::new()),
            trigger,
            paused: AtomicBool::new(false),
        });

        let loop_inner = Arc::clone(&inner);
        let handle = thread::Builder::new()
            .name("unki-sling-watch".into())
            .spawn(move || debounce_loop(loop_inner, receiver))
            .map_err(|error| Error::Watch(format!("could not start watch thread: {error}")))?;

        Ok(Self {
            inner,
            thread: Mutex::new(Some(handle)),
        })
    }

    /// Start (or refresh) watching a target's project root.
    pub fn enable(&self, target: &Target, project: &Project) -> Result<()> {
        let root = std::fs::canonicalize(project.root())
            .map_err(|error| Error::io(project.root(), error))?;
        let root = strip_unc(&root);
        if !root.is_dir() {
            return Err(Error::Watch(format!(
                "project path is not a directory: {}",
                root.display()
            )));
        }
        let matcher = PathMatcher::new(&project.include, &project.exclude)?;

        let previous = {
            let targets = self
                .inner
                .targets
                .lock()
                .map_err(|_| Error::Watch("watch registry lock poisoned".into()))?;
            targets.get(&target.id).map(|watched| watched.root.clone())
        };

        if previous.as_ref() == Some(&root) {
            let mut targets = self
                .inner
                .targets
                .lock()
                .map_err(|_| Error::Watch("watch registry lock poisoned".into()))?;
            targets.insert(
                target.id.clone(),
                WatchedTarget {
                    name: project.name.clone(),
                    root,
                    matcher,
                },
            );
            return Ok(());
        }

        if let Some(old) = previous {
            self.unwatch_if_unused(&old, &target.id)?;
        }

        {
            let mut watcher = self
                .inner
                .watcher
                .lock()
                .map_err(|_| Error::Watch("watcher lock poisoned".into()))?;
            let watcher = watcher
                .as_mut()
                .ok_or_else(|| Error::Watch("watcher is shut down".into()))?;
            watcher
                .watch(&root, RecursiveMode::Recursive)
                .map_err(|error| {
                    Error::Watch(format!("could not watch {}: {error}", root.display()))
                })?;
        }

        let mut targets = self
            .inner
            .targets
            .lock()
            .map_err(|_| Error::Watch("watch registry lock poisoned".into()))?;
        targets.insert(
            target.id.clone(),
            WatchedTarget {
                name: project.name.clone(),
                root,
                matcher,
            },
        );
        Ok(())
    }

    /// Stop watching a target.
    pub fn disable(&self, target_id: &str) -> Result<()> {
        let root = {
            let mut targets = self
                .inner
                .targets
                .lock()
                .map_err(|_| Error::Watch("watch registry lock poisoned".into()))?;
            targets.remove(target_id).map(|watched| watched.root)
        };
        if let Some(root) = root {
            self.unwatch_if_unused(&root, target_id)?;
        }
        Ok(())
    }

    pub fn disable_all(&self) {
        let roots: Vec<PathBuf> = self
            .inner
            .targets
            .lock()
            .map(|mut targets| targets.drain().map(|(_, watched)| watched.root).collect())
            .unwrap_or_default();
        if let Ok(mut watcher) = self.inner.watcher.lock()
            && let Some(watcher) = watcher.as_mut()
        {
            for root in roots {
                let _ = watcher.unwatch(&root);
            }
        }
    }

    fn unwatch_if_unused(&self, root: &Path, excluding: &str) -> Result<()> {
        let still_used = self
            .inner
            .targets
            .lock()
            .map(|targets| {
                targets
                    .iter()
                    .any(|(id, watched)| id != excluding && watched.root == root)
            })
            .unwrap_or(false);
        if still_used {
            return Ok(());
        }
        let mut watcher = self
            .inner
            .watcher
            .lock()
            .map_err(|_| Error::Watch("watcher lock poisoned".into()))?;
        if let Some(watcher) = watcher.as_mut() {
            let _ = watcher.unwatch(root);
        }
        Ok(())
    }

    pub fn is_watching(&self, target_id: &str) -> bool {
        self.inner
            .targets
            .lock()
            .map(|targets| targets.contains_key(target_id))
            .unwrap_or(false)
    }

    pub fn watching(&self) -> Vec<(String, String)> {
        self.inner
            .targets
            .lock()
            .map(|targets| {
                targets
                    .iter()
                    .map(|(id, watched)| (id.clone(), watched.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn set_paused(&self, paused: bool) {
        self.inner.paused.store(paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.inner.paused.load(Ordering::SeqCst)
    }

    pub fn toggle_paused(&self) -> bool {
        let next = !self.is_paused();
        self.set_paused(next);
        next
    }

    /// Stop the watcher thread. Called on app quit.
    pub fn shutdown(&self) {
        if let Ok(mut watcher) = self.inner.watcher.lock() {
            watcher.take();
        }
        if let Ok(mut handle) = self.thread.lock()
            && let Some(handle) = handle.take()
        {
            let _ = handle.join();
        }
    }
}

impl Drop for WatchService {
    fn drop(&mut self) {
        if let Ok(mut watcher) = self.inner.watcher.lock() {
            watcher.take();
        }
    }
}

fn debounce_loop(inner: Arc<Inner>, receiver: mpsc::Receiver<notify::Result<Event>>) {
    let mut pending: HashMap<String, Pending> = HashMap::new();
    loop {
        match receiver.recv_timeout(TICK) {
            Ok(Ok(event)) => {
                if !inner.paused.load(Ordering::SeqCst) {
                    record_event(&inner, &mut pending, event);
                }
            }
            Ok(Err(_)) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let paused = inner.paused.load(Ordering::SeqCst);
        let now = Instant::now();
        let ready: Vec<(String, Vec<PathBuf>)> = pending
            .iter()
            .filter(|(_, entry)| now.duration_since(entry.last) >= DEBOUNCE)
            .map(|(id, entry)| (id.clone(), entry.paths.iter().cloned().collect()))
            .collect();

        for (target_id, paths) in ready {
            if paused {
                continue;
            }
            pending.remove(&target_id);
            let still_watched = inner
                .targets
                .lock()
                .map(|targets| targets.contains_key(&target_id))
                .unwrap_or(false);
            if still_watched {
                inner.trigger.trigger(&target_id, &paths);
            }
        }
    }
}

fn record_event(inner: &Inner, pending: &mut HashMap<String, Pending>, event: Event) {
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    let targets = match inner.targets.lock() {
        Ok(targets) => targets,
        Err(_) => return,
    };
    let now = Instant::now();

    for (target_id, watched) in targets.iter() {
        for raw_path in &event.paths {
            let path = strip_unc(raw_path);
            let Ok(relative) = path.strip_prefix(&watched.root) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            if relative.is_empty()
                || relative == ".git"
                || relative.starts_with(".git/")
                || relative.contains("/.git/")
            {
                continue;
            }
            if !watched.matcher.allows(&relative) && !watched.matcher.may_contain(&relative) {
                continue;
            }
            let entry = pending.entry(target_id.clone()).or_insert_with(|| Pending {
                last: now,
                paths: BTreeSet::new(),
            });
            entry.last = now;
            entry.paths.insert(path);
            if entry.paths.len() > 500 {
                entry.paths = entry.paths.iter().take(500).cloned().collect();
            }
        }
    }
}

#[cfg(windows)]
fn strip_unc(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

#[cfg(not(windows))]
fn strip_unc(path: &Path) -> PathBuf {
    path.to_path_buf()
}

/// Trigger implementation used by tests and embedding applications.
pub struct NoopTrigger;

impl WatchTrigger for NoopTrigger {
    fn trigger(&self, _target_id: &str, _paths: &[PathBuf]) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::models::Project;

    #[test]
    fn strip_unc_removes_windows_prefix() {
        #[cfg(windows)]
        assert_eq!(
            strip_unc(Path::new(r"\\?\C:\work\site")).to_string_lossy(),
            r"C:\work\site"
        );
        #[cfg(not(windows))]
        assert_eq!(
            strip_unc(Path::new("/work/site")),
            PathBuf::from("/work/site")
        );
    }

    #[test]
    fn service_starts_paused_false_and_reports_watching() {
        let service = WatchService::new(Arc::new(NoopTrigger)).unwrap();
        assert!(!service.is_paused());
        assert!(service.watching().is_empty());
        service.set_paused(true);
        assert!(service.is_paused());
        assert!(!service.toggle_paused());
    }

    #[test]
    fn enabling_requires_an_existing_directory() {
        let service = WatchService::new(Arc::new(NoopTrigger)).unwrap();
        let mut project = Project::new("p", "/definitely/not/here/xyz");
        project.source_mode = crate::config::models::SourceMode::Files;
        let target = Target::new("p", "s", "t", "/srv/app");
        assert!(service.enable(&target, &project).is_err());
    }

    #[test]
    fn detects_a_saved_file_after_debounce() {
        struct SendTrigger(mpsc::Sender<String>);
        impl WatchTrigger for SendTrigger {
            fn trigger(&self, target_id: &str, _paths: &[PathBuf]) {
                let _ = self.0.send(target_id.to_owned());
            }
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), b"one").unwrap();
        let project = Project::new("p", dir.path().to_string_lossy());
        let target = Target::new("p", "s", "t", "/srv/app");

        let (sender, receiver) = mpsc::channel();
        let service = WatchService::new(Arc::new(SendTrigger(sender))).unwrap();
        service.enable(&target, &project).unwrap();

        std::fs::write(dir.path().join("a.txt"), b"two").unwrap();
        let triggered = receiver.recv_timeout(Duration::from_secs(10));
        service.shutdown();
        assert_eq!(triggered.expect("watch trigger"), target.id);
    }
}
