//! The kitty keyboard protocol on Unix: banto asks Windows Terminal for it, told
//! by `WT_SESSION`, so that Shift+Enter is not Enter's own byte, and every other
//! chord it then reports must do what its legacy byte does.
//!
//! The terminal is the driver, which writes either form. The pane's program is a
//! stand-in that shows, in hex, each read of its input. A few chords are sent both
//! ways through banto's real parser, so what is expected of the CSI u form is
//! what the legacy byte gave.
//!
//! Unix only: on Windows banto reads key records and asks for nothing.

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::driver::{Key, Place, Ui};
    use crate::env::{Agents, Sandbox};
    use crate::seed;

    const SESSION_ID: &str = "e2e00000-0000-4000-8000-000000000061";
    const TITLE: &str = "e2e kitty keys session 6161";
    const PUSH: &[u8] = b"\x1b[>5u";
    const POP: &[u8] = b"\x1b[<u";

    const STANDIN: &str = r#"#!/bin/sh
stty raw -echo
printf 'standin-ready\r\n'
n=0
while :; do
  hex=$(dd bs=64 count=1 2>/dev/null | od -An -tx1 | tr -d ' \n')
  n=$((n+1))
  printf 'read%d=%s;\r\n' "$n" "$hex"
done
"#;

    fn standin(sandbox: &Sandbox) -> PathBuf {
        let dir = sandbox.tmp().join("standin-agent");
        std::fs::create_dir_all(&dir).expect("create the stand-in's folder");
        let exe = dir.join("claude");
        std::fs::write(&exe, STANDIN).expect("write the stand-in");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))
            .expect("make the stand-in executable");
        exe
    }

    fn times(ui: &Ui, needle: &[u8]) -> usize {
        ui.received()
            .windows(needle.len())
            .filter(|window| *window == needle)
            .count()
    }

    /// The pane's next read of its input is `hex`.
    fn reads(ui: &mut Ui, n: &mut u32, sent: &[u8], hex: &str) {
        ui.send_bytes(sent);
        *n += 1;
        let line = format!("read{n}={hex};");
        ui.wait_for(&format!("{line} after {sent:?}"), |screen| {
            screen.contains(&line)
        });
    }

    #[test]
    fn in_windows_terminal_shift_enter_is_a_newline_and_every_chord_still_works() {
        let mut sandbox = Sandbox::new();
        sandbox.set_var("WT_SESSION", "e2e-windows-terminal");
        seed::claude_session(&sandbox, SESSION_ID, TITLE);
        let exe = standin(&sandbox);
        sandbox.set_agents(&Agents {
            listed: "claude",
            binaries: vec![("claude", exe)],
        });

        let mut ui = Ui::start(&sandbox);
        ui.wait_for("the session in the list", |screen| {
            Place::List.shown(screen) && screen.contains(TITLE)
        });
        assert_eq!(times(&ui, PUSH), 1, "the flags were not asked for");
        ui.press(Place::List, Key::Enter, "the stand-in's pane", |screen| {
            Place::Pane.shown(screen) && screen.contains("standin-ready")
        });

        let n = &mut 0;
        reads(&mut ui, n, b"\x1b[13;2u", "0a");
        reads(&mut ui, n, b"\r", "0d");
        for (legacy, reported, hex) in [
            (&b"\n"[..], &b"\x1b[13;5u"[..], "0a"),
            (b"\x08", b"\x1b[127;5u", "08"),
            (b"\x1f", b"\x1b[47;5u", "1f"),
            (b"\0", b"\x1b[50;5u", "00"),
            (b"\x1b", b"\x1b[51;5u", "1b"),
            (b"\x03", b"\x1b[99;5u", "03"),
        ] {
            reads(&mut ui, n, legacy, hex);
            reads(&mut ui, n, reported, hex);
        }
        // A code with no character, which the protocol keeps for a key: nothing
        // is written for it, so the next read is the next key's.
        ui.send_bytes(b"\x1b[57344u");
        ui.pump_for(Duration::from_millis(200));
        reads(&mut ui, n, b"x", "78");

        ui.send_bytes(b"\x1b[98;5u");
        ui.wait_for("the prefix armed by its CSI u form", |screen| {
            screen.contains("prefix: Esc cancel")
        });
        reads(&mut ui, n, b"b", "02");

        ui.press_when(
            "the pane",
            |screen| Place::Pane.shown(screen),
            Key::F(2),
            "the list",
            |screen| Place::List.shown(screen),
        );
        ui.quit_answering(Place::List, Key::Char('q'));
        ui.pump_for(Duration::from_millis(500));
        assert_eq!(times(&ui, POP), 1, "the flags were not given back once");
    }

    #[test]
    fn outside_windows_terminal_no_flags_are_asked_for() {
        let sandbox = Sandbox::new();
        let mut ui = Ui::start(&sandbox);
        ui.wait_for("the list", |screen| Place::List.shown(screen));
        ui.quit_answering(Place::List, Key::Char('q'));
        ui.pump_for(Duration::from_millis(500));
        assert_eq!(times(&ui, PUSH), 0);
        assert_eq!(times(&ui, POP), 0);
    }
}
