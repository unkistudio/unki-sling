//! Remote path validation and joining.
//!
//! Every path that reaches a generated shell script goes through these
//! functions first. They reject anything that could escape the target root or
//! inject a shell command.

use crate::error::{Error, Result};

/// Validate a repository-relative path expressed with `/` separators.
pub fn validate_remote_rel(path: &str) -> Result<()> {
    if path.is_empty() {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path is empty".into(),
        });
    }
    if path.contains('\0') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path contains a NUL byte".into(),
        });
    }
    if path.contains('\n') || path.contains('\r') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path contains a newline".into(),
        });
    }
    if path.contains('\\') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path contains a backslash; use forward slashes".into(),
        });
    }
    if path.starts_with('/') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path must be relative".into(),
        });
    }
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "path looks like a Windows drive path".into(),
        });
    }
    for component in path.split('/') {
        if component.is_empty() {
            return Err(Error::InvalidPath {
                path: path.into(),
                reason: "path contains an empty component".into(),
            });
        }
        if component == "." || component == ".." {
            return Err(Error::InvalidPath {
                path: path.into(),
                reason: "path contains a relative component".into(),
            });
        }
    }
    Ok(())
}

/// Validate an absolute remote directory.
pub fn validate_remote_root(path: &str) -> Result<()> {
    if path.is_empty() {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "remote path is empty".into(),
        });
    }
    if path.contains('\0') || path.contains('\n') || path.contains('\r') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "remote path contains a control character".into(),
        });
    }
    if path.contains('\\') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "remote path contains a backslash; use forward slashes".into(),
        });
    }
    if !path.starts_with('/') {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "remote path must be absolute".into(),
        });
    }
    if path == "/" {
        return Err(Error::InvalidPath {
            path: path.into(),
            reason: "deploying to / is refused".into(),
        });
    }
    for component in path.split('/').filter(|c| !c.is_empty()) {
        if component == "." || component == ".." {
            return Err(Error::InvalidPath {
                path: path.into(),
                reason: "remote path contains a relative component".into(),
            });
        }
    }
    Ok(())
}

/// Join a validated remote root and relative path.
pub fn join_remote(root: &str, relative: &str) -> Result<String> {
    validate_remote_root(root)?;
    validate_remote_rel(relative)?;
    Ok(format!("{}/{}", root.trim_end_matches('/'), relative))
}

/// Parent of a relative path, if any.
pub fn parent_rel(relative: &str) -> Option<String> {
    relative
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_owned())
}

/// All ancestor directories of a relative file, deepest first, without the
/// root. `a/b/c.txt` yields `a/b` then `a`.
pub fn ancestors(relative: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = relative;
    while let Some((parent, _)) = current.rsplit_once('/') {
        out.push(parent.to_owned());
        current = parent;
    }
    out
}

/// Permissions/ownership prefixes are used verbatim, so they must be a plain
/// command. Reject shell metacharacters.
pub fn validate_sudo_prefix(sudo: &str) -> Result<()> {
    if sudo.trim().is_empty() {
        return Ok(());
    }
    let allowed = sudo
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " _./:-".contains(c));
    if !allowed {
        return Err(Error::InvalidInput(format!(
            "sudo command contains unsupported characters: {sudo:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escapes() {
        for bad in [
            "../etc/passwd",
            "a/../../b",
            "/etc/passwd",
            "C:/x",
            "a\\b",
            "a//b",
            "./a",
        ] {
            assert!(validate_remote_rel(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn accepts_normal_paths() {
        for good in ["index.php", "dir/file.js", "a/b/c/d.txt", ".htaccess"] {
            assert!(validate_remote_rel(good).is_ok(), "rejected {good:?}");
        }
    }

    #[test]
    fn rejects_newlines_and_nul() {
        assert!(validate_remote_rel("a\nb").is_err());
        assert!(validate_remote_rel("a\0b").is_err());
    }

    #[test]
    fn joins_without_double_slashes() {
        assert_eq!(join_remote("/srv/app/", "a/b").unwrap(), "/srv/app/a/b");
        assert!(join_remote("/", "a").is_err());
        assert!(join_remote("relative", "a").is_err());
    }

    #[test]
    fn ancestors_are_deepest_first() {
        assert_eq!(ancestors("a/b/c.txt"), vec!["a/b", "a"]);
        assert!(ancestors("c.txt").is_empty());
    }

    #[test]
    fn sudo_prefix_is_restricted() {
        assert!(validate_sudo_prefix("sudo").is_ok());
        assert!(validate_sudo_prefix("sudo -u deploy").is_ok());
        assert!(validate_sudo_prefix("sudo; rm -rf /").is_err());
    }
}
