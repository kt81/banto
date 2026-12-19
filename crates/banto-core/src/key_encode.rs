//! Encode key events into the byte sequences a PTY child expects.

use crate::input::{KeyCode, KeyEvent};

/// Translate a key press into the bytes to write to the child's stdin. Returns
/// an empty vector for keys that produce no input (e.g. bare modifiers).
pub fn key_to_bytes(key: &KeyEvent) -> Vec<u8> {
    key_bytes(key, false)
}

fn key_bytes(key: &KeyEvent, win32_text: bool) -> Vec<u8> {
    let ctrl = key.modifiers.ctrl;
    let alt = key.modifiers.alt;
    let mut out = Vec::new();
    match key.code {
        KeyCode::Char(c) => {
            if ctrl {
                if let Some(b) = ctrl_byte(c) {
                    out.push(b);
                } else {
                    push_char(&mut out, c, win32_text);
                }
            } else {
                // A character written as win32 records carries no Alt: an ESC
                // before them would be a lone ESC of its own.
                if alt && !writes_as_win32(c, win32_text) {
                    out.push(0x1b);
                }
                push_char(&mut out, c, win32_text);
            }
        }
        // Shift alone sends LF, the byte Ctrl+J sends: Claude Code documents
        // Ctrl+J as its newline key on every terminal, and a Claude pane in
        // banto was confirmed on the operator's machine (2026-11-10) to take
        // a Ctrl+J LF as a newline. Shift+Enter used to send CR like any
        // Enter, so what the operator meant as a newline sent the message.
        KeyCode::Enter if key.modifiers.shift && !ctrl && !alt => out.push(b'\n'),
        // Alt without Ctrl sends ESC CR, with or without Shift: Ghostty 1.4.0
        // on macOS sends Option+Enter as ESC CR (raw byte dump, 2026-11-26) and
        // crossterm reads it as Enter+ALT, so a bare CR here submitted a Claude
        // prompt the operator meant as a newline. Claude Code documents
        // Option+Enter as a newline, and Codex's composer binds Alt+Enter to
        // one. ESC CR rather than LF because it is the bytes the terminal
        // itself sent for the key, so each agent's own documentation holds in
        // a pane. Every Enter with Ctrl stays CR: Ctrl+Enter is send-now to
        // Claude, and on Windows AltGr arrives as Ctrl+Alt, which must stay a
        // plain Enter.
        KeyCode::Enter if alt && !ctrl => out.extend_from_slice(b"\x1b\r"),
        KeyCode::Enter => out.push(b'\r'),
        KeyCode::Tab => out.push(b'\t'),
        KeyCode::BackTab => out.extend_from_slice(b"\x1b[Z"),
        // Alt without Ctrl sends ESC DEL, the bytes Ghostty 1.4.0 on macOS sends
        // for Option+Backspace (raw byte dump, 2026-11-26). Claude and Codex in a
        // pane delete a word on it; a bare DEL deleted one character. The Ctrl
        // rule is the Alt+Enter one above. Delete and Up/Down still drop Alt.
        KeyCode::Backspace if alt && !ctrl => out.extend_from_slice(b"\x1b\x7f"),
        KeyCode::Backspace => out.push(0x7f),
        KeyCode::Esc => out.push(0x1b),
        // Alt without Ctrl sends the xterm modified arrow, `ESC [ 1 ; 3 D` / `C`,
        // the bytes iTerm2 sends for Option+←/→ at its default settings (raw byte
        // dump, 2026-11-30); crossterm reads them as Left/Right+ALT, and a bare
        // `ESC [ D` moved a Claude or Codex cursor one character. Both agents
        // under ptydrv on macOS (Claude 2.1.332, Codex 0.172.0) took these bytes
        // as a word move, the same one `ESC b` / `ESC f` gives, which is what
        // Ghostty and Terminal.app send. The Ctrl rule is the Alt+Enter one
        // above, with Shift ignored as there; Ctrl+←/→ and the other arrows are
        // unchanged.
        KeyCode::Left if alt && !ctrl => out.extend_from_slice(b"\x1b[1;3D"),
        KeyCode::Right if alt && !ctrl => out.extend_from_slice(b"\x1b[1;3C"),
        KeyCode::Left => out.extend_from_slice(b"\x1b[D"),
        KeyCode::Right => out.extend_from_slice(b"\x1b[C"),
        KeyCode::Up => out.extend_from_slice(b"\x1b[A"),
        KeyCode::Down => out.extend_from_slice(b"\x1b[B"),
        KeyCode::Home => out.extend_from_slice(b"\x1b[H"),
        KeyCode::End => out.extend_from_slice(b"\x1b[F"),
        KeyCode::PageUp => out.extend_from_slice(b"\x1b[5~"),
        KeyCode::PageDown => out.extend_from_slice(b"\x1b[6~"),
        KeyCode::Delete => out.extend_from_slice(b"\x1b[3~"),
        KeyCode::Insert => out.extend_from_slice(b"\x1b[2~"),
        _ => {}
    }
    out
}

/// Whether a key submits the child's input, for the request watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEffect {
    Submits,
    Neutral,
}

fn input_effect(key: &KeyEvent) -> InputEffect {
    if key.code == KeyCode::Enter && key_to_bytes(key) == b"\r" {
        InputEffect::Submits
    } else {
        InputEffect::Neutral
    }
}

/// What banto writes into one pane as win32-input-mode records instead of bytes.
/// Each part needs the pane's ConPTY to have asked for that mode (`CSI ? 9001 h`)
/// and the pane to be known to run the product it is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaneInput {
    /// Shift+Enter and Ctrl+J, for Codex.
    pub win32_newlines: bool,
    /// Every character from U+0080 up, typed or pasted, for agy.
    pub win32_text: bool,
}

impl PaneInput {
    fn writes_win32(self) -> bool {
        self.win32_newlines || self.win32_text
    }
}

/// Encode a key for the pane `input` describes and classify its effect together.
pub fn key_to_encoded_input(key: &KeyEvent, input: PaneInput) -> (Vec<u8>, InputEffect) {
    if input.win32_newlines {
        let mods = key.modifiers;
        let bytes: Option<&[u8]> = match key.code {
            KeyCode::Enter if mods.shift && !mods.ctrl && !mods.alt => {
                Some(b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_")
            }
            KeyCode::Char('j' | 'J') if mods.ctrl && !mods.shift && !mods.alt => {
                Some(b"\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_")
            }
            _ => None,
        };
        if let Some(bytes) = bytes {
            return (bytes.to_vec(), InputEffect::Neutral);
        }
    }
    let bytes = key_bytes(key, input.win32_text);
    if input.writes_win32() {
        return (close_for_win32_input(key, bytes), input_effect(key));
    }
    (bytes, input_effect(key))
}

/// Pasted text for the pane `input` describes, each character written the way
/// the same character typed is.
pub fn text_to_bytes(text: &str, input: PaneInput) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        push_char(&mut out, c, input.win32_text);
    }
    out
}

fn writes_as_win32(c: char, win32_text: bool) -> bool {
    win32_text && !c.is_ascii()
}

/// The one place a character is written into a pane, typed or pasted, so that the
/// two cannot drift apart: an IME commit reaches the engine as a paste
/// (`paste_accum.rs` in the `banto` crate).
///
/// With `win32_text`, a character from U+0080 up is a win32 press carrying each
/// UTF-16 unit and a release carrying none. Written as UTF-8, ✗ × ・ — ⛰️ 🍎 € → ①
/// never reached agy 1.6.1 on Windows, typed into banto or written straight to
/// agy's ConPTY (a GitHub Windows Server 2025 runner, 2026-12-19); é あ 漢 ü did.
/// ConPTY turns those characters into Alt codes, whose character rides on the Alt
/// release alone after a press with character 0 (console input records, Windows 11
/// build 26300), and agy reads console input with ultraviolet, which in VT input
/// mode writes the character of each key press only. Written straight to agy's
/// ConPTY in this form, typed or inside a bracketed paste, all thirteen showed, one
/// each, and so they did typed into banto with this function; with the character on
/// the release as well, 🍎 came twice, since ultraviolet writes a surrogate pair
/// from releases too. Modifiers are dropped: Alt with such a character used to
/// reach a pane only as an ESC before its UTF-8, which would now be a lone ESC, and
/// Ctrl was not written for it before either (AltGr arrives as Ctrl+Alt).
///
/// Not needed once ConPTY stops turning characters into Alt codes, or ultraviolet
/// reads the character of a release.
fn push_char(out: &mut Vec<u8>, c: char, win32_text: bool) {
    if writes_as_win32(c, win32_text) {
        let mut units = [0u16; 2];
        for unit in c.encode_utf16(&mut units) {
            out.extend_from_slice(format!("\x1b[0;0;{unit};1;0;1_").as_bytes());
            out.extend_from_slice(b"\x1b[0;0;0;0;0;1_");
        }
    } else {
        push_utf8(out, c);
    }
}

/// Esc as a win32-input-mode key press and release, the release carrying the
/// character as the press does.
const WIN32_ESC: &[u8] = b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";

/// The bytes after an ESC that leave ConPTY's input parser inside a sequence:
/// DEL, and the introducers of CSI, OSC, SS3, DCS, SOS, PM and APC.
const HELD_AFTER_ESC: &[u8] = b"\x7f[]OPX^_";

/// ConPTY's input parser passes on a write that ends inside a sequence as keys only
/// until it has seen one win32-input-mode sequence; from then on it keeps that end
/// for the next write to complete (microsoft/terminal,
/// `StateMachine::ProcessString`). The Shift+Enter and Ctrl+J above and the
/// characters of an agy pane (`push_char`) are such sequences, so after the first
/// of them a lone ESC stayed in the pane's ConPTY until the next key, which then
/// arrived with Alt. With Codex 0.178.0 on Windows (2026-12-19), Esc closed its
/// command popup in 250 ms before a Shift+Enter and not within 1.5 s after one. ESC
/// followed by one of `HELD_AFTER_ESC` (Alt with Backspace or with one of those
/// characters) was held the same way, and after `]`, `P`, `X`, `^` or `_` the two
/// keys written next did not arrive. ESC followed by CR, a space, `!`, `/` or `x`
/// was passed on at once. A stand-in built on the bubbletea and bubbles that agy
/// 1.6.1 is built with deleted a word on ESC DEL, and after one character record
/// lost both keys. All of that was measured on Windows 11 build 26300; a GitHub
/// runner was measured for the lone ESC and ESC DEL only. There, in a banto pane
/// after the thirteen characters of `push_char` went as records, agy 1.6.1 deleted
/// nothing on ESC DEL and left its command popup open on a lone ESC (2026-12-19).
///
/// Such a key is written as a win32 press and release instead, chosen by its bytes
/// (Ctrl+[ is a lone ESC as well) and built from the key. Esc's form gave the same
/// console input records as a bare ESC before the first sequence, in both console
/// input modes; a release with character 0 gave a different release record. The Alt
/// keys' forms have no VK_MENU records, and no virtual-key code except Backspace's,
/// so their records are not the ones ConPTY makes from the VT bytes. Each was
/// followed, in both modes, by two keys that arrived when written and without
/// modifiers. A reader takes the same key from them: crossterm makes no event of a
/// VK_MENU record and takes the character of a record with no virtual-key code. In
/// VT input mode ConPTY gave the reader each press as VT presses (Esc's as an ESC,
/// Alt+Backspace's as ESC then DEL), which ultraviolet reads as the key, and the
/// release as it was written. These records and arrivals were measured on that
/// Windows build only. Codex 0.178.0 deleted a word on this Alt+Backspace the same
/// way before and after a Shift+Enter (the `codex_esc` scenario under
/// `crates/banto/tests/e2e`), and so did the stand-in above before and after a
/// character record, which also took Esc's form as Escape after one; agy 1.6.1 on
/// the runner deleted a word and closed its popup on these forms before and after
/// the thirteen. Wrapping the forms in VK_MENU records made crossterm's records
/// match, but in VT input mode the VK_MENU press arrives as a character 0, which
/// ultraviolet writes as NUL.
///
/// None of this is needed if ConPTY stops keeping a write's end once it has seen
/// win32-input-mode, or if banto stops writing win32-input-mode into Codex and agy
/// panes.
fn close_for_win32_input(key: &KeyEvent, bytes: Vec<u8>) -> Vec<u8> {
    if bytes == [0x1b] {
        return WIN32_ESC.to_vec();
    }
    let held = bytes.len() == 2 && bytes[0] == 0x1b && HELD_AFTER_ESC.contains(&bytes[1]);
    // LEFT_ALT_PRESSED and SHIFT_PRESSED. key_to_bytes gives these bytes only
    // for Alt without Ctrl.
    let mut state = 0;
    if key.modifiers.alt {
        state |= 0x02;
    }
    if key.modifiers.shift {
        state |= 0x10;
    }
    match key.code {
        KeyCode::Backspace if held => win32_press_release(8, 14, 8, state),
        KeyCode::Char(c) if held => win32_press_release(0, 0, u32::from(c), state),
        _ => bytes,
    }
}

fn win32_press_release(vk: u16, scan: u16, ch: u32, state: u8) -> Vec<u8> {
    format!("\x1b[{vk};{scan};{ch};1;{state};1_\x1b[{vk};{scan};{ch};0;{state};1_").into_bytes()
}

/// Normalize a pasted string's line endings for a PTY child: CRLF and a lone
/// LF both become a bare CR, matching what a real terminal delivers for
/// Enter (xterm-style paste normalization). Without this, a child that only
/// treats `\r` as "submit" would see `\n`-only lines as plain text instead of
/// line breaks — or vice versa, depending on the source of the paste.
pub fn normalize_paste_line_endings(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\r');
            }
            '\n' => out.push('\r'),
            other => out.push(other),
        }
    }
    out
}

/// Wrap already-normalized paste text in bracketed-paste markers (`ESC[200~`
/// / `ESC[201~`), so a child with bracketed paste mode enabled (DECSET 2004)
/// receives it as a single paste event end-to-end instead of a stream of
/// Enter keypresses submitting each line separately.
pub fn wrap_bracketed_paste(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(text);
    out.extend_from_slice(b"\x1b[201~");
    out
}

fn push_utf8(out: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

/// `PrefixKey::matches` reads this table as key identity, so what arms the
/// prefix and what prefix-prefix sends cannot drift apart.
pub(crate) fn ctrl_byte(c: char) -> Option<u8> {
    let upper = c.to_ascii_uppercase();
    if upper.is_ascii_alphabetic() {
        return Some((upper as u8) & 0x1f);
    }
    match c {
        ' ' | '@' => Some(0),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' => Some(0x1f),
        // Ctrl+-, Ctrl+Shift+/ and Ctrl+Shift+\ are 0x1f, 0x7f and 0x1c at a
        // terminal's baseline, and iTerm2 3.7.9 reports them as
        // `ESC[27;5;45~`, `ESC[27;6;63~` and `ESC[27;6;124~` under xterm's
        // modifyOtherKeys level 1 (measured on a US keyboard); Ghostty
        // 1.4.0 sends `ESC[45;5u` and `ESC[124;5u` unasked. Each arrives as the
        // character with Ctrl, so these arms keep the pane on the baseline byte.
        // Deliberately no arm for the rest of that table: Ctrl+, . ; = 1 9 0 had
        // the bare character at baseline, so the bare character is the right
        // answer here, and Ctrl+Shift+` has the bare 0x60, no control byte, where
        // terminals disagree. Completing the table would change those keys.
        '-' => Some(0x1f),
        '?' => Some(0x7f),
        '|' => Some(0x1c),
        // crossterm's Unix parser reads the bytes 0x1C..=0x1F as Ctrl+'4'..'7'
        // (xterm sends those same bytes for Ctrl+4..7), so a Ctrl+\ ] ^ _ pressed
        // on macOS or Linux arrives as a digit. Without these arms the Ctrl is
        // lost and the pane gets the bare digit.
        '4'..='7' => Some(0x1c + (c as u8 - b'4')),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn win32_codex_encoded_newlines_preserve_effect_and_other_keys() {
        use super::{InputEffect, input_effect, key_to_bytes, key_to_encoded_input};
        let shift_enter = KeyEvent::new(KeyCode::Enter, Modifiers::SHIFT);
        let ctrl_j = KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL);
        assert_eq!(
            key_to_encoded_input(&shift_enter, CODEX),
            (
                b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_".to_vec(),
                InputEffect::Neutral
            )
        );
        for c in ['j', 'J'] {
            let key = KeyEvent::new(KeyCode::Char(c), Modifiers::CONTROL);
            assert_eq!(
                key_to_encoded_input(&key, CODEX),
                (
                    b"\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_".to_vec(),
                    InputEffect::Neutral
                )
            );
        }
        for key in [
            shift_enter,
            ctrl_j,
            KeyEvent::new(KeyCode::Enter, Modifiers::NONE),
            KeyEvent::new(KeyCode::Char('x'), Modifiers::NONE),
        ] {
            assert_eq!(
                key_to_encoded_input(&key, PLAIN),
                (key_to_bytes(&key), input_effect(&key))
            );
        }
        let plain_enter = KeyEvent::new(KeyCode::Enter, Modifiers::NONE);
        assert_eq!(
            key_to_encoded_input(&plain_enter, CODEX),
            (b"\r".to_vec(), InputEffect::Submits)
        );
        for ctrl in [false, true] {
            for alt in [false, true] {
                for shift in [false, true] {
                    let mods = Modifiers { ctrl, alt, shift };
                    for code in [KeyCode::Enter, KeyCode::Char('j'), KeyCode::Char('J')] {
                        let key = KeyEvent::new(code, mods);
                        let special = (code == KeyCode::Enter && shift && !ctrl && !alt)
                            || (matches!(code, KeyCode::Char('j' | 'J')) && ctrl && !alt && !shift);
                        if !special {
                            assert_eq!(
                                key_to_encoded_input(&key, CODEX),
                                (key_to_bytes(&key), input_effect(&key)),
                                "{key:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    use crate::input::{KeyCode, KeyEvent, Modifiers};

    use super::{
        InputEffect, PaneInput, input_effect, key_to_bytes, normalize_paste_line_endings,
        wrap_bracketed_paste,
    };

    const PLAIN: PaneInput = PaneInput {
        win32_newlines: false,
        win32_text: false,
    };
    const CODEX: PaneInput = PaneInput {
        win32_newlines: true,
        win32_text: false,
    };
    const AGY: PaneInput = PaneInput {
        win32_newlines: false,
        win32_text: true,
    };

    fn all_modifiers() -> impl Iterator<Item = Modifiers> {
        (0..8u8).map(|bits| Modifiers {
            ctrl: bits & 1 != 0,
            alt: bits & 2 != 0,
            shift: bits & 4 != 0,
        })
    }

    fn bytes(code: KeyCode, mods: Modifiers) -> Vec<u8> {
        key_to_bytes(&KeyEvent::new(code, mods))
    }

    #[test]
    fn plain_chars_and_enter() {
        assert_eq!(bytes(KeyCode::Char('a'), Modifiers::NONE), b"a");
        assert_eq!(bytes(KeyCode::Enter, Modifiers::NONE), b"\r");
        assert_eq!(bytes(KeyCode::Backspace, Modifiers::NONE), vec![0x7f]);
    }

    #[test]
    fn an_alt_backspace_without_ctrl_is_escape_then_delete() {
        let alt_shift = Modifiers {
            ctrl: false,
            alt: true,
            shift: true,
        };
        for mods in [Modifiers::ALT, alt_shift] {
            assert_eq!(bytes(KeyCode::Backspace, mods), b"\x1b\x7f", "{mods:?}");
        }
    }

    #[test]
    fn any_other_backspace_is_a_bare_delete() {
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        for mods in [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::CONTROL,
            ctrl_alt,
        ] {
            assert_eq!(bytes(KeyCode::Backspace, mods), vec![0x7f], "{mods:?}");
        }
    }

    #[test]
    fn multibyte_char() {
        assert_eq!(bytes(KeyCode::Char('あ'), Modifiers::NONE), "あ".as_bytes());
    }

    #[test]
    fn ctrl_c_is_etx() {
        assert_eq!(bytes(KeyCode::Char('c'), Modifiers::CONTROL), vec![0x03]);
    }

    #[test]
    fn the_control_symbols_and_the_digits_crossterm_reads_them_as_send_the_same_bytes() {
        // The digits are how crossterm's Unix parser reports 0x1C..=0x1F;
        // Windows reports Ctrl+^ as Ctrl+Shift+'6'.
        for (symbol, digit, byte) in [
            ('\\', '4', 0x1c),
            (']', '5', 0x1d),
            ('^', '6', 0x1e),
            ('_', '7', 0x1f),
        ] {
            assert_eq!(bytes(KeyCode::Char(symbol), Modifiers::CONTROL), vec![byte]);
            assert_eq!(bytes(KeyCode::Char(digit), Modifiers::CONTROL), vec![byte]);
        }
        let ctrl_shift = Modifiers {
            ctrl: true,
            alt: false,
            shift: true,
        };
        assert_eq!(bytes(KeyCode::Char('6'), ctrl_shift), vec![0x1e]);
    }

    #[test]
    fn ctrl_minus_question_mark_and_pipe_send_the_bytes_a_terminal_sends_at_baseline() {
        let ctrl_shift = Modifiers {
            ctrl: true,
            alt: false,
            shift: true,
        };
        // `?` and `|` are the shifted characters of `/` and `\`; Shift must not
        // keep the control byte from being chosen.
        for (c, byte) in [('-', 0x1f), ('?', 0x7f), ('|', 0x1c)] {
            for mods in [Modifiers::CONTROL, ctrl_shift] {
                assert_eq!(bytes(KeyCode::Char(c), mods), vec![byte], "{c:?} {mods:?}");
            }
        }
        // Without Ctrl they stay characters.
        for c in ['-', '?', '|'] {
            assert_eq!(
                bytes(KeyCode::Char(c), Modifiers::NONE),
                c.to_string().into_bytes()
            );
        }
    }

    #[test]
    fn ctrl_with_a_character_that_has_no_control_byte_stays_that_character() {
        // The baseline of these under Ctrl is the bare character (iTerm2 3.7.9,
        // measured); `~` has no control byte either.
        for c in ['~', ',', '.', ';', '=', '1', '9', '0', '`'] {
            assert_eq!(
                bytes(KeyCode::Char(c), Modifiers::CONTROL),
                c.to_string().into_bytes(),
                "{c:?}"
            );
        }
    }

    #[test]
    fn a_digit_without_control_stays_a_digit() {
        for digit in ['3', '4', '5', '6', '7', '8'] {
            assert_eq!(
                bytes(KeyCode::Char(digit), Modifiers::NONE),
                digit.to_string().into_bytes()
            );
        }
        // Ctrl+3 and Ctrl+8 have no control byte here and keep the digit.
        assert_eq!(bytes(KeyCode::Char('3'), Modifiers::CONTROL), b"3");
        assert_eq!(bytes(KeyCode::Char('8'), Modifiers::CONTROL), b"8");
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(bytes(KeyCode::Char('x'), Modifiers::ALT), b"\x1bx");
    }

    #[test]
    fn arrows_are_csi() {
        assert_eq!(bytes(KeyCode::Up, Modifiers::NONE), b"\x1b[A");
        assert_eq!(bytes(KeyCode::Left, Modifiers::NONE), b"\x1b[D");
    }

    #[test]
    fn an_alt_left_or_right_without_ctrl_is_the_modified_arrow() {
        let alt_shift = Modifiers {
            ctrl: false,
            alt: true,
            shift: true,
        };
        for mods in [Modifiers::ALT, alt_shift] {
            assert_eq!(bytes(KeyCode::Left, mods), b"\x1b[1;3D", "{mods:?}");
            assert_eq!(bytes(KeyCode::Right, mods), b"\x1b[1;3C", "{mods:?}");
        }
    }

    #[test]
    fn any_other_left_or_right_is_the_plain_arrow() {
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        for mods in [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::CONTROL,
            ctrl_alt,
        ] {
            assert_eq!(bytes(KeyCode::Left, mods), b"\x1b[D", "{mods:?}");
            assert_eq!(bytes(KeyCode::Right, mods), b"\x1b[C", "{mods:?}");
        }
    }

    #[test]
    fn an_alt_up_down_delete_still_drop_the_alt() {
        for (code, plain) in [
            (KeyCode::Up, &b"\x1b[A"[..]),
            (KeyCode::Down, b"\x1b[B"),
            (KeyCode::Delete, b"\x1b[3~"),
        ] {
            assert_eq!(bytes(code, Modifiers::ALT), plain, "{code:?}");
        }
    }

    #[test]
    fn normalize_paste_line_endings_converts_crlf() {
        assert_eq!(normalize_paste_line_endings("a\r\nb"), "a\rb");
    }

    #[test]
    fn normalize_paste_line_endings_converts_a_lone_lf() {
        assert_eq!(normalize_paste_line_endings("a\nb"), "a\rb");
    }

    #[test]
    fn normalize_paste_line_endings_leaves_an_already_bare_cr_alone() {
        assert_eq!(normalize_paste_line_endings("a\rb"), "a\rb");
    }

    #[test]
    fn normalize_paste_line_endings_handles_a_mix() {
        assert_eq!(normalize_paste_line_endings("a\r\nb\nc\rd"), "a\rb\rc\rd");
    }

    #[test]
    fn normalize_paste_line_endings_leaves_text_without_newlines_untouched() {
        assert_eq!(
            normalize_paste_line_endings("no newlines here"),
            "no newlines here"
        );
    }

    #[test]
    fn wrap_bracketed_paste_frames_the_text_in_start_and_end_markers() {
        assert_eq!(
            wrap_bracketed_paste(b"hello"),
            b"\x1b[200~hello\x1b[201~".to_vec()
        );
    }

    #[test]
    fn an_enter_submits_exactly_when_it_is_sent_as_a_carriage_return() {
        let both = Modifiers {
            ctrl: true,
            alt: false,
            shift: true,
        };
        let alt_shift = Modifiers {
            ctrl: false,
            alt: true,
            shift: true,
        };
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        for (mods, submits) in [
            (Modifiers::NONE, true),
            (Modifiers::SHIFT, false),
            (Modifiers::ALT, false),
            (alt_shift, false),
            (Modifiers::CONTROL, true),
            (both, true),
            (ctrl_alt, true),
        ] {
            let key = KeyEvent::new(KeyCode::Enter, mods);
            let effect = input_effect(&key);
            assert_eq!(
                effect == InputEffect::Submits,
                key_to_bytes(&key) == b"\r",
                "{mods:?}: the classification follows the bytes"
            );
            assert_eq!(effect == InputEffect::Submits, submits, "{mods:?}");
        }
    }

    #[test]
    fn shift_enter_sends_a_line_feed_without_submitting() {
        let key = KeyEvent::new(KeyCode::Enter, Modifiers::SHIFT);
        assert_eq!(key_to_bytes(&key), b"\n");
        assert_eq!(input_effect(&key), InputEffect::Neutral);
    }

    #[test]
    fn shift_enter_sends_the_byte_ctrl_j_sends() {
        // The claim the encoding rests on: Claude's documented newline key.
        assert_eq!(
            bytes(KeyCode::Enter, Modifiers::SHIFT),
            bytes(KeyCode::Char('j'), Modifiers::CONTROL)
        );
    }

    #[test]
    fn a_ctrl_enter_is_the_same_bytes_as_a_plain_one() {
        // AltGr arrives as Ctrl+Alt on Windows, so Alt does not change that.
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        let ctrl_shift = Modifiers {
            ctrl: true,
            alt: false,
            shift: true,
        };
        for mods in [Modifiers::NONE, Modifiers::CONTROL, ctrl_alt, ctrl_shift] {
            assert_eq!(bytes(KeyCode::Enter, mods), b"\r", "{mods:?}");
        }
    }

    #[test]
    fn an_alt_enter_without_ctrl_is_escape_then_carriage_return() {
        let alt_shift = Modifiers {
            ctrl: false,
            alt: true,
            shift: true,
        };
        for mods in [Modifiers::ALT, alt_shift] {
            assert_eq!(bytes(KeyCode::Enter, mods), b"\x1b\r", "{mods:?}");
        }
    }

    #[test]
    fn keys_that_add_nothing_are_neutral() {
        for code in [
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Insert,
            KeyCode::Esc,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::F(5),
        ] {
            assert_eq!(
                input_effect(&KeyEvent::new(code, Modifiers::NONE)),
                InputEffect::Neutral,
                "{code:?}"
            );
        }
        assert_eq!(
            input_effect(&KeyEvent::new(KeyCode::Char('c'), Modifiers::CONTROL)),
            InputEffect::Neutral
        );
    }

    /// Whether ConPTY's input parser is still inside a sequence after `bytes`,
    /// which is what it keeps once it has seen win32-input-mode. Console input
    /// records (2026-12-19) showed which were kept: ESC alone, ESC ESC, and ESC
    /// followed by DEL, `[`, `]`, `O`, `P`, `X`, `^` or `_`. ESC followed by CR
    /// (Alt+Enter), a space, `!`, `/` or `x` was passed on. That other C0 bytes and
    /// printables after ESC are passed on too, and where a CSI, an SS3 or a
    /// string ends, comes from reading microsoft/terminal's state machine.
    fn ends_open(bytes: &[u8]) -> bool {
        #[derive(Clone, Copy, PartialEq)]
        enum State {
            Ground,
            Escape,
            Csi,
            Ss3,
            Osc,
            String,
        }
        let mut state = State::Ground;
        for &byte in bytes {
            state = match (state, byte) {
                (_, 0x1b) => State::Escape,
                (State::Ground, _) => State::Ground,
                (State::Escape, 0x7f) => State::Escape,
                (State::Escape, b'[') => State::Csi,
                (State::Escape, b'O') => State::Ss3,
                (State::Escape, b']') => State::Osc,
                (State::Escape, b'P' | b'X' | b'^' | b'_') => State::String,
                (State::Escape, _) => State::Ground,
                (State::Csi | State::Ss3, 0x40..=0x7e) => State::Ground,
                (State::Osc, 0x07) => State::Ground,
                (open, _) => open,
            };
        }
        state != State::Ground
    }

    #[test]
    fn the_parser_model_answers_as_the_records_did() {
        for kept in [
            &b"\x1b"[..],
            b"\x1b\x7f",
            b"\x1b[",
            b"\x1b]",
            b"\x1bO",
            b"\x1bP",
            b"\x1bX",
            b"\x1b^",
            b"\x1b_",
            b"\x1b\x1b",
        ] {
            assert!(ends_open(kept), "{kept:?}");
        }
        for passed in [
            &b"\x1bx"[..],
            b"\x1b\r",
            b"\x1b ",
            b"\x1b!",
            b"\x1b/",
            b"a",
            super::WIN32_ESC,
            b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_",
            b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_",
            b"\x1b[0;0;93;1;2;1_\x1b[0;0;93;0;2;1_",
        ] {
            assert!(!ends_open(passed), "{passed:?}");
        }
    }

    #[test]
    fn with_a_win32_gate_esc_and_ctrl_bracket_are_win32_records() {
        use super::{WIN32_ESC, key_to_encoded_input};
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        for key in [
            KeyEvent::new(KeyCode::Esc, Modifiers::NONE),
            KeyEvent::new(KeyCode::Esc, Modifiers::ALT),
            KeyEvent::new(KeyCode::Char('['), Modifiers::CONTROL),
            KeyEvent::new(KeyCode::Char('['), ctrl_alt),
        ] {
            for gate in [CODEX, AGY] {
                assert_eq!(
                    key_to_encoded_input(&key, gate),
                    (WIN32_ESC.to_vec(), InputEffect::Neutral),
                    "{key:?} {gate:?}"
                );
            }
            assert_eq!(
                key_to_encoded_input(&key, PLAIN),
                (vec![0x1b], InputEffect::Neutral),
                "{key:?}"
            );
        }
    }

    /// Every key banto encodes, under each of the eight modifier sets. Without a
    /// win32 gate, the keys that end open are a lone ESC and ESC followed by each of
    /// `HELD_AFTER_ESC`; with either, none is.
    #[test]
    fn with_a_win32_gate_no_key_ends_open() {
        use super::{HELD_AFTER_ESC, key_to_encoded_input};
        let mut codes = vec![
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Insert,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::F(1),
            KeyCode::F(12),
        ];
        codes.extend((0x20u8..=0x7e).map(|byte| KeyCode::Char(byte as char)));
        codes.extend(['é', 'ü', 'あ', '漢', '→', '①', '🍎'].map(KeyCode::Char));
        let mut open_without_gate = Vec::new();
        for code in codes {
            for mods in all_modifiers() {
                let key = KeyEvent::new(code, mods);
                for gate in [CODEX, AGY] {
                    let (gated, _) = key_to_encoded_input(&key, gate);
                    assert!(
                        !ends_open(&gated),
                        "{key:?} {gate:?} ends open as {gated:?}"
                    );
                }
                let (bytes, _) = key_to_encoded_input(&key, PLAIN);
                if ends_open(&bytes) {
                    open_without_gate.push(bytes);
                }
            }
        }
        open_without_gate.sort_unstable();
        open_without_gate.dedup();
        let mut expected = vec![vec![0x1b]];
        expected.extend(HELD_AFTER_ESC.iter().map(|&after| vec![0x1b, after]));
        expected.sort_unstable();
        assert_eq!(open_without_gate, expected);
    }

    #[test]
    fn with_a_win32_gate_held_alt_keys_are_win32_records_without_alt_records() {
        use super::key_to_encoded_input;
        let alt_shift = Modifiers {
            ctrl: false,
            alt: true,
            shift: true,
        };
        for (key, bytes, form) in [
            (
                KeyEvent::new(KeyCode::Backspace, Modifiers::ALT),
                &b"\x1b\x7f"[..],
                &b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"[..],
            ),
            (
                KeyEvent::new(KeyCode::Backspace, alt_shift),
                b"\x1b\x7f",
                b"\x1b[8;14;8;1;18;1_\x1b[8;14;8;0;18;1_",
            ),
            (
                KeyEvent::new(KeyCode::Char('['), Modifiers::ALT),
                b"\x1b[",
                b"\x1b[0;0;91;1;2;1_\x1b[0;0;91;0;2;1_",
            ),
            (
                KeyEvent::new(KeyCode::Char('O'), alt_shift),
                b"\x1bO",
                b"\x1b[0;0;79;1;18;1_\x1b[0;0;79;0;18;1_",
            ),
            (
                KeyEvent::new(KeyCode::Char('_'), Modifiers::ALT),
                b"\x1b_",
                b"\x1b[0;0;95;1;2;1_\x1b[0;0;95;0;2;1_",
            ),
        ] {
            for gate in [CODEX, AGY] {
                assert_eq!(
                    key_to_encoded_input(&key, gate),
                    (form.to_vec(), input_effect(&key)),
                    "{key:?} {gate:?}"
                );
            }
            assert_eq!(
                key_to_encoded_input(&key, PLAIN),
                (bytes.to_vec(), input_effect(&key)),
                "{key:?}"
            );
        }
    }

    #[test]
    fn with_the_agy_gate_a_character_from_u0080_is_a_press_per_unit_and_a_bare_release() {
        use super::key_to_encoded_input;
        for (c, form) in [
            ('\u{80}', &b"\x1b[0;0;128;1;0;1_\x1b[0;0;0;0;0;1_"[..]),
            ('é', b"\x1b[0;0;233;1;0;1_\x1b[0;0;0;0;0;1_"),
            ('✗', b"\x1b[0;0;10007;1;0;1_\x1b[0;0;0;0;0;1_"),
            ('€', b"\x1b[0;0;8364;1;0;1_\x1b[0;0;0;0;0;1_"),
            (
                '🍎',
                b"\x1b[0;0;55356;1;0;1_\x1b[0;0;0;0;0;1_\x1b[0;0;57166;1;0;1_\x1b[0;0;0;0;0;1_",
            ),
        ] {
            for mods in all_modifiers() {
                let key = KeyEvent::new(KeyCode::Char(c), mods);
                assert_eq!(
                    key_to_encoded_input(&key, AGY),
                    (form.to_vec(), InputEffect::Neutral),
                    "{key:?}"
                );
                for gate in [PLAIN, CODEX] {
                    assert_eq!(
                        key_to_encoded_input(&key, gate),
                        (key_to_bytes(&key), InputEffect::Neutral),
                        "{key:?} {gate:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn with_the_agy_gate_an_ascii_key_outside_the_held_ones_keeps_its_bytes() {
        use super::{HELD_AFTER_ESC, key_to_encoded_input};
        let mut codes = vec![KeyCode::Enter, KeyCode::Tab, KeyCode::Left, KeyCode::Delete];
        codes.extend((0x20u8..=0x7e).map(|byte| KeyCode::Char(byte as char)));
        for code in codes {
            for mods in all_modifiers() {
                let key = KeyEvent::new(code, mods);
                let bytes = key_to_bytes(&key);
                let held = bytes == [0x1b]
                    || (bytes.len() == 2 && bytes[0] == 0x1b && HELD_AFTER_ESC.contains(&bytes[1]));
                if !held {
                    assert_eq!(
                        key_to_encoded_input(&key, AGY),
                        (bytes, input_effect(&key)),
                        "{key:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn pasted_text_takes_the_typed_characters_encoding() {
        use super::{key_to_encoded_input, text_to_bytes};
        let text = "a\u{2192}\rb\u{1f34e}\u{26f0}\u{fe0f}~";
        let mut typed = Vec::new();
        for c in text.chars() {
            let key = KeyEvent::new(KeyCode::Char(c), Modifiers::NONE);
            typed.extend(key_to_encoded_input(&key, AGY).0);
        }
        // CR is a Char only here; as a key it is Enter, whose byte is the same.
        assert_eq!(text_to_bytes(text, AGY), typed);
        assert_eq!(
            text_to_bytes(text, AGY),
            [
                &b"a"[..],
                b"\x1b[0;0;8594;1;0;1_\x1b[0;0;0;0;0;1_",
                b"\rb",
                b"\x1b[0;0;55356;1;0;1_\x1b[0;0;0;0;0;1_",
                b"\x1b[0;0;57166;1;0;1_\x1b[0;0;0;0;0;1_",
                b"\x1b[0;0;9968;1;0;1_\x1b[0;0;0;0;0;1_",
                b"\x1b[0;0;65039;1;0;1_\x1b[0;0;0;0;0;1_",
                b"~",
            ]
            .concat()
        );
        for gate in [PLAIN, CODEX] {
            assert_eq!(text_to_bytes(text, gate), text.as_bytes(), "{gate:?}");
        }
    }
}
