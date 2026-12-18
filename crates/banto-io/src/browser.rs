//! Showing an address in the operator's browser: the one thing banto asks the
//! system to open (`banto_core::crit::daemon_url` is where its address comes from).
//!
//! Behind a trait, as every external process is (`docs/DISCIPLINE.md`): the tests
//! of the code that wants a page opened never open one. The system's opener is
//! the program each platform ships for this: `rundll32 url.dll,FileProtocolHandler`
//! on Windows (it takes the address as one argument, where `cmd /c start` would
//! run it through a shell's quoting), `open` on macOS, `xdg-open` elsewhere. Which
//! of the three is decided by pure code that every platform compiles
//! ([`opener_command`]); only the choice of the host's own kind is by platform, so
//! no arm is dead on another one.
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
    MacOs,
    Xdg,
}

impl OpenerKind {
    /// The kind of the platform banto was built for.
    pub fn host() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Xdg
        }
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
        OpenerKind::MacOs => ("open".to_string(), vec![url.to_string()]),
        OpenerKind::Xdg => ("xdg-open".to_string(), vec![url.to_string()]),
    })
}

/// Opens addresses with the host's own opener.
pub struct SystemBrowser;

impl BrowserOpener for SystemBrowser {
    fn open(&self, url: &str) -> Result<(), String> {
        let (program, args) = opener_command(OpenerKind::host(), url)?;
        let mut child = Command::new(&program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("could not run {program}: {err}"))?;
        // Reaped on a thread of its own, so a finished opener is not left a zombie
        // and a slow one is not waited on.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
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
            opener_command(OpenerKind::MacOs, url).unwrap(),
            ("open".to_string(), vec![url.to_string()])
        );
        assert_eq!(
            opener_command(OpenerKind::Xdg, url).unwrap(),
            ("xdg-open".to_string(), vec![url.to_string()])
        );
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
            for kind in [OpenerKind::Windows, OpenerKind::MacOs, OpenerKind::Xdg] {
                assert!(opener_command(kind, bad).is_err(), "{bad:?} on {kind:?}");
            }
        }
        assert!(opener_command(OpenerKind::Xdg, "https://example.test/a").is_ok());
    }
}
