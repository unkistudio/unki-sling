//! Include/exclude matching shared by the planner and the watcher.

use globset::{Glob, GlobSet, GlobSetBuilder};

use crate::error::{Error, Result};

/// Matches repository-relative paths with `/` separators.
///
/// Plain entries such as `node_modules` are treated as directory prefixes, so
/// they do not need a `/**` suffix. Glob entries without a slash also match at
/// any depth (`*.log` matches `logs/app.log`).
#[derive(Debug, Clone)]
pub struct PathMatcher {
    include: Option<GlobSet>,
    include_prefixes: Vec<String>,
    exclude: GlobSet,
    exclude_prefixes: Vec<String>,
}

impl PathMatcher {
    pub fn new(include: &[String], exclude: &[String]) -> Result<Self> {
        let (include, include_prefixes) = if include.is_empty() {
            (None, Vec::new())
        } else {
            let (set, prefixes) = build(include)?;
            (Some(set), prefixes)
        };
        let (exclude, exclude_prefixes) = build(exclude)?;
        Ok(Self {
            include,
            include_prefixes,
            exclude,
            exclude_prefixes,
        })
    }

    /// True when a path should be deployed.
    pub fn allows(&self, relative: &str) -> bool {
        let relative = normalize(relative);
        let included = match &self.include {
            Some(include) => {
                include.is_match(&relative) || matches_prefix(&self.include_prefixes, &relative)
            }
            None => true,
        };
        included
            && !self.exclude.is_match(&relative)
            && !matches_prefix(&self.exclude_prefixes, &relative)
    }

    /// True when any path below `relative` could be deployed.
    pub fn may_contain(&self, relative: &str) -> bool {
        let relative = normalize(relative);
        !matches_prefix(&self.exclude_prefixes, &relative)
    }
}

fn build(patterns: &[String]) -> Result<(GlobSet, Vec<String>)> {
    let mut builder = GlobSetBuilder::new();
    let mut prefixes = Vec::new();

    for raw in patterns {
        let pattern = normalize(raw);
        if pattern.is_empty() {
            continue;
        }
        let has_glob = pattern.contains(['*', '?', '[', '{']);
        if has_glob {
            add_glob(&mut builder, &pattern)?;
            if !pattern.contains('/') {
                add_glob(&mut builder, &format!("**/{pattern}"))?;
            }
        } else {
            prefixes.push(pattern.clone());
            add_glob(&mut builder, &pattern)?;
        }
    }

    let set = builder
        .build()
        .map_err(|e| Error::InvalidInput(format!("invalid glob pattern: {e}")))?;
    Ok((set, prefixes))
}

fn add_glob(builder: &mut GlobSetBuilder, pattern: &str) -> Result<()> {
    let glob = Glob::new(pattern)
        .map_err(|e| Error::InvalidInput(format!("invalid glob {pattern:?}: {e}")))?;
    builder.add(glob);
    Ok(())
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_owned()
}

fn matches_prefix(prefixes: &[String], path: &str) -> bool {
    prefixes
        .iter()
        .any(|prefix| path == prefix || path.starts_with(&format!("{prefix}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_directory_entries_match_children() {
        let matcher = PathMatcher::new(&["src".into()], &[]).unwrap();
        assert!(matcher.allows("src/main.rs"));
        assert!(matcher.allows("src"));
        assert!(!matcher.allows("docs/readme.md"));
    }

    #[test]
    fn basename_globs_match_at_depth() {
        let matcher = PathMatcher::new(&[], &["*.log".into()]).unwrap();
        assert!(!matcher.allows("app.log"));
        assert!(!matcher.allows("logs/app.log"));
        assert!(matcher.allows("app.txt"));
    }

    #[test]
    fn exclude_beats_include() {
        let matcher = PathMatcher::new(&["src".into()], &["src/generated".into()]).unwrap();
        assert!(matcher.allows("src/lib.rs"));
        assert!(!matcher.allows("src/generated/code.rs"));
    }

    #[test]
    fn windows_separators_are_normalised() {
        let matcher = PathMatcher::new(&["src".into()], &[]).unwrap();
        assert!(matcher.allows("src\\main.rs"));
    }
}
