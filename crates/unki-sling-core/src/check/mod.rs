//! Check presets and command rendering.

use serde::{Deserialize, Serialize};

use crate::ssh::shell_quote;

/// A ready-made lint command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub command: &'static str,
}

pub const PHP: CheckPreset = CheckPreset {
    id: "php",
    label: "PHP syntax",
    command: "find . -type f -name '*.php' -print0 | xargs -0 -n1 php -l",
};

pub const NODE: CheckPreset = CheckPreset {
    id: "node",
    label: "Node syntax",
    command: "find . -type f -name '*.js' -print0 | xargs -0 -n1 node --check",
};

pub const PYTHON: CheckPreset = CheckPreset {
    id: "python",
    label: "Python compile",
    command: "python3 -m compileall -q .",
};

pub const SHELL: CheckPreset = CheckPreset {
    id: "shell",
    label: "Shell syntax",
    command: "find . -type f -name '*.sh' -print0 | xargs -0 -n1 bash -n",
};

pub const NONE: CheckPreset = CheckPreset {
    id: "none",
    label: "None",
    command: "",
};

/// All presets offered by the UI, in display order.
pub fn presets() -> &'static [CheckPreset] {
    &[PHP, NODE, PYTHON, SHELL, NONE]
}

/// Look a preset up by identifier.
pub fn preset(id: &str) -> Option<&'static CheckPreset> {
    presets().iter().find(|preset| preset.id == id)
}

/// Substitute `{stage}` in a command template with a quoted staging path.
pub fn render(command: &str, stage: &str) -> String {
    command.replace("{stage}", &shell_quote(stage))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_lookup_works() {
        assert_eq!(preset("php").unwrap().id, "php");
        assert!(preset("unknown").is_none());
    }

    #[test]
    fn stage_substitution_is_quoted() {
        assert_eq!(
            render("php -l {stage}/a.php", "/tmp/a b"),
            "php -l '/tmp/a b'/a.php"
        );
    }

    #[test]
    fn php_preset_is_unchanged() {
        assert_eq!(render(PHP.command, "/tmp/stage"), PHP.command);
    }
}
