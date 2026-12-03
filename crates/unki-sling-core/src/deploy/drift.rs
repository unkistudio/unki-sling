//! Drift detection: compare remote hashes with the stored manifest.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::config::models::ManifestEntry;
use crate::deploy::paths::{join_remote, validate_remote_rel, validate_remote_root};
use crate::deploy::plan::{DeployPlan, PlannedChange};
use crate::error::{Error, Result};
use crate::ssh::{SshClient, shell_quote};

/// One file whose remote content differs from the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftItem {
    pub path: String,
    pub expected: Option<String>,
    pub actual: Option<String>,
}

/// Result of a verify run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftReport {
    pub ok: bool,
    pub checked: usize,
    pub missing: Vec<String>,
    pub modified: Vec<DriftItem>,
}

impl DriftReport {
    pub fn summary(&self) -> String {
        if self.ok {
            format!("{} files verified, no drift", self.checked)
        } else {
            format!(
                "{} checked, {} missing, {} modified",
                self.checked,
                self.missing.len(),
                self.modified.len()
            )
        }
    }
}

/// Outcome of the pre-apply guard.
#[derive(Debug, Clone, Default)]
pub struct GuardOutcome {
    pub drifted: Vec<DriftItem>,
    pub warnings: Vec<String>,
}

/// Hash a set of files under a remote directory in one SSH command.
pub async fn hash_remote(
    client: &SshClient,
    remote_root: &str,
    paths: &[String],
    cancel: &CancellationToken,
) -> Result<HashMap<String, String>> {
    validate_remote_root(remote_root)?;
    if paths.is_empty() {
        return Ok(HashMap::new());
    }
    let mut input = Vec::new();
    for path in paths {
        validate_remote_rel(path)?;
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }

    let command = format!(
        "cd {} && xargs -0 sh -c 'for f do [ -f \"$f\" ] && sha256sum -- \"$f\" || true; done' sh",
        shell_quote(remote_root)
    );
    let output = client.exec_with_stdin(&command, &input, cancel).await?;
    if output.status != 0 {
        return Err(Error::RemoteCommand {
            command,
            status: output.status,
            stdout: output.stdout,
            stderr: output.stderr,
        });
    }

    let mut hashes = HashMap::new();
    for line in output.stdout.lines() {
        if let Some((hash, path)) = parse_sha256sum(line) {
            hashes.insert(path, hash);
        }
    }
    Ok(hashes)
}

fn parse_sha256sum(line: &str) -> Option<(String, String)> {
    if line.len() < 66 {
        return None;
    }
    let (hash, rest) = line.split_at(64);
    if !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let path = rest
        .strip_prefix("  ")
        .or_else(|| rest.strip_prefix(" *"))?;
    Some((hash.to_ascii_lowercase(), path.to_owned()))
}

/// Compare every manifest entry with the server.
pub async fn verify(
    client: &SshClient,
    remote_root: &str,
    manifest: &[ManifestEntry],
    cancel: &CancellationToken,
) -> Result<DriftReport> {
    if manifest.is_empty() {
        return Ok(DriftReport {
            ok: true,
            checked: 0,
            missing: Vec::new(),
            modified: Vec::new(),
        });
    }

    let exists = client
        .exec(&format!("test -d {}", shell_quote(remote_root)), cancel)
        .await?;
    if exists.status != 0 {
        return Ok(DriftReport {
            ok: false,
            checked: manifest.len(),
            missing: manifest.iter().map(|entry| entry.path.clone()).collect(),
            modified: Vec::new(),
        });
    }

    let paths: Vec<String> = manifest.iter().map(|entry| entry.path.clone()).collect();
    let remote = hash_remote(client, remote_root, &paths, cancel).await?;

    let mut report = DriftReport {
        checked: manifest.len(),
        ..DriftReport::default()
    };
    for entry in manifest {
        match remote.get(&entry.path) {
            None => report.missing.push(entry.path.clone()),
            Some(hash) if hash != &entry.sha256 => report.modified.push(DriftItem {
                path: entry.path.clone(),
                expected: Some(entry.sha256.clone()),
                actual: Some(hash.clone()),
            }),
            Some(_) => {}
        }
    }
    report.ok = report.missing.is_empty() && report.modified.is_empty();
    Ok(report)
}

/// Refuse to overwrite a changed file unless the run is forced.
pub async fn check_drift(
    client: &SshClient,
    remote_root: &str,
    plan: &DeployPlan,
    manifest: &[ManifestEntry],
    force: bool,
    cancel: &CancellationToken,
) -> Result<GuardOutcome> {
    let mut outcome = GuardOutcome::default();
    if plan.added.is_empty() && plan.changed.is_empty() {
        return Ok(outcome);
    }

    let exists = client
        .exec(&format!("test -d {}", shell_quote(remote_root)), cancel)
        .await?;
    if exists.status != 0 {
        return Ok(outcome);
    }

    let previous: HashMap<&str, &ManifestEntry> = manifest
        .iter()
        .map(|entry| (entry.path.as_str(), entry))
        .collect();

    let mut candidates: Vec<String> = plan
        .changed
        .iter()
        .map(|change| change.rel_path.clone())
        .collect();
    let mut added: Vec<&PlannedChange> = Vec::new();
    for change in &plan.added {
        candidates.push(change.rel_path.clone());
        added.push(change);
    }

    let remote = hash_remote(client, remote_root, &candidates, cancel).await?;

    for change in &plan.changed {
        let Some(entry) = previous.get(change.rel_path.as_str()) else {
            continue;
        };
        if let Some(actual) = remote.get(&change.rel_path)
            && actual != &entry.sha256
        {
            outcome.drifted.push(DriftItem {
                path: change.rel_path.clone(),
                expected: Some(entry.sha256.clone()),
                actual: Some(actual.clone()),
            });
        }
    }

    for change in added {
        if remote.contains_key(&change.rel_path) {
            outcome.warnings.push(format!(
                "{} already exists on the server and is not in the manifest; it will be overwritten",
                change.rel_path
            ));
        }
    }

    if !outcome.drifted.is_empty() && !force {
        let sample = outcome
            .drifted
            .iter()
            .take(5)
            .map(|item| item.path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Error::Drift(format!(
            "{} file(s) changed on the server since the last deploy ({}); review them before deploying again",
            outcome.drifted.len(),
            sample
        )));
    }

    Ok(outcome)
}

/// Convenience for callers that already have a root and relative path.
pub fn remote_file(remote_root: &str, relative: &str) -> Result<String> {
    join_remote(remote_root, relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sha256sum_output() {
        let line = format!("{}  dir/a b.php", "a".repeat(64));
        let (hash, path) = parse_sha256sum(&line).unwrap();
        assert_eq!(hash, "a".repeat(64));
        assert_eq!(path, "dir/a b.php");

        let binary = format!("{} *file", "b".repeat(64));
        assert_eq!(parse_sha256sum(&binary).unwrap().1, "file");
        assert!(parse_sha256sum("not a hash").is_none());
    }

    #[test]
    fn report_summary_is_readable() {
        let report = DriftReport {
            ok: false,
            checked: 3,
            missing: vec!["a".into()],
            modified: vec![],
        };
        assert!(report.summary().contains("1 missing"));
    }
}
