use super::*;

#[test]
#[allow(clippy::disallowed_methods)]
fn negotiated_codex_shift_enter_is_a_newline_record() {
    let now = Instant::now();
    let pane = SessionKey::from_id("synthetic");
    let row = SessionRow {
        id: "synthetic".into(),
        agent: AgentKind::Codex,
        title: None,
        cwd: None,
        dialog_open: false,
        activity: Activity::Alive,
        is_agent: false,
        preview: None,
        mtime: std::time::SystemTime::UNIX_EPOCH,
        size: 0,
        source_archived: false,
        archived: false,
    };
    let mut app = App::new(vec![row]);
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut screen = crate::screen::Screen::new(24, 80);
    screen.process(b"\x1b[?9001h");
    state.screens.insert(pane.clone(), screen);
    state.stage = Stage::Solo(pane.clone());
    state.focus = Focus::Pane;
    let cmds = update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::Input(InputEvent::Key(KeyEvent::new(
            KeyCode::Enter,
            Modifiers::SHIFT,
        ))),
        now,
    );
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::WritePty { key, bytes } if key == &pane && bytes == b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_")), "{cmds:?}");
}

#[allow(clippy::disallowed_methods)]
fn fresh(agent: Option<AgentKind>, mode: bool) -> (EmporiumState, App, SessionKey, Instant) {
    let now = Instant::now();
    let key = SessionKey::new_worker(7, "worker-1");
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(Vec::new());
    state.pending_opens.insert(key.clone(), PendingOpen::Solo);
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::Spawned {
            key: key.clone(),
            agent,
        },
        now,
    );
    if mode {
        update(
            &mut state,
            &mut app,
            &BrigadeConfig::default(),
            Event::PtyOutput {
                key: key.clone(),
                chunk: b"\x1b[?9001h".to_vec(),
            },
            now,
        );
    }
    (state, app, key, now)
}

fn send_key(state: &mut EmporiumState, app: &mut App, key: KeyEvent, now: Instant) -> Vec<u8> {
    let cmds = update(
        state,
        app,
        &BrigadeConfig::default(),
        Event::Input(InputEvent::Key(key)),
        now,
    );
    cmds.into_iter()
        .find_map(|cmd| match cmd {
            Cmd::WritePty { bytes, .. } => Some(bytes),
            _ => None,
        })
        .unwrap()
}

#[test]
fn fresh_codex_before_discovery_encodes_ctrl_j() {
    let (mut state, mut app, _pane, now) = fresh(Some(AgentKind::Codex), true);
    let ctrl_j = KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL);
    assert_eq!(
        send_key(&mut state, &mut app, ctrl_j, now),
        b"\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_"
    );

    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Enter, Modifiers::NONE),
            now
        ),
        b"\r"
    );
}

#[test]
fn unknown_claude_disabled_and_conflicting_agent_keep_legacy_input() {
    for (agent, mode) in [
        (None, true),
        (Some(AgentKind::ClaudeCode), true),
        (Some(AgentKind::Codex), false),
    ] {
        let (mut state, mut app, _pane, now) = fresh(agent, mode);
        assert_eq!(
            send_key(
                &mut state,
                &mut app,
                KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL),
                now
            ),
            b"\n"
        );
    }
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Codex), true);
    state.member_brigades.insert(pane.clone(), 7);
    state.member_tokens.insert(pane.clone(), "worker-1".into());
    state.member_facts.insert(
        (7, "worker-1".into()),
        MemberFacts {
            agent: Some(AgentKind::ClaudeCode),
            inbound: None,
            live: None,
        },
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Enter, Modifiers::SHIFT),
            now
        ),
        b"\n"
    );
}

#[test]
fn literal_prefix_uses_the_same_encoding() {
    let (mut state, mut app, _pane, now) = fresh(Some(AgentKind::Codex), true);
    state.prefix = PrefixKey::parse("C-j");
    let key = KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL);
    let first = update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::Input(InputEvent::Key(key)),
        now,
    );
    assert!(!first.iter().any(|cmd| matches!(cmd, Cmd::WritePty { .. })));
    assert_eq!(
        send_key(&mut state, &mut app, key, now),
        b"\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_"
    );
}

#[test]
fn launch_identity_follows_rekey_and_is_forgotten_on_new_spawn() {
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Codex), true);
    let renamed = SessionKey::from_id("discovered");
    assert!(state.rekey_pane_state(&pane, &renamed));
    assert!(state.pane_input(&app, &renamed).win32_newlines);
    state
        .pending_opens
        .insert(renamed.clone(), PendingOpen::Solo);
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::Spawned {
            key: renamed.clone(),
            agent: Some(AgentKind::ClaudeCode),
        },
        now,
    );
    state
        .screens
        .get_mut(&renamed)
        .unwrap()
        .process(b"\x1b[?9001h");
    assert_eq!(state.pane_input(&app, &renamed), PaneInput::default());
}

#[test]
fn mode_disable_immediately_restores_legacy_keyboard_encoding() {
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Codex), true);
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::PtyOutput {
            key: pane,
            chunk: b"\x1b[?9001l".to_vec(),
        },
        now,
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL),
            now
        ),
        b"\n"
    );
}

#[test]
fn exit_and_lost_output_forget_launched_agent() {
    for lost in [false, true] {
        let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Codex), true);
        let event = if lost {
            Event::PtyOutputLost { key: pane.clone() }
        } else {
            Event::PtyExited {
                key: pane.clone(),
                reason: None,
            }
        };
        update(&mut state, &mut app, &BrigadeConfig::default(), event, now);
        assert!(!state.launch_agents.contains_key(&pane));
    }
}

#[test]
fn negotiated_codex_esc_and_alt_backspace_are_win32_records() {
    let (mut state, mut app, _pane, now) = fresh(Some(AgentKind::Codex), true);
    for key in [
        KeyEvent::new(KeyCode::Esc, Modifiers::NONE),
        KeyEvent::new(KeyCode::Char('['), Modifiers::CONTROL),
    ] {
        assert_eq!(
            send_key(&mut state, &mut app, key, now),
            b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_",
            "{key:?}"
        );
    }
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Backspace, Modifiers::ALT),
            now
        ),
        b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"
    );
}

#[test]
fn esc_and_alt_backspace_stay_bytes_outside_a_negotiated_codex_pane() {
    let esc = KeyEvent::new(KeyCode::Esc, Modifiers::NONE);
    let alt_backspace = KeyEvent::new(KeyCode::Backspace, Modifiers::ALT);
    for (agent, mode) in [
        (None, true),
        (Some(AgentKind::ClaudeCode), true),
        (Some(AgentKind::Codex), false),
    ] {
        let (mut state, mut app, _pane, now) = fresh(agent, mode);
        assert_eq!(
            send_key(&mut state, &mut app, esc, now),
            [0x1b],
            "{agent:?} {mode}"
        );
        assert_eq!(
            send_key(&mut state, &mut app, alt_backspace, now),
            b"\x1b\x7f",
            "{agent:?} {mode}"
        );
    }
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Codex), true);
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::PtyOutput {
            key: pane,
            chunk: b"\x1b[?9001l".to_vec(),
        },
        now,
    );
    assert_eq!(send_key(&mut state, &mut app, esc, now), [0x1b]);
    assert_eq!(
        send_key(&mut state, &mut app, alt_backspace, now),
        b"\x1b\x7f"
    );
}

fn paste(state: &mut EmporiumState, app: &mut App, text: &str, now: Instant) -> Vec<Vec<u8>> {
    let cmds = update(
        state,
        app,
        &BrigadeConfig::default(),
        Event::Input(InputEvent::Paste(text.to_string())),
        now,
    );
    cmds.into_iter()
        .filter_map(|cmd| match cmd {
            Cmd::WritePty { bytes, .. } => Some(bytes),
            _ => None,
        })
        .collect()
}

fn turn_on_bracketed_paste(
    state: &mut EmporiumState,
    app: &mut App,
    pane: &SessionKey,
    now: Instant,
) {
    update(
        state,
        app,
        &BrigadeConfig::default(),
        Event::PtyOutput {
            key: pane.clone(),
            chunk: b"\x1b[?2004h".to_vec(),
        },
        now,
    );
}

/// The text an agy pane's ConPTY reads from `bytes`: ASCII bytes as they are, and
/// each win32 press as its UTF-16 unit. Panics on any other byte or record, and on
/// a press without the bare release right after it.
fn read_win32_text(bytes: &[u8]) -> String {
    const RELEASE: &[u8] = b"\x1b[0;0;0;0;0;1_";
    let mut units = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"\x1b[0;0;") {
            let end = at + bytes[at..].iter().position(|&b| b == b'_').unwrap();
            let fields: Vec<u32> = std::str::from_utf8(&bytes[at + 2..end])
                .unwrap()
                .split(';')
                .map(|field| field.parse().unwrap())
                .collect();
            assert_eq!(fields[..2], [0, 0]);
            assert_eq!(fields[3..], [1, 0, 1], "not a press: {fields:?}");
            units.push(u16::try_from(fields[2]).unwrap());
            assert!(bytes[end + 1..].starts_with(RELEASE), "no release at {at}");
            at = end + 1 + RELEASE.len();
        } else {
            assert!(bytes[at].is_ascii(), "a raw byte {:#x} at {at}", bytes[at]);
            units.push(u16::from(bytes[at]));
            at += 1;
        }
    }
    String::from_utf16(&units).unwrap()
}

#[test]
fn negotiated_agy_types_and_pastes_non_ascii_as_win32_records() {
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Agy), true);
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Char('\u{2192}'), Modifiers::NONE),
            now
        ),
        b"\x1b[0;0;8594;1;0;1_\x1b[0;0;0;0;0;1_"
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(
                KeyCode::Char('\u{20ac}'),
                Modifiers {
                    ctrl: true,
                    alt: true,
                    shift: false,
                }
            ),
            now
        ),
        b"\x1b[0;0;8364;1;0;1_\x1b[0;0;0;0;0;1_"
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE),
            now
        ),
        b"a"
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Esc, Modifiers::NONE),
            now
        ),
        b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_"
    );
    assert_eq!(
        send_key(
            &mut state,
            &mut app,
            KeyEvent::new(KeyCode::Backspace, Modifiers::ALT),
            now
        ),
        b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"
    );
    let written = [&b"x"[..], b"\x1b[0;0;8594;1;0;1_\x1b[0;0;0;0;0;1_", b"\ry"].concat();
    assert_eq!(
        paste(&mut state, &mut app, "x\u{2192}\ny", now),
        std::slice::from_ref(&written)
    );
    turn_on_bracketed_paste(&mut state, &mut app, &pane, now);
    assert_eq!(
        paste(&mut state, &mut app, "x\u{2192}\ny", now),
        [[&b"\x1b[200~"[..], &written, b"\x1b[201~"].concat()]
    );
}

#[test]
fn non_ascii_stays_utf8_outside_a_negotiated_agy_pane() {
    let arrow = KeyEvent::new(KeyCode::Char('\u{2192}'), Modifiers::NONE);
    let mut cases = Vec::new();
    for (agent, mode) in [
        (None, true),
        (Some(AgentKind::ClaudeCode), true),
        (Some(AgentKind::Codex), true),
        (Some(AgentKind::Agy), false),
    ] {
        cases.push((fresh(agent, mode), format!("{agent:?} {mode}")));
    }
    let (mut state, app, pane, now) = fresh(Some(AgentKind::Agy), true);
    state.member_brigades.insert(pane.clone(), 7);
    state.member_tokens.insert(pane.clone(), "worker-1".into());
    state.member_facts.insert(
        (7, "worker-1".into()),
        MemberFacts {
            agent: Some(AgentKind::Codex),
            inbound: None,
            live: None,
        },
    );
    cases.push((
        (state, app, pane, now),
        "agy launched, a Codex member".into(),
    ));
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Agy), true);
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::PtyOutput {
            key: pane.clone(),
            chunk: b"\x1b[?9001l".to_vec(),
        },
        now,
    );
    cases.push(((state, app, pane, now), "agy after 9001l".into()));
    for ((mut state, mut app, _pane, now), label) in cases {
        assert_eq!(
            send_key(&mut state, &mut app, arrow, now),
            "\u{2192}".as_bytes(),
            "{label}"
        );
        assert_eq!(
            paste(&mut state, &mut app, "x\u{2192}\ny", now),
            ["x\u{2192}\ry".as_bytes().to_vec()],
            "{label}"
        );
    }
}

/// Each character from U+0080 up grows to two records, some 30 bytes: a paste of
/// thousands of them is still one write, and reads back as the text that was
/// pasted.
#[test]
fn a_paste_of_thousands_of_characters_into_agy_is_one_write_that_reads_back_whole() {
    let (mut state, mut app, pane, now) = fresh(Some(AgentKind::Agy), true);
    turn_on_bracketed_paste(&mut state, &mut app, &pane, now);
    let symbols = [
        "\u{2717}",
        "\u{00d7}",
        "\u{30fb}",
        "\u{2014}",
        "\u{26f0}\u{fe0f}",
        "\u{1f34e}",
        "\u{00e9}",
        "\u{3042}",
        "\u{6f22}",
        "\u{20ac}",
        "\u{00fc}",
        "\u{2192}",
        "\u{2460}",
        "ab",
        "\n",
    ];
    let mut text = String::new();
    while text.chars().count() < 6000 {
        for symbol in symbols {
            text.push_str(symbol);
        }
    }
    let writes = paste(&mut state, &mut app, &text, now);
    assert_eq!(writes.len(), 1);
    let bytes = &writes[0];
    assert!(bytes.len() > 150_000, "{}", bytes.len());
    let inner = bytes
        .strip_prefix(b"\x1b[200~")
        .and_then(|rest| rest.strip_suffix(b"\x1b[201~"))
        .unwrap();
    assert_eq!(read_win32_text(inner), text.replace('\n', "\r"));
}
