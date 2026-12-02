//! Generate the shell script that applies a staged deployment.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::config::models::{Server, Target, is_valid_mode};
use crate::deploy::paths::{
    ancestors, join_remote, validate_remote_rel, validate_remote_root, validate_sudo_prefix,
};
use crate::deploy::plan::PlannedChange;
use crate::error::{Error, Result};
use crate::ssh::shell_quote;

/// How permissions and ownership are applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPlan {
    pub enabled: bool,
    pub owner: Option<String>,
    pub group: Option<String>,
    pub dir_mode: String,
    pub file_mode: String,
    pub exec_mode: String,
    pub sudo: Option<String>,
    pub apply_ownership: bool,
    pub warnings: Vec<String>,
}

/// Resolve the permission settings for a target and server.
pub fn permission_plan(target: &Target, server: &Server) -> Result<PermissionPlan> {
    let mut warnings = Vec::new();

    if !target.apply_permissions {
        return Ok(PermissionPlan {
            enabled: false,
            owner: None,
            group: None,
            dir_mode: target.dir_mode.clone(),
            file_mode: target.file_mode.clone(),
            exec_mode: target.exec_mode.clone(),
            sudo: None,
            apply_ownership: false,
            warnings,
        });
    }

    for (label, mode) in [
        ("directory", &target.dir_mode),
        ("file", &target.file_mode),
        ("executable", &target.exec_mode),
    ] {
        if !is_valid_mode(mode) {
            return Err(Error::InvalidInput(format!(
                "invalid {label} mode {mode:?}; use octal 0-7777"
            )));
        }
    }

    if let Some(owner) = &target.owner {
        validate_account(owner)?;
    }
    if let Some(group) = &target.group_name {
        validate_account(group)?;
    }

    let sudo = match server.sudo.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => {
            validate_sudo_prefix(value)?;
            Some(value.to_owned())
        }
        _ => None,
    };

    let privileged = server.is_root() || sudo.is_some();
    let mut apply_ownership = privileged;
    if !privileged {
        warnings.push(format!(
            "permissions are enabled but {} is not root and no sudo command is configured; ownership is skipped",
            server.username
        ));
        warnings.push("chmod may fail unless the SSH user already owns the deployed files".into());
        apply_ownership = false;
    }

    if apply_ownership && target.owner.is_none() && target.group_name.is_none() {
        warnings.push("permissions are enabled but no owner or group is configured".into());
    }

    Ok(PermissionPlan {
        enabled: true,
        owner: target.owner.clone(),
        group: target.group_name.clone(),
        dir_mode: target.dir_mode.clone(),
        file_mode: target.file_mode.clone(),
        exec_mode: target.exec_mode.clone(),
        sudo: if server.is_root() { None } else { sudo },
        apply_ownership,
        warnings,
    })
}

fn validate_account(value: &str) -> Result<()> {
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(Error::InvalidInput(format!(
            "invalid owner or group name {value:?}"
        )));
    }
    Ok(())
}

/// Inputs for the apply script.
pub struct ApplyScript<'a> {
    pub remote_root: &'a str,
    pub stage: &'a str,
    pub files: &'a [PlannedChange],
    pub pruned: &'a [String],
    pub permissions: &'a PermissionPlan,
    pub post_commands: &'a [String],
    pub snapshot: Option<&'a str>,
}

/// Build a POSIX shell script. Every path is validated and quoted.
pub fn build_apply_script(input: &ApplyScript<'_>) -> Result<String> {
    validate_remote_root(input.remote_root)?;
    validate_remote_root(input.stage)?;
    if input.stage == input.remote_root {
        return Err(Error::InvalidInput(
            "staging directory must differ from the deploy target".into(),
        ));
    }
    let snapshot = match input.snapshot {
        Some(path) => {
            validate_remote_root(path)?;
            Some(path)
        }
        None => None,
    };

    let mut script = String::with_capacity(1024 + input.files.len() * 160);
    script.push_str("#!/bin/sh\nset -eu\n\n");
    let _ = writeln!(script, "STAGE={}", shell_quote(input.stage));
    let _ = writeln!(script, "DEST={}", shell_quote(input.remote_root));
    let _ = writeln!(
        script,
        "SUDO={}",
        shell_quote(input.permissions.sudo.as_deref().unwrap_or(""))
    );
    let _ = writeln!(script, "SNAPSHOT={}", shell_quote(snapshot.unwrap_or("")));
    script.push_str(
        "\nif [ ! -d \"$STAGE\" ]; then\n  echo \"staging directory is missing\" >&2\n  exit 1\nfi\n",
    );
    script.push_str("$SUDO mkdir -p \"$DEST\"\n");
    script.push_str(
        "if [ -n \"$SNAPSHOT\" ]; then\n  $SUDO mkdir -p \"$(dirname \"$SNAPSHOT\")\"\n  $SUDO tar -czf \"$SNAPSHOT\" -C \"$DEST\" .\nfi\n",
    );

    script.push_str("\n# Deploy changed files\n");
    let mut directories = BTreeSet::new();
    directories.insert(input.remote_root.trim_end_matches('/').to_owned());

    for change in input.files {
        validate_remote_rel(&change.rel_path)?;
        let destination = join_remote(input.remote_root, &change.rel_path)?;
        for ancestor in ancestors(&change.rel_path) {
            directories.insert(join_remote(input.remote_root, &ancestor)?);
        }
        if let Some(parent) = destination.rsplit_once('/').map(|(parent, _)| parent) {
            let _ = writeln!(script, "$SUDO mkdir -p {}", shell_quote(parent));
        }
        let staged = format!("{}/{}", input.stage.trim_end_matches('/'), change.rel_path);
        let _ = writeln!(
            script,
            "$SUDO cp -p {} {}",
            shell_quote(&staged),
            shell_quote(&destination)
        );
    }

    if !input.pruned.is_empty() {
        script.push_str("\n# Prune files that were previously deployed\n");
        let mut parents = BTreeSet::new();
        for relative in input.pruned {
            validate_remote_rel(relative)?;
            let destination = join_remote(input.remote_root, relative)?;
            let _ = writeln!(script, "$SUDO rm -f -- {}", shell_quote(&destination));
            for ancestor in ancestors(relative) {
                parents.insert(ancestor);
            }
        }
        // Deepest first so nested empty directories collapse.
        let mut parents: Vec<_> = parents.into_iter().collect();
        parents.sort_by_key(|path| std::cmp::Reverse(path.matches('/').count()));
        for relative in parents {
            let directory = join_remote(input.remote_root, &relative)?;
            let _ = writeln!(
                script,
                "$SUDO rmdir -- {} 2>/dev/null || true",
                shell_quote(&directory)
            );
        }
    }

    if input.permissions.enabled {
        script.push_str("\n# Permissions\n");
        if input.permissions.apply_ownership {
            let target = ownership_argument(input.permissions);
            for directory in &directories {
                let _ = writeln!(
                    script,
                    "$SUDO {} {} {}",
                    ownership_command(input.permissions),
                    shell_quote(&target),
                    shell_quote(directory)
                );
            }
            for change in input.files {
                let destination = join_remote(input.remote_root, &change.rel_path)?;
                let _ = writeln!(
                    script,
                    "$SUDO {} {} {}",
                    ownership_command(input.permissions),
                    shell_quote(&target),
                    shell_quote(&destination)
                );
            }
        }

        for directory in &directories {
            let _ = writeln!(
                script,
                "$SUDO chmod {} {}",
                shell_quote(&input.permissions.dir_mode),
                shell_quote(directory)
            );
        }
        for change in input.files {
            let destination = join_remote(input.remote_root, &change.rel_path)?;
            let mode = if change.executable {
                &input.permissions.exec_mode
            } else {
                &input.permissions.file_mode
            };
            let _ = writeln!(
                script,
                "$SUDO chmod {} {}",
                shell_quote(mode),
                shell_quote(&destination)
            );
        }
    }

    if !input.post_commands.is_empty() {
        script.push_str("\n# Post-deploy commands\ncd \"$DEST\"\n");
        for command in input.post_commands {
            if command.contains('\0') {
                return Err(Error::InvalidInput("post command contains a NUL".into()));
            }
            let _ = writeln!(script, "$SUDO sh -lc {}", shell_quote(command));
        }
    }

    script.push_str("\necho \"unki-sling: applied\"\n");
    Ok(script)
}

fn ownership_command(permissions: &PermissionPlan) -> &'static str {
    match (&permissions.owner, &permissions.group) {
        (Some(_), Some(_)) => "chown",
        (Some(_), None) => "chown",
        (None, Some(_)) => "chgrp",
        (None, None) => "chown",
    }
}

fn ownership_argument(permissions: &PermissionPlan) -> String {
    match (&permissions.owner, &permissions.group) {
        (Some(owner), Some(group)) => format!("{owner}:{group}"),
        (Some(owner), None) => owner.clone(),
        (None, Some(group)) => group.clone(),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::models::{Server, Target};

    fn change(path: &str, executable: bool) -> PlannedChange {
        PlannedChange {
            rel_path: path.into(),
            sha256: "0".repeat(64),
            size: 1,
            executable,
        }
    }

    fn target() -> Target {
        let mut target = Target::new("p", "s", "web", "/srv/app");
        target.apply_permissions = true;
        target.owner = Some("www-data".into());
        target.group_name = Some("www-data".into());
        target.dir_mode = "750".into();
        target.file_mode = "640".into();
        target.exec_mode = "750".into();
        target
    }

    #[test]
    fn script_quotes_paths_and_applies_modes() {
        let mut server = Server::new("srv", "example.org", "root");
        server.sudo = None;
        let mut permission = permission_plan(&target(), &server).unwrap();
        permission.sudo = None;

        let files = vec![change("bin/run.sh", true), change("index.php", false)];
        let pruned = vec!["old.php".into()];
        let post = vec!["php artisan cache:clear".into()];
        let script = build_apply_script(&ApplyScript {
            remote_root: "/srv/app",
            stage: "/tmp/unki-sling.abc",
            files: &files,
            pruned: &pruned,
            permissions: &permission,
            post_commands: &post,
            snapshot: None,
        })
        .unwrap();

        assert!(script.contains("cp -p /tmp/unki-sling.abc/index.php /srv/app/index.php"));
        assert!(script.contains("chmod 750 /srv/app/bin/run.sh"));
        assert!(script.contains("chmod 640 /srv/app/index.php"));
        assert!(script.contains("rm -f -- /srv/app/old.php"));
        assert!(script.contains("chown www-data:www-data /srv/app/index.php"));
        assert!(script.contains("sh -lc 'php artisan cache:clear'"));
    }

    #[test]
    fn no_permission_section_when_disabled() {
        let mut target = target();
        target.apply_permissions = false;
        let server = Server::new("srv", "example.org", "deploy");
        let permission = permission_plan(&target, &server).unwrap();
        let files = vec![change("a.php", false)];
        let script = build_apply_script(&ApplyScript {
            remote_root: "/srv/app",
            stage: "/tmp/stage",
            files: &files,
            pruned: &[],
            permissions: &permission,
            post_commands: &[],
            snapshot: None,
        })
        .unwrap();
        assert!(!script.contains("chmod"));
        assert!(!script.contains("chown"));
    }

    #[test]
    fn non_root_without_sudo_warns_and_skips_ownership() {
        let server = Server::new("srv", "example.org", "deploy");
        let permission = permission_plan(&target(), &server).unwrap();
        assert!(!permission.apply_ownership);
        assert!(permission.warnings.iter().any(|w| w.contains("ownership")));
    }

    #[test]
    fn hostile_paths_are_rejected() {
        let server = Server::new("srv", "example.org", "root");
        let permission = permission_plan(&Target::new("p", "s", "t", "/srv/app"), &server).unwrap();
        let files = vec![change("../escape.php", false)];
        assert!(
            build_apply_script(&ApplyScript {
                remote_root: "/srv/app",
                stage: "/tmp/stage",
                files: &files,
                pruned: &[],
                permissions: &permission,
                post_commands: &[],
                snapshot: None,
            })
            .is_err()
        );
    }

    #[test]
    fn sudo_prefix_is_used() {
        let mut server = Server::new("srv", "example.org", "deploy");
        server.sudo = Some("sudo -n".into());
        let permission = permission_plan(&target(), &server).unwrap();
        assert_eq!(permission.sudo.as_deref(), Some("sudo -n"));
        assert!(permission.apply_ownership);
    }
}
