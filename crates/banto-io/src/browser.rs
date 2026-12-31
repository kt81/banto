//! Showing an address in the operator's browser: the one thing banto asks the
//! system to open (`banto_core::crit::daemon_url` is where its address comes from).
//!
//! Behind a trait, as every external process is (`docs/DISCIPLINE.md`): the tests
//! of the code that wants a page opened never open one. The system's opener is
//! the program each platform ships for this: `rundll32 url.dll,FileProtocolHandler`
//! on Windows (it takes the address as one argument, where `cmd /c start` would
//! run it through a shell's quoting), `open` on macOS, `xdg-open` elsewhere. Which
//! of them is decided by pure code that every platform compiles
//! ([`opener_command`], [`linux_openers`]); only the choice of the host's own kinds
//! is by platform, so no arm is dead on another one.
//!
//! Under WSL the Windows opener comes first: a WSL distribution need not have
//! `xdg-open`, and crit opens its own first tab on the Windows side, where the
//! operator's unsent comments are kept in that browser's storage. `cmd.exe /c start`
//! is no way there: WSL passes `""` on as `\"\"`, and Windows then looks for a file
//! named `\\` (measured with crit 0.25.1, which falls back to it).
//!
//! The opener is started and not waited on: `xdg-open` may stay until the browser
//! exits. A child that is spawned but then fails (no browser registered) is not
//! seen: only a program that cannot be started is an error.

use std::process::{Command, Stdio};

/// What can show an address in a browser.
pub trait BrowserOpener: Send + Sync {
    /// Ask the system to open `url`. An `Err` says the opener could not be run, or
    /// that `url` is not an address it will hand over.
    fn open(&self, url: &str) -> Result<(), String>;
}

/// Which program the host opens addresses with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenerKind {
    Windows,
    /// The Windows opener, run from inside WSL.
    Wsl,
    MacOs,
    Xdg,
}

impl OpenerKind {
    /// The kinds to try on this host, in order: the next one only when the one
    /// before it could not be started.
    pub fn host() -> &'static [Self] {
        if cfg!(windows) {
            &[Self::Windows]
        } else if cfg!(target_os = "macos") {
            &[Self::MacOs]
        } else {
            linux_openers(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
        }
    }
}

/// The openers of a Linux host. WSL sets both variables in the shells it starts. The
/// kernel's name is not asked: a container on WSL's kernel shows the same one without
/// being able to run a Windows program.
pub fn linux_openers(is_set: impl Fn(&str) -> bool) -> &'static [OpenerKind] {
    if is_set("WSL_DISTRO_NAME") || is_set("WSL_INTEROP") {
        &[OpenerKind::Wsl, OpenerKind::Xdg]
    } else {
        &[OpenerKind::Xdg]
    }
}

/// The program and arguments that open `url`, or why they will not: only an
/// `http://` or `https://` address with no whitespace or control characters is
/// handed to an opener, because an opener runs whatever it is given (a file path
/// would start a program).
pub fn opener_command(kind: OpenerKind, url: &str) -> Result<(String, Vec<String>), String> {
    let web = url.starts_with("http://") || url.starts_with("https://");
    if !web || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("refusing to open an address that is not a plain http(s) one".to_string());
    }
    Ok(match kind {
        OpenerKind::Windows => (
            "rundll32".to_string(),
            vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        ),
        // With its extension: Linux looks a program up by its whole file name.
        OpenerKind::Wsl => (
            "rundll32.exe".to_string(),
            vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        ),
        OpenerKind::MacOs => ("open".to_string(), vec![url.to_string()]),
        OpenerKind::Xdg => ("xdg-open".to_string(), vec![url.to_string()]),
    })
}

/// Opens addresses with the host's own opener.
pub struct SystemBrowser;

impl BrowserOpener for SystemBrowser {
    fn open(&self, url: &str) -> Result<(), String> {
        let mut failures = Vec::new();
        for kind in OpenerKind::host() {
            let (program, args) = opener_command(*kind, url)?;
            match start(&program, &args) {
                Ok(()) => return Ok(()),
                Err(err) => failures.push(format!("could not run {program}: {err}")),
            }
        }
        Err(failures.join("; "))
    }
}

fn start(program: &str, args: &[String]) -> std::io::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reaped on a thread of its own, so a finished opener is not left a zombie
    // and a slow one is not waited on.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_has_its_opener_and_the_address_is_one_argument() {
        let url = "http://localhost:41234";
        assert_eq!(
            opener_command(OpenerKind::Windows, url).unwrap(),
            (
                "rundll32".to_string(),
                vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()]
            )
        );
        assert_eq!(
            opener_command(OpenerKind::Wsl, url).unwrap(),
            (
                "rundll32.exe".to_string(),
                vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()]
            )
        );
        assert_eq!(
            opener_command(OpenerKind::MacOs, url).unwrap(),
            ("open".to_string(), vec![url.to_string()])
        );
        assert_eq!(
            opener_command(OpenerKind::Xdg, url).unwrap(),
            ("xdg-open".to_string(), vec![url.to_string()])
        );
    }

    #[test]
    fn wsl_opens_on_the_windows_side_first_and_plain_linux_never_does() {
        for name in ["WSL_DISTRO_NAME", "WSL_INTEROP"] {
            assert_eq!(
                linux_openers(|asked| asked == name),
                [OpenerKind::Wsl, OpenerKind::Xdg],
                "{name}"
            );
        }
        assert_eq!(linux_openers(|_| false), [OpenerKind::Xdg]);
    }

    #[test]
    fn only_a_plain_web_address_is_handed_to_an_opener() {
        for bad in [
            "",
            "file:///C:/Windows/System32/calc.exe",
            "C:\\Windows\\System32\\calc.exe",
            "calc.exe",
            "javascript:alert(1)",
            "http://localhost:1 --evil",
            "http://localhost:1\nx",
        ] {
            for kind in [
                OpenerKind::Windows,
                OpenerKind::Wsl,
                OpenerKind::MacOs,
                OpenerKind::Xdg,
            ] {
                assert!(opener_command(kind, bad).is_err(), "{bad:?} on {kind:?}");
            }
        }
        assert!(opener_command(OpenerKind::Xdg, "https://example.test/a").is_ok());
    }
}
