// Adapted from ms-todo crates/cli/src/daemon_service.rs @ 72a406042a4d46c2f8cc7c3afe6bda12e11f923b
// (the unit always under ~/.config, its quoting, the XDG directories carried
// into it). Changes: started by the desktop session rather than
// `default.target`, and enabled by the printed `systemctl` command.

//! The systemd user unit `daemon install` writes on Linux.

use std::path::{Path, PathBuf};

use chatgpt_protocol::EXIT_DATABASE_TOO_NEW;

pub const NAME: &str = "chatgpt-cli.service";
/// The target that starts the unit at login. Not `default.target`: with
/// lingering on, that starts at boot, when no desktop has unlocked the
/// keyring Chromium's cookie key is in.
const TARGET: &str = "graphical-session.target";

/// The XDG directories and their defaults. All go into the unit, as the
/// installing shell has them, whatever the user manager's own say: the daemon
/// at login opens the same index, config, browser profiles and model.
pub const DIRECTORIES: [(&str, &str); 3] = [
    ("XDG_CONFIG_HOME", ".config"),
    ("XDG_DATA_HOME", ".local/share"),
    ("XDG_CACHE_HOME", ".cache"),
];

/// Not the shell's `$XDG_CONFIG_HOME`: the user manager searches the one it
/// started with, which a shell's startup files don't set. If that isn't
/// `~/.config`, the printed `enable` says there's no such unit.
fn units(home: &Path) -> PathBuf {
    home.join(".config/systemd/user")
}

pub fn file(home: &Path) -> PathBuf {
    units(home).join(NAME)
}

/// The link `systemctl --user enable` makes.
pub fn enabled_link(home: &Path) -> PathBuf {
    units(home).join(format!("{TARGET}.wants")).join(NAME)
}

/// A daemon a command started holds the lock, and the unit's would exit at
/// once: stop it first.
pub fn start_command() -> String {
    format!(
        "systemctl --user daemon-reload && systemctl --user enable {NAME} && chatgpt --instance default daemon stop && systemctl --user restart {NAME}"
    )
}

pub const STOP_COMMAND: &str =
    "chatgpt --instance default daemon stop && systemctl --user daemon-reload";

/// `<exe> daemon run --instance default`, again after a crash but not after a
/// clean stop, nor when the index needs a newer chatgpt. Ten seconds apart,
/// as launchd does it, so a crash loop never spins.
pub fn unit(program: &Path, stderr: &Path, environment: &[(&str, String)]) -> String {
    let environment: String = environment
        .iter()
        .map(|(name, value)| format!("Environment={}\n", quoted(&format!("{name}={value}"))))
        .collect();
    format!(
        "# Written by `chatgpt daemon install`; `chatgpt daemon uninstall` removes it.\n\
         [Unit]\n\
         Description=chatgpt-cli daemon\n\
         PartOf={TARGET}\n\
         After={TARGET}\n\
         \n\
         [Service]\n\
         ExecStart={program} daemon run --instance default\n\
         {environment}\
         Restart=on-failure\n\
         RestartSec=10\n\
         RestartPreventExitStatus={EXIT_DATABASE_TOO_NEW}\n\
         StandardError=append:{stderr}\n\
         \n\
         [Install]\n\
         WantedBy={TARGET}\n",
        program = quoted(&program.display().to_string()),
        stderr = stderr.display().to_string().replace('%', "%%"),
    )
}

/// One double-quoted word, with systemd's escapes for `\`, `"` and its `%`
/// specifiers.
fn quoted(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_runs_the_installed_daemon_with_the_desktop_session() {
        let text = unit(
            Path::new("/home/a b/50%/chatgpt"),
            Path::new("/home/a b/50%/daemon.stderr"),
            &[("PATH", "/usr/bin:/q\"x".to_owned())],
        );
        assert_eq!(
            text,
            r#"# Written by `chatgpt daemon install`; `chatgpt daemon uninstall` removes it.
[Unit]
Description=chatgpt-cli daemon
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart="/home/a b/50%%/chatgpt" daemon run --instance default
Environment="PATH=/usr/bin:/q\"x"
Restart=on-failure
RestartSec=10
RestartPreventExitStatus=78
StandardError=append:/home/a b/50%%/daemon.stderr

[Install]
WantedBy=graphical-session.target
"#
        );
    }
}
