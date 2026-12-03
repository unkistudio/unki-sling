//! Git revision listing and extraction for rollback deployments.

use std::path::Path;

use tempfile::TempDir;

use crate::config::models::{Project, Revision};
use crate::error::{Error, Result};

/// True when the project path is a git working tree.
pub fn is_git_repo(root: &Path) -> bool {
    root.join(".git").exists()
}

/// List recent revisions, newest first.
pub fn list_revisions(project: &Project, limit: usize) -> Result<Vec<Revision>> {
    let root = project.root();
    if !is_git_repo(&root) {
        return Err(Error::Source(format!(
            "{} is not a git repository",
            root.display()
        )));
    }
    let limit = limit.clamp(1, 500);
    let output = crate::process::command("git")
        .arg("-C")
        .arg(&root)
        .args([
            "log",
            "--format=%H%x09%h%x09%cI%x09%s",
            "-n",
            &limit.to_string(),
            "--",
        ])
        .output()
        .map_err(|e| Error::Source(format!("could not run git: {e}")))?;
    if !output.status.success() {
        return Err(Error::Source(format!(
            "git log failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let mut revisions = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.splitn(4, '\t');
        let (Some(sha), Some(short), Some(date), Some(subject)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        revisions.push(Revision {
            sha: sha.to_owned(),
            short: short.to_owned(),
            date: date.to_owned(),
            subject: subject.to_owned(),
        });
    }
    Ok(revisions)
}

/// Extract `git archive <sha>` into a temporary directory.
///
/// The working tree is never touched.
pub fn materialize_revision(project: &Project, sha: &str) -> Result<TempDir> {
    let root = project.root();
    if !is_git_repo(&root) {
        return Err(Error::Source(format!(
            "{} is not a git repository",
            root.display()
        )));
    }
    validate_sha(sha)?;

    let dir = tempfile::Builder::new()
        .prefix("unki-sling-rev-")
        .tempdir()
        .map_err(|e| Error::io(std::env::temp_dir(), e))?;
    let archive_path = dir.path().join("revision.tar");
    let output = crate::process::command("git")
        .arg("-C")
        .arg(&root)
        .args(["archive", "--format=tar", "--output"])
        .arg(&archive_path)
        .arg(sha)
        .output()
        .map_err(|e| Error::Source(format!("could not run git: {e}")))?;
    if !output.status.success() {
        return Err(Error::Source(format!(
            "git archive {sha} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    extract_archive(&archive_path, dir.path())?;
    let _ = std::fs::remove_file(&archive_path);
    Ok(dir)
}

fn extract_archive(archive_path: &Path, destination: &Path) -> Result<()> {
    let file = std::fs::File::open(archive_path).map_err(|e| Error::io(archive_path, e))?;
    let mut archive = tar::Archive::new(file);
    let entries = archive
        .entries()
        .map_err(|e| Error::Deploy(format!("could not read revision archive: {e}")))?;
    for entry in entries {
        let mut entry =
            entry.map_err(|e| Error::Deploy(format!("invalid revision archive entry: {e}")))?;
        entry
            .unpack_in(destination)
            .map_err(|e| Error::Deploy(format!("could not extract revision: {e}")))?;
    }
    Ok(())
}

fn validate_sha(sha: &str) -> Result<()> {
    let valid = sha.len() >= 4 && sha.len() <= 40 && sha.chars().all(|c| c.is_ascii_hexdigit());
    if !valid {
        return Err(Error::InvalidInput(format!(
            "revision {sha:?} is not a git object id"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repo() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let output = crate::process::command("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "user.name", "Test"]);
        fs::write(root.join("app.txt"), b"one").unwrap();
        run(&["add", "app.txt"]);
        run(&["commit", "-q", "-m", "first"]);
        let project = Project::new("p", root.to_string_lossy());
        (dir, project)
    }

    #[test]
    fn lists_and_extracts_revisions() {
        let (_dir, project) = repo();
        let revisions = list_revisions(&project, 10).unwrap();
        assert_eq!(revisions.len(), 1);
        assert_eq!(revisions[0].subject, "first");

        let extracted = materialize_revision(&project, &revisions[0].sha).unwrap();
        assert_eq!(fs::read(extracted.path().join("app.txt")).unwrap(), b"one");
    }

    #[test]
    fn rejects_non_hex_revisions() {
        let (_dir, project) = repo();
        assert!(materialize_revision(&project, "../etc").is_err());
        assert!(materialize_revision(&project, "HEAD").is_err());
    }
}
