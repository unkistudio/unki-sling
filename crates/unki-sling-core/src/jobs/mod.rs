//! In-memory job bookkeeping.
//!
//! Guarantees at most one active run per target and lets the app cancel a run
//! by id. Queueing policy lives above this layer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio_util::sync::CancellationToken;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Default)]
pub struct JobManager {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    active: HashMap<String, Job>,
    target_index: HashMap<String, String>,
}

#[derive(Debug)]
struct Job {
    target_id: String,
    token: CancellationToken,
}

impl JobManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a run. Fails when the target already has an active run.
    pub fn register(&self, run_id: &str, target_id: &str, token: CancellationToken) -> Result<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| Error::Other("job registry lock poisoned".into()))?;
        if let Some(existing) = guard.target_index.get(target_id) {
            return Err(Error::InvalidInput(format!(
                "target already has an active run ({existing})"
            )));
        }
        guard
            .target_index
            .insert(target_id.to_owned(), run_id.to_owned());
        guard.active.insert(
            run_id.to_owned(),
            Job {
                target_id: target_id.to_owned(),
                token,
            },
        );
        Ok(())
    }

    /// Remove a finished run from the registry.
    pub fn finish(&self, run_id: &str) {
        if let Ok(mut guard) = self.inner.lock()
            && let Some(job) = guard.active.remove(run_id)
        {
            guard.target_index.remove(&job.target_id);
        }
    }

    /// Request cancellation of a run. Returns false when it is not active.
    pub fn cancel(&self, run_id: &str) -> bool {
        match self.inner.lock() {
            Ok(guard) => match guard.active.get(run_id) {
                Some(job) => {
                    job.token.cancel();
                    true
                }
                None => false,
            },
            Err(_) => false,
        }
    }

    /// Cancel whichever run currently owns a target.
    pub fn cancel_target(&self, target_id: &str) -> bool {
        if let Ok(guard) = self.inner.lock()
            && let Some(run_id) = guard.target_index.get(target_id)
            && let Some(job) = guard.active.get(run_id)
        {
            job.token.cancel();
            return true;
        }
        false
    }

    pub fn is_target_busy(&self, target_id: &str) -> bool {
        self.inner
            .lock()
            .map(|guard| guard.target_index.contains_key(target_id))
            .unwrap_or(false)
    }

    pub fn active_run(&self, target_id: &str) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.target_index.get(target_id).cloned())
    }

    pub fn is_running(&self, run_id: &str) -> bool {
        self.inner
            .lock()
            .map(|guard| guard.active.contains_key(run_id))
            .unwrap_or(false)
    }

    pub fn active_runs(&self) -> Vec<(String, String)> {
        self.inner
            .lock()
            .map(|guard| {
                guard
                    .active
                    .iter()
                    .map(|(run, job)| (run.clone(), job.target_id.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_run_per_target() {
        let jobs = JobManager::new();
        let token = CancellationToken::new();
        jobs.register("run-1", "target-a", token).unwrap();
        assert!(jobs.is_target_busy("target-a"));
        assert!(
            jobs.register("run-2", "target-a", CancellationToken::new())
                .is_err()
        );
        jobs.register("run-3", "target-b", CancellationToken::new())
            .unwrap();
        jobs.finish("run-1");
        assert!(!jobs.is_target_busy("target-a"));
        assert!(
            jobs.register("run-4", "target-a", CancellationToken::new())
                .is_ok()
        );
    }

    #[test]
    fn cancellation_flips_the_token() {
        let jobs = JobManager::new();
        let token = CancellationToken::new();
        jobs.register("run-1", "target-a", token.clone()).unwrap();
        assert!(jobs.cancel("run-1"));
        assert!(token.is_cancelled());
        assert!(!jobs.cancel("missing"));
    }
}
