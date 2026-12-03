//! Helpers for local child processes.

use std::process::Command;

/// Build a local command that never opens a console window on Windows.
///
/// Release builds use the GUI subsystem, so spawning a console program such as
/// `git` would otherwise flash a command window during planning and revision
/// lookups. On other platforms this is a plain `Command::new`.
pub(crate) fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
