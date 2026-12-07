use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use termrock_core::event::Key;
use termrock_dialogs::leave::{KeyContext, LeaveKey, QuitKeys};

fn key(code: KeyCode, mods: KeyModifiers) -> Key {
    Key { code, mods }
}

#[test]
fn super_q_classifies_as_quit() {
    let keys = QuitKeys::DEFAULT;
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('q'), KeyModifiers::SUPER),
            KeyContext::default()
        ),
        Some(LeaveKey::Quit)
    );
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('Q'), KeyModifiers::SUPER),
            KeyContext::default()
        ),
        Some(LeaveKey::Quit)
    );
}

#[test]
fn ctrl_q_still_classifies_as_quit_and_plain_q_needs_no_text_focus() {
    let keys = QuitKeys::DEFAULT;
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('q'), KeyModifiers::CONTROL),
            KeyContext::default()
        ),
        Some(LeaveKey::Quit)
    );
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('x'), KeyModifiers::SUPER),
            KeyContext::default()
        ),
        None
    );
}

#[test]
fn super_q_is_disabled_when_cmd_q_is_off() {
    let keys = QuitKeys::DEFAULT.cmd_q(false);
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('q'), KeyModifiers::SUPER),
            KeyContext::default()
        ),
        None
    );
    // Ctrl+Q remains governed by its own flag.
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('q'), KeyModifiers::CONTROL),
            KeyContext::default()
        ),
        Some(LeaveKey::Quit)
    );
}

#[test]
fn super_q_is_disabled_when_all_quit_bindings_are_off() {
    let keys = QuitKeys {
        ctrl_c: false,
        ctrl_q: false,
        cmd_q: false,
        letter: None,
        esc_quits: false,
    };
    for mods in [KeyModifiers::SUPER, KeyModifiers::CONTROL] {
        assert_eq!(
            keys.classify(&key(KeyCode::Char('q'), mods), KeyContext::default()),
            None
        );
    }
    assert_eq!(
        keys.classify(
            &key(KeyCode::Char('q'), KeyModifiers::NONE),
            KeyContext::default()
        ),
        None
    );
}
