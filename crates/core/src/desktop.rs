//! The macOS programs the TS CLI hands things to: `pbcopy` for `export
//! --copy` and the TUI's `c`, `open` for a chat's link (`src/commands/export.ts`,
//! `src/tui/app.tsx`, `src/commands/review.ts` @ 1b8c950). On Linux, `wl-copy`,
//! `xclip` or `xsel`, and `xdg-open`. All are found on `PATH`, as `Bun.spawn`
//! finds them.

use std::io::{ErrorKind as IoErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use crate::ErrorKind;

/// A chat's page on chatgpt.com.
pub fn chat_url(id: &str) -> String {
    format!("https://chatgpt.com/c/{id}")
}

/// Why a program couldn't do its job. `Display` is the message to
/// show; `kind` is the exit kind a command reports it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopError {
    pub kind: ErrorKind,
    message: String,
}

impl DesktopError {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for DesktopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DesktopError {}

/// The display servers this process can reach.
#[derive(Clone, Copy)]
struct Display {
    wayland: bool,
    x11: bool,
}

impl Display {
    fn current() -> Self {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        Self {
            wayland: set("WAYLAND_DISPLAY"),
            x11: set("DISPLAY"),
        }
    }

    fn none(self) -> bool {
        !self.wayland && !self.x11
    }
}

/// The Linux clipboard programs for `display`, in the order to try them.
/// Each keeps serving the text after it returns. The type is stated, or
/// wl-copy guesses it from the text and some applications can't paste it.
fn linux_clipboards(display: Display) -> Vec<(&'static str, &'static [&'static str])> {
    let mut programs: Vec<(&str, &[&str])> = Vec::new();
    if display.wayland {
        programs.push(("wl-copy", &["--type", "text/plain"]));
    }
    // With XWayland, an X11 program reaches the Wayland clipboard too.
    if display.x11 {
        programs.push(("xclip", &["-selection", "clipboard"]));
        programs.push(("xsel", &["--clipboard", "--input"]));
    }
    programs
}

/// `copyToClipboard`: `text` into the platform's clipboard program.
pub fn copy_to_clipboard(text: &str) -> Result<(), DesktopError> {
    let programs = if cfg!(target_os = "macos") {
        vec![("pbcopy", &[][..])]
    } else {
        let display = Display::current();
        if display.none() {
            return Err(DesktopError::new(
                ErrorKind::Unsupported,
                "copying needs a desktop session: neither WAYLAND_DISPLAY nor DISPLAY is set (an SSH session has none).",
            ));
        }
        linux_clipboards(display)
    };
    for (name, args) in programs {
        match pipe_into(name, args, text) {
            Err(error) if error.kind() == IoErrorKind::NotFound && name != "pbcopy" => {}
            Ok(true) => return Ok(()),
            _ => {
                return Err(DesktopError::new(
                    ErrorKind::Internal,
                    format!("{name} failed."),
                ));
            }
        }
    }
    Err(DesktopError::new(
        ErrorKind::Unsupported,
        "no clipboard program found: install wl-clipboard (Wayland), or xclip or xsel (X11).",
    ))
}

/// Whether `name`, given `text` on its stdin, succeeded.
fn pipe_into(name: &str, args: &[&str], text: &str) -> std::io::Result<bool> {
    let mut child = Command::new(name)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let written = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(text.as_bytes()),
        None => Ok(()),
    };
    // Reaped whether or not it took the text.
    let status = child.wait()?;
    written?;
    Ok(status.success())
}

/// `Bun.spawn(["open", url])`, or `xdg-open`: open chat `id` in the browser
/// without waiting for it. Its output never reaches the terminal (a TUI owns
/// it).
pub fn open_chat(id: &str) -> Result<(), DesktopError> {
    let macos = cfg!(target_os = "macos");
    // Without a display, xdg-open would start a browser in the terminal.
    if !macos && Display::current().none() {
        return Err(DesktopError::new(
            ErrorKind::Unsupported,
            "opening a link needs a desktop session: neither WAYLAND_DISPLAY nor DISPLAY is set (an SSH session has none).",
        ));
    }
    let name = if macos { "open" } else { "xdg-open" };
    let mut command = Command::new(name);
    command
        .arg(chat_url(id))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !macos {
        // The browser can be its child: out of the terminal's process group,
        // Ctrl-C there never reaches it.
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|error| {
        DesktopError::new(ErrorKind::Internal, format!("can't run {name}: {error}"))
    })?;
    // Reaped off the caller's thread, so it never lingers as a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clipboard_programs_follow_the_display() {
        let names = |wayland, x11| {
            linux_clipboards(Display { wayland, x11 })
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(true, false), ["wl-copy"]);
        assert_eq!(names(false, true), ["xclip", "xsel"]);
        assert_eq!(names(true, true), ["wl-copy", "xclip", "xsel"]);
        assert!(names(false, false).is_empty());
    }
}
