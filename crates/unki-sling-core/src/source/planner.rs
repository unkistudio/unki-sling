//! Build the deterministic set of files to deploy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::config::models::{Project, SourceMode};
use crate::deploy::paths::validate_remote_rel;
use crate::error::{Error, Result};
use crate::source::PathMatcher;

/// One deployable file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Repository-relative path with `/` separators.
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub size: u64,
    pub executable: bool,
}

/// Result of planning.
#[derive(Debug, Clone, Default)]
pub struct SourceSet {
    pub files: Vec<SourceFile>,
    pub mode: SourceMode,
    pub warnings: Vec<String>,
}

impl SourceSet {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Resolve `auto` against the filesystem.
pub fn effective_mode(project: &Project, root: &Path) -> SourceMode {
    match project.source_mode {
        SourceMode::Auto => {
            if root.join(".git").exists() {
                SourceMode::Git
            } else {
                SourceMode::Files
            }
        }
        other => other,
    }
}

/// Plan the files for a project using its configured local path.
pub fn plan_sources(project: &Project) -> Result<SourceSet> {
    let root = project.root();
    plan_sources_from(project, &root, None)
}

/// Plan files from an explicit root, optionally overriding the source mode.
///
/// Revision deployments extract `git archive` into a temporary directory and
/// ask for `Files` mode, because the extracted tree has no `.git`.
pub fn plan_sources_from(
    project: &Project,
    root: &Path,
    mode_override: Option<SourceMode>,
) -> Result<SourceSet> {
    if !root.exists() {
        return Err(Error::Source(format!(
            "project path does not exist: {}",
            root.display()
        )));
    }
    if !root.is_dir() {
        return Err(Error::Source(format!(
            "project path is not a directory: {}",
            root.display()
        )));
    }

    let mode = mode_override.unwrap_or_else(|| effective_mode(project, root));
    let matcher = PathMatcher::new(&project.include, &project.exclude)?;

    let mut files = match mode {
        SourceMode::Git => plan_git(project, root, &matcher)?,
        SourceMode::Files => plan_files(project, root, &matcher)?,
        SourceMode::Auto => unreachable!("auto is resolved above"),
    };

    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    Ok(SourceSet {
        files,
        mode,
        warnings: Vec::new(),
    })
}

fn plan_git(project: &Project, root: &Path, matcher: &PathMatcher) -> Result<Vec<SourceFile>> {
    if !root.join(".git").exists() {
        return Err(Error::Source(format!(
            "{} is not a git repository; switch the project to files mode",
            root.display()
        )));
    }

    let mut command = crate::process::command("git");
    command.arg("-C").arg(root).args([
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ]);
    if !project.include.is_empty() {
        command.arg("--");
        for include in &project.include {
            command.arg(include);
        }
    }

    let output = command
        .output()
        .map_err(|e| Error::Source(format!("could not run git: {e}")))?;
    if !output.status.success() {
        return Err(Error::Source(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let executable = git_executables(root)?;
    let canonical_root = std::fs::canonicalize(root).map_err(|e| Error::io(root, e))?;
    let mut files = Vec::new();
    for raw in output.stdout.split(|byte| *byte == 0) {
        if raw.is_empty() {
            continue;
        }
        let rel_path = String::from_utf8(raw.to_vec())
            .map_err(|_| Error::Source("git returned a non-UTF-8 path".into()))?;
        if !matcher.allows(&rel_path) {
            continue;
        }
        validate_remote_rel(&rel_path)?;
        let abs_path = root.join(&rel_path);
        let metadata = match std::fs::symlink_metadata(&abs_path) {
            Ok(metadata) => metadata,
            // A tracked file deleted from the working tree must be absent from
            // the plan so the deploy can prune it remotely.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(Error::io(&abs_path, error)),
        };
        let size = if metadata.file_type().is_symlink() {
            let canonical =
                std::fs::canonicalize(&abs_path).map_err(|e| Error::io(&abs_path, e))?;
            if !canonical.starts_with(&canonical_root) {
                return Err(Error::InvalidPath {
                    path: rel_path.clone(),
                    reason: "symlink points outside the project root".into(),
                });
            }
            let target = std::fs::metadata(&canonical).map_err(|e| Error::io(&canonical, e))?;
            if !target.is_file() {
                continue;
            }
            target.len()
        } else {
            metadata.len()
        };
        let executable = executable
            .get(&rel_path)
            .copied()
            .unwrap_or_else(|| is_executable_extension(&rel_path));
        files.push(SourceFile {
            rel_path,
            abs_path,
            size,
            executable,
        });
    }
    Ok(files)
}

fn git_executables(root: &Path) -> Result<BTreeMap<String, bool>> {
    let output = crate::process::command("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-s", "-z"])
        .output()
        .map_err(|e| Error::Source(format!("could not run git: {e}")))?;
    if !output.status.success() {
        return Ok(BTreeMap::new());
    }

    let mut map = BTreeMap::new();
    for record in output.stdout.split(|byte| *byte == 0) {
        let Some(tab) = record.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let meta = &record[..tab];
        let path = &record[tab + 1..];
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        let Ok(meta) = std::str::from_utf8(meta) else {
            continue;
        };
        let Some(mode) = meta.split_whitespace().next() else {
            continue;
        };
        map.insert(path.to_owned(), mode.ends_with("755"));
    }
    Ok(map)
}

fn plan_files(project: &Project, root: &Path, matcher: &PathMatcher) -> Result<Vec<SourceFile>> {
    let canonical_root = std::fs::canonicalize(root).map_err(|e| Error::io(root, e))?;
    let mut files = Vec::new();

    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| entry.file_name() != ".git")
    {
        let entry = entry.map_err(|e| Error::Source(format!("could not walk project: {e}")))?;
        if entry.path() == root {
            continue;
        }

        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|_| Error::Source("walked path escaped the project root".into()))?;
        let rel_path = relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");

        if rel_path.is_empty() || !matcher.allows(&rel_path) {
            continue;
        }

        let file_type = entry.file_type();
        if file_type.is_dir() {
            continue;
        }

        let (abs_path, metadata) = if file_type.is_symlink() {
            let canonical =
                std::fs::canonicalize(entry.path()).map_err(|e| Error::io(entry.path(), e))?;
            if !canonical.starts_with(&canonical_root) {
                return Err(Error::InvalidPath {
                    path: rel_path,
                    reason: "symlink points outside the project root".into(),
                });
            }
            let metadata = std::fs::metadata(&canonical).map_err(|e| Error::io(&canonical, e))?;
            if !metadata.is_file() {
                continue;
            }
            (canonical, metadata)
        } else if file_type.is_file() {
            (
                entry.path().to_path_buf(),
                entry.metadata().map_err(|e| Error::Source(e.to_string()))?,
            )
        } else {
            continue;
        };

        validate_remote_rel(&rel_path)?;
        let executable = if is_executable(&metadata) {
            true
        } else {
            is_executable_extension(&rel_path)
        };
        files.push(SourceFile {
            rel_path,
            abs_path,
            size: metadata.len(),
            executable,
        });
    }

    let _ = project;
    Ok(files)
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Untracked files have no git mode on Windows, so fall back to common script
/// extensions. Tracked files use their real git mode.
fn is_executable_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".sh", ".bash", ".pl", ".py", ".rb"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

/// Extensions that may be converted from CRLF to LF.
pub fn is_text_path(path: &str) -> bool {
    const TEXT_EXTENSIONS: &[&str] = &[
        ".php",
        ".js",
        ".css",
        ".html",
        ".htm",
        ".json",
        ".md",
        ".txt",
        ".sql",
        ".svg",
        ".xml",
        ".yml",
        ".yaml",
        ".sh",
        ".py",
        ".pl",
        ".conf",
        ".ini",
        ".inc",
        ".env",
        ".bat",
        ".ps1",
        ".csv",
        ".tsv",
        ".htaccess",
    ];
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name == ".htaccess" || name == ".env" {
        return true;
    }
    TEXT_EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, path: &str, contents: &[u8]) {
        let target = root.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, contents).unwrap();
    }

    #[test]
    fn files_mode_respects_excludes_and_skips_git() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "src/a.php", b"a");
        write(dir.path(), "src/skip.log", b"b");
        write(dir.path(), "other/c.txt", b"c");
        write(dir.path(), ".git/config", b"ignored");

        let mut project = Project::new("p", dir.path().to_string_lossy());
        project.source_mode = SourceMode::Files;
        project.include = vec!["src".into()];
        project.exclude = vec!["*.log".into()];

        let set = plan_sources(&project).unwrap();
        let paths: Vec<_> = set.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(paths, vec!["src/a.php"]);
    }

    #[test]
    fn files_mode_includes_untracked_and_marks_scripts_executable() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "run.sh", b"#!/bin/sh\n");
        write(dir.path(), "index.html", b"hi");

        let mut project = Project::new("p", dir.path().to_string_lossy());
        project.source_mode = SourceMode::Files;
        let set = plan_sources(&project).unwrap();
        assert_eq!(set.files.len(), 2);
        let script = set.files.iter().find(|f| f.rel_path == "run.sh").unwrap();
        assert!(script.executable);
    }

    #[test]
    fn git_mode_lists_tracked_and_untracked_but_not_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let output = crate::process::command("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "user.name", "Test"]);
        write(root, "tracked.php", b"tracked");
        write(root, "untracked.php", b"untracked");
        write(root, "ignored.log", b"ignored");
        write(root, ".gitignore", b"*.log\n");
        run(&["add", "tracked.php", ".gitignore"]);

        let mut project = Project::new("p", root.to_string_lossy());
        project.source_mode = SourceMode::Git;
        let set = plan_sources(&project).unwrap();
        let paths: Vec<_> = set.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert!(paths.contains(&"tracked.php"));
        assert!(paths.contains(&"untracked.php"));
        assert!(!paths.contains(&"ignored.log"));
        assert!(!paths.iter().any(|p| p.starts_with(".git/")));
    }

    #[test]
    fn git_mode_omits_tracked_files_deleted_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let output = crate::process::command("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "user.name", "Test"]);
        write(root, "keep.php", b"keep");
        write(root, "gone.php", b"gone");
        run(&["add", "keep.php", "gone.php"]);
        run(&["commit", "-q", "-m", "initial"]);
        fs::remove_file(root.join("gone.php")).unwrap();

        let mut project = Project::new("p", root.to_string_lossy());
        project.source_mode = SourceMode::Git;
        let set = plan_sources(&project).unwrap();
        assert_eq!(set.files.len(), 1);
        assert_eq!(set.files[0].rel_path, "keep.php");
    }

    #[test]
    fn auto_detects_git() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        let project = Project::new("p", dir.path().to_string_lossy());
        assert_eq!(effective_mode(&project, dir.path()), SourceMode::Git);
    }

    #[cfg(unix)]
    #[test]
    fn git_mode_rejects_symlinks_that_escape_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| {
            let output = crate::process::command("git")
                .arg("-C")
                .arg(root)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?} failed");
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "user.name", "Test"]);

        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("leak.txt"))
            .unwrap();
        run(&["add", "leak.txt"]);
        run(&["commit", "-q", "-m", "symlink"]);

        let mut project = Project::new("p", root.to_string_lossy());
        project.source_mode = SourceMode::Git;
        assert!(plan_sources(&project).is_err());
    }

    #[test]
    fn missing_root_is_an_error() {
        let project = Project::new("p", "/definitely/not/here/xyz");
        assert!(plan_sources(&project).is_err());
    }

    #[test]
    fn text_detection_matches_plan() {
        assert!(is_text_path("a/b.PHP"));
        assert!(is_text_path(".htaccess"));
        assert!(!is_text_path("image.png"));
        assert!(!is_text_path("archive.zip"));
    }
}
