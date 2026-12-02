//! Diff staged files against the stored manifest.

use serde::{Deserialize, Serialize};

use crate::config::models::ManifestEntry;
use crate::deploy::stage::StagedTree;

/// A file that will be uploaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedChange {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    pub executable: bool,
}

/// Preview of a deploy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeployPlan {
    pub added: Vec<PlannedChange>,
    pub changed: Vec<PlannedChange>,
    pub deleted: Vec<String>,
    pub unchanged: usize,
    pub total_bytes: u64,
    pub warnings: Vec<String>,
}

impl DeployPlan {
    /// Compare a staged tree with the manifest rows for the target.
    pub fn from_staged(staged: &StagedTree, manifest: &[ManifestEntry]) -> Self {
        let previous: std::collections::HashMap<&str, &ManifestEntry> = manifest
            .iter()
            .map(|entry| (entry.path.as_str(), entry))
            .collect();

        let mut plan = DeployPlan::default();
        let mut current = std::collections::HashSet::new();

        for file in staged.files() {
            current.insert(file.rel_path.as_str());
            let change = PlannedChange {
                rel_path: file.rel_path.clone(),
                sha256: file.sha256.clone(),
                size: file.size,
                executable: file.executable,
            };
            match previous.get(file.rel_path.as_str()) {
                None => plan.added.push(change),
                Some(entry)
                    if entry.sha256 != file.sha256 || entry.executable != file.executable =>
                {
                    plan.changed.push(change);
                }
                Some(_) => plan.unchanged += 1,
            }
        }

        for entry in manifest {
            if !current.contains(entry.path.as_str()) {
                plan.deleted.push(entry.path.clone());
            }
        }

        plan.added.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        plan.changed.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        plan.deleted.sort();
        plan.total_bytes = plan
            .added
            .iter()
            .chain(plan.changed.iter())
            .map(|change| change.size)
            .sum();
        plan
    }

    /// Files to upload, in stable order.
    pub fn uploads(&self) -> Vec<&PlannedChange> {
        self.added.iter().chain(self.changed.iter()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.deleted.is_empty()
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        (self.added.len(), self.changed.len(), self.deleted.len())
    }

    /// Short human-readable summary.
    pub fn summary(&self) -> String {
        format!(
            "{} added, {} changed, {} deleted, {:.1} KiB",
            self.added.len(),
            self.changed.len(),
            self.deleted.len(),
            self.total_bytes as f64 / 1024.0
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::models::NewlinePolicy;
    use crate::deploy::stage::stage;
    use crate::source::SourceFile;
    use std::fs;

    fn stage_tree(dir: &std::path::Path, files: &[(&str, &[u8])]) -> StagedTree {
        let sources: Vec<SourceFile> = files
            .iter()
            .map(|(name, contents)| {
                let path = dir.join(name);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(&path, contents).unwrap();
                SourceFile {
                    rel_path: (*name).into(),
                    abs_path: path,
                    size: contents.len() as u64,
                    executable: false,
                }
            })
            .collect();
        stage(&sources, NewlinePolicy::Preserve).unwrap()
    }

    fn manifest(entries: &[(&str, &str)]) -> Vec<ManifestEntry> {
        entries
            .iter()
            .map(|(path, sha)| ManifestEntry {
                target_id: "t".into(),
                path: (*path).into(),
                sha256: (*sha).into(),
                size: 0,
                executable: false,
                deployed_at: "2026-01-01T00:00:00Z".into(),
            })
            .collect()
    }

    #[test]
    fn classifies_added_changed_deleted() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("old-local"), b"x").unwrap();
        let tree = stage_tree(dir.path(), &[("keep.txt", b"same"), ("new.txt", b"new")]);
        let keep_sha = tree.file("keep.txt").unwrap().sha256.clone();

        let previous = manifest(&[("keep.txt", &keep_sha), ("gone.txt", "abc")]);
        let plan = DeployPlan::from_staged(&tree, &previous);
        assert_eq!(plan.added.len(), 1);
        assert_eq!(plan.added[0].rel_path, "new.txt");
        assert!(plan.changed.is_empty());
        assert_eq!(plan.deleted, vec!["gone.txt"]);
        assert_eq!(plan.unchanged, 1);
        assert_eq!(plan.total_bytes, 3);
    }

    #[test]
    fn executable_change_is_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let tree = stage_tree(dir.path(), &[("run.sh", b"#!/bin/sh\n")]);
        let sha = tree.files()[0].sha256.clone();
        let previous = vec![ManifestEntry {
            target_id: "t".into(),
            path: "run.sh".into(),
            sha256: sha,
            size: 10,
            executable: true,
            deployed_at: "2026-01-01T00:00:00Z".into(),
        }];
        let plan = DeployPlan::from_staged(&tree, &previous);
        assert_eq!(plan.changed.len(), 1);
    }
}
