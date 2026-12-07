use super::*;
use jackin_console::app::App;
use jackin_console::usage_connections::{
    BoardEdit, BoardMetric, BoardProvider, BoardSettings, PRODUCTS, UsageBoard,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};
use ratatui::layout::Position;
use termrock::core::event::{Input, Key, Mouse, MouseKind};
use termrock::runtime::Application;

struct Flow {
    app: App,
    backend: Arc<Boundary>,
    size: (u16, u16),
}

impl Flow {
    fn new(size: (u16, u16)) -> Self {
        let (mut app, backend) = accounts_with_usage();
        let requests = std::mem::take(&mut *backend.pending.lock().unwrap());
        if let Some((ticket, UsageAction::List)) = requests.last() {
            app.deliver(&Msg::UsageConnection {
                ticket: *ticket,
                update: UsageUpdate::Accounts(vec![]),
            });
        }
        let mut flow = Self { app, backend, size };
        flow.shown();
        flow
    }

    fn shown(&mut self) -> String {
        screen_at(&mut self.app, self.size.0, self.size.1)
    }

    fn key(&mut self, code: KeyCode) {
        Application::handle(
            &mut self.app,
            Input::Key(Key {
                code,
                mods: KeyModifiers::NONE,
            }),
        );
        self.shown();
    }

    fn focus(&mut self, id: WidgetId) {
        for _ in 0..32 {
            if self.app.shell.focus.current() == Some(id) {
                return;
            }
            self.key(KeyCode::Tab);
        }
        panic!("unreachable {id:?}\n{}", self.shown());
    }

    fn action(&mut self, name: &str) {
        self.focus(WidgetId::of("accounts.usage_connection").sub(name));
        self.key(KeyCode::Enter);
    }

    fn board_action(&mut self, name: &str) {
        self.focus(WidgetId::of("usage.connected_board").sub(name));
        self.key(KeyCode::Enter);
    }

    fn click(&mut self, label: &str) {
        let shown = self.shown();
        let (row, line) = shown
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(label))
            .unwrap_or_else(|| panic!("missing {label}\n{shown}"));
        let col = line[..line.find(label).unwrap()].chars().count() + 1;
        for kind in [MouseKind::Down, MouseKind::Up] {
            Application::handle(
                &mut self.app,
                Input::Mouse(Mouse::new(kind, Position::new(col as u16, row as u16))),
            );
            self.shown();
        }
    }

    fn click_id(&mut self, id: WidgetId) {
        let rect = self
            .app
            .shell
            .hits
            .area_of(id)
            .unwrap_or_else(|| panic!("missing hit {id:?}"));
        let position = Position::new(rect.x + rect.width / 2, rect.y);
        for kind in [MouseKind::Down, MouseKind::Up] {
            Application::handle(&mut self.app, Input::Mouse(Mouse::new(kind, position)));
            self.shown();
        }
    }

    fn choose_mouse(&mut self, index: usize) {
        let id = WidgetId::of("accounts.usage_connection").sub("provider");
        self.click_id(id);
        let names = PRODUCTS.map(|(_, label)| label);
        let select = termrock::widgets::select::Select::new(id, "Provider", &names, 0);
        for _ in 0..16 {
            if self
                .app
                .shell
                .hits
                .area_of(select.option_id(index))
                .is_some()
            {
                self.click_id(select.option_id(index));
                return;
            }
            let rect = (0..PRODUCTS.len())
                .find_map(|row| self.app.shell.hits.area_of(select.option_id(row)))
                .expect("popup rows");
            Application::handle(
                &mut self.app,
                Input::Mouse(Mouse::new(
                    MouseKind::WheelDown,
                    Position::new(rect.x + 1, rect.y),
                )),
            );
            self.shown();
        }
        panic!("provider row not reachable by mouse");
    }

    fn choose(&mut self, field: &str, index: usize) {
        self.focus(WidgetId::of("accounts.usage_connection").sub(field));
        self.key(KeyCode::Enter);
        self.key(KeyCode::Home);
        for _ in 0..index {
            self.key(KeyCode::Down);
        }
        self.key(KeyCode::Enter);
    }

    fn next(&self) -> (Ticket, UsageAction) {
        let mut requests = self.backend.pending.lock().unwrap();
        assert!(!requests.is_empty(), "no request");
        requests.remove(0)
    }

    fn deliver(&mut self, ticket: Ticket, update: UsageUpdate) {
        self.app.deliver(&Msg::UsageConnection { ticket, update });
        self.shown();
    }

    fn capture(&mut self, name: &str) {
        let Some(directory) = std::env::var_os("JACKIN_UI_EVIDENCE_DIR") else {
            return;
        };
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let name = format!("{name}-{}x{}", self.size.0, self.size.1);
        std::fs::write(directory.join(format!("{name}.txt")), self.shown()).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(self.size.0, self.size.1)).unwrap();
        terminal
            .draw(|frame| Application::render(&mut self.app, frame))
            .unwrap();
        evidence::save(
            terminal.backend().buffer(),
            &directory.join(format!("{name}.png")),
            &name,
        );
    }
}

fn entry(provider: &str, label: &str) -> UsageEntry {
    UsageEntry {
        id: format!("fixture-{provider}"),
        provider: provider.into(),
        label: label.into(),
        summary: Box::default(),
        details: vec!["Session · 65% remaining · resets in 58m".into()],
        resets: vec![],
        hub: None,
        region: None,
        device_login: false,
        linked_profiles: vec![],
    }
}

#[test]
fn every_provider_is_choosable_by_keyboard_and_mouse_at_both_sizes() {
    for size in [(140, 40), (80, 24)] {
        for mouse in [false, true] {
            for (index, (provider, label)) in PRODUCTS.into_iter().enumerate() {
                let mut flow = Flow::new(size);
                if mouse {
                    if size.0 < 100 {
                        flow.key(KeyCode::Tab);
                    }
                    flow.click("Connect…");
                } else {
                    flow.key(KeyCode::Char('n'));
                }
                if mouse {
                    flow.choose_mouse(index);
                } else {
                    flow.choose("provider", index);
                }
                let shown = flow.shown();
                assert!(shown.contains(label), "{shown}");
                assert_eq!(
                    shown.contains("Anthropic subscription"),
                    provider == "claude",
                    "{shown}"
                );
                assert_eq!(
                    shown.contains("Sign-in method"),
                    matches!(provider, "kimi" | "minimax"),
                    "{provider}\n{shown}"
                );
                assert_eq!(
                    shown.contains("MiMo product / cluster"),
                    provider == "mimo",
                    "{shown}"
                );
                if !mouse {
                    flow.capture(&format!("choose-{provider}"));
                }
                if mouse {
                    flow.click("Continue");
                } else {
                    flow.action("save");
                }
                let (ticket, action) = flow.next();
                assert!(
                    matches!(action, UsageAction::Begin(choice) if choice.provider == provider),
                    "{provider}"
                );
                let (prompt, expected) = match provider {
                    "claude" | "codex" => (
                        UsageUpdate::Browser {
                            url: "https://example.test/sign-in".into(),
                            accepts_paste: true,
                        },
                        "Browser sign-in",
                    ),
                    "grok" | "muse" | "opencode" => (
                        UsageUpdate::Device {
                            url: "https://example.test/device".into(),
                            code: "FIXT-1234".into(),
                        },
                        "Device sign-in",
                    ),
                    "antigravity" => (
                        UsageUpdate::AntigravityStatusLine {
                            command: "agy --settings fixture".into(),
                        },
                        "Copy command",
                    ),
                    "gemini" => (
                        UsageUpdate::Field {
                            label: "Desktop OAuth client ID".into(),
                            optional: false,
                            masked: false,
                        },
                        "Desktop OAuth client ID",
                    ),
                    _ => (
                        UsageUpdate::Key {
                            url: format!("https://example.test/{provider}/keys"),
                        },
                        "API key",
                    ),
                };
                flow.deliver(ticket, prompt);
                let shown = flow.shown();
                assert!(shown.contains(expected), "{shown}");
                if !mouse {
                    flow.capture(&format!("prompt-{provider}"));
                }
                flow.action("back");
                assert!(matches!(flow.next().1, UsageAction::Cancel));
                assert!(flow.shown().contains(label), "Back lost {provider}");
                flow.key(KeyCode::Esc);
                assert!(matches!(flow.next().1, UsageAction::Cancel));
                assert!(!flow.shown().contains("Continue"));
            }
        }
    }
}

#[test]
fn prompt_modes_mask_credentials_and_cancel_without_accepting_late_replies() {
    for size in [(140, 40), (80, 24)] {
        for (name, update, expected) in [
            (
                "browser-paste",
                UsageUpdate::Browser {
                    url: "https://example.test/oauth".into(),
                    accepts_paste: true,
                },
                "authorization response",
            ),
            (
                "browser-wait",
                UsageUpdate::Browser {
                    url: "https://example.test/oauth".into(),
                    accepts_paste: false,
                },
                "Finish signing in",
            ),
            (
                "device",
                UsageUpdate::Device {
                    url: "https://example.test/device".into(),
                    code: "FIXT-1234".into(),
                },
                "FIXT-1234",
            ),
            (
                "antigravity-wait",
                UsageUpdate::AntigravityStatusLine {
                    command: "agy --settings fixture".into(),
                },
                "agy --settings fixture",
            ),
            (
                "field-optional",
                UsageUpdate::Field {
                    label: "Workspace token".into(),
                    optional: true,
                    masked: true,
                },
                "optional",
            ),
            (
                "workspaces",
                UsageUpdate::Workspaces(vec![
                    "Fixture workspace one".into(),
                    "Fixture workspace two".into(),
                ]),
                "Workspace",
            ),
            (
                "error",
                UsageUpdate::Failed("Fixture connection refused".into()),
                "Fixture connection refused",
            ),
        ] {
            let mut flow = Flow::new(size);
            flow.key(KeyCode::Char('n'));
            flow.action("save");
            let (ticket, _) = flow.next();
            flow.deliver(ticket, update);
            assert!(flow.shown().contains(expected), "{}", flow.shown());
            flow.capture(name);
            flow.key(KeyCode::Esc);
            assert!(matches!(flow.next().1, UsageAction::Cancel));
            flow.deliver(ticket, UsageUpdate::Saved(entry("codex", "Late fixture")));
            assert!(!flow.shown().contains("Late fixture"));
        }
    }
}

fn board(rows: usize) -> UsageBoard {
    UsageBoard {
        providers: vec![],
        priority: false,
        summary: "All Usage".into(),
        notices: vec![],
        attention: vec![],
        empty: false,
        alerts: vec![],
        rows: (0..rows)
            .map(|index| BoardMetric {
                account: Some(format!("fixture-{index}")),
                members: vec![],
                member_preferences: vec![jackin_console::usage_connections::MetricPreference {
                    account: format!("fixture-{index}"),
                    hidden: false,
                    pinned: false,
                }],
                provider: "codex".into(),
                metric: format!("session-{index}"),
                title: format!("Fixture account {index:02} · Session"),
                label: "Session".into(),
                bounded: true,
                value: format!("{}% remaining", 65 + index),
                exact_value: String::new(),
                group: "ChatGPT / Codex".into(),
                bar: None,
                severity: termrock::theme::Tone::Normal,
                reset: Some("resets in 58m".into()),
                inspector: vec![],
                details: vec![format!("Detail marker {index:02}")],
                pinned: false,
            })
            .collect(),
        share: "{}".into(),
        settings: BoardSettings {
            flags: vec![("remaining", "Remaining", true)],
            warning: 35,
            critical: 10,
            hidden: vec![],
            proxy: false,
        },
        local_profiles: vec![],
    }
}

#[test]
fn providers_show_multiple_accounts_disconnected_products_and_unavailable_quotas() {
    for size in [(140, 40), (80, 24)] {
        for selected in 0..3 {
            let mut flow = Flow::new(size);
            flow.app.go(Go::AllUsage);
            flow.shown();
            let (ticket, _) = flow.next();
            let mut data = board(0);
            let personal = entry("codex", "Team");
            let mut work = entry("codex", "Team");
            work.id = "fixture-codex-work".into();
            work.details = vec!["Weekly limit 83% remaining".into()];
            data.providers = vec![
                BoardProvider {
                    id: "codex".into(),
                    name: "ChatGPT / Codex".into(),
                    accounts: vec![personal, work],
                    unavailable_reason: None,
                },
                BoardProvider {
                    id: "muse".into(),
                    name: "Muse".into(),
                    accounts: vec![],
                    unavailable_reason: None,
                },
                BoardProvider {
                    id: "google-ai-ultra".into(),
                    name: "Google AI Ultra (Gemini)".into(),
                    accounts: vec![],
                    unavailable_reason: Some("Open Settings → Usage Limits in Gemini.".into()),
                },
            ];
            flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
            flow.board_action("providers");
            let list = flow.shown();
            for label in [
                "ChatGPT / Codex",
                "2 accounts",
                "Muse",
                "Not connected",
                "Google AI Ultra",
                "Quota unavailable",
            ] {
                assert!(list.contains(label), "{list}");
            }
            flow.focus(WidgetId::of("usage.connected_board").sub("providers_list"));
            for _ in 0..selected {
                flow.key(KeyCode::Down);
            }
            flow.board_action("save");
            match selected {
                0 => {
                    let shown = flow.shown();
                    assert!(
                        shown.contains("fixture-codex") && shown.contains("fixture-codex-work"),
                        "{shown}"
                    );
                    flow.focus(WidgetId::of("usage.connected_board").sub("provider_account"));
                    flow.key(KeyCode::Down);
                    flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
                    data.providers[0].accounts[1].label = "Renamed team".into();
                    data.providers[0].accounts.reverse();
                    flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
                    flow.board_action("save");
                    let shown = flow.shown();
                    assert!(shown.contains("83% remaining"), "{shown}");
                }
                1 => {
                    assert!(flow.shown().contains("Add usage account"));
                    flow.board_action("save");
                    flow.action("save");
                    assert!(
                        matches!(flow.next().1, UsageAction::Begin(choice) if choice.provider == "muse")
                    );
                }
                _ => {
                    let shown = flow.shown();
                    assert!(
                        shown.contains("Open Settings") && !shown.contains("Add usage account"),
                        "{shown}"
                    );
                    flow.board_action("save");
                    assert!(flow.shown().contains("Usage providers"));
                    assert!(flow.backend.pending.lock().unwrap().is_empty());
                }
            }
        }
    }
}

#[test]
fn refreshed_catalog_preserves_provider_scope_and_recovers_focus() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        flow.shown();
        let (ticket, _) = flow.next();
        let mut data = board(0);
        data.providers = vec![
            BoardProvider {
                id: "future-provider".into(),
                name: "New product".into(),
                accounts: vec![],
                unavailable_reason: None,
            },
            BoardProvider {
                id: "muse".into(),
                name: "Muse".into(),
                accounts: vec![],
                unavailable_reason: None,
            },
        ];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        flow.board_action("providers");
        flow.board_action("save");
        assert!(flow.shown().contains("New product"));
        flow.key(KeyCode::Enter);
        assert!(flow.shown().contains("Usage providers"), "{}", flow.shown());
        flow.focus(WidgetId::of("usage.connected_board").sub("providers_list"));
        flow.key(KeyCode::Down);
        flow.board_action("save");
        data.providers.reverse();
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        assert!(flow.shown().contains("Muse"), "{}", flow.shown());
        data.providers.remove(0);
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        assert!(flow.shown().contains("Usage providers"), "{}", flow.shown());
        flow.focus(WidgetId::of("usage.connected_board").sub("providers_list"));
        flow.deliver(ticket, UsageUpdate::Failed("Refresh interrupted".into()));
        assert!(flow.shown().contains("Refresh interrupted"));
        flow.key(KeyCode::Enter);
        assert!(matches!(
            flow.next().1,
            UsageAction::Board {
                edit: BoardEdit::Read,
                ..
            }
        ));
    }
}

#[test]
fn catalog_round_trip_preserves_reading_and_reconciles_removed_actions() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        flow.shown();
        let (ticket, _) = flow.next();
        let mut data = board(4);
        data.providers = vec![BoardProvider {
            id: "muse".into(),
            name: "Muse".into(),
            accounts: vec![],
            unavailable_reason: None,
        }];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        flow.key(KeyCode::End);
        flow.board_action("providers");
        data.rows.rotate_left(1);
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        flow.board_action("back");
        flow.board_action("save");
        assert!(flow.shown().contains("Detail marker 03"));
        flow.board_action("save");
        flow.focus(WidgetId::of("usage.connected_board").sub("providers"));
        data.providers.clear();
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        assert_eq!(
            flow.app.shell.focus.current(),
            Some(WidgetId::of("usage.connected_board").sub("row"))
        );
        flow.board_action("save");
        assert!(flow.shown().contains("Detail marker 03"));
    }
}

#[test]
fn provider_refresh_ignores_hidden_and_superseded_replies_and_retries_in_place() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        flow.shown();
        let (ticket, _) = flow.next();
        let mut data = board(0);
        let first = entry("muse", "Account A");
        let mut second = entry("muse", "Account B");
        second.id = "fixture-muse-b".into();
        second.details = vec!["Second account remaining".into()];
        data.providers = vec![BoardProvider {
            id: "muse".into(),
            name: "Muse".into(),
            accounts: vec![first, second],
            unavailable_reason: None,
        }];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        flow.board_action("providers");
        flow.board_action("save");
        flow.focus(WidgetId::of("usage.connected_board").sub("provider_account"));
        flow.key(KeyCode::Down);
        flow.board_action("save");
        data.providers[0].accounts.reverse();
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        assert!(flow.shown().contains("Second account remaining"));
        flow.key(KeyCode::Esc);
        let (refresh, request) = flow.next();
        assert!(matches!(request, UsageAction::Board { .. }));
        assert_ne!(refresh, ticket);
        assert!(matches!(flow.next().1, UsageAction::Cancel));
        flow.deliver(refresh, UsageUpdate::Board(Box::new(data.clone())));
        flow.deliver(ticket, UsageUpdate::Board(Box::new(board(0))));
        flow.focus(WidgetId::of("usage.connected_board").sub("provider_add"));
        data.providers[0].unavailable_reason = Some("Connections paused".into());
        flow.deliver(refresh, UsageUpdate::Board(Box::new(data.clone())));
        assert_eq!(
            flow.app.shell.focus.current(),
            Some(WidgetId::of("usage.connected_board").sub("provider_account"))
        );
        flow.deliver(refresh, UsageUpdate::Failed("Please retry".into()));
        flow.key(KeyCode::Enter);
        let (retry, action) = flow.next();
        assert!(matches!(action, UsageAction::Board { .. }));
        flow.deliver(retry, UsageUpdate::Board(Box::new(data)));
        flow.board_action("save");
        assert!(
            flow.shown().contains("Second account remaining"),
            "{}",
            flow.shown()
        );
    }
}

#[test]
fn all_usage_first_and_last_readings_are_visible_and_refresh_preserves_focus() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        flow.shown();
        let (ticket, action) = flow.next();
        assert!(matches!(
            action,
            UsageAction::Board {
                priority: false,
                edit: BoardEdit::Read
            }
        ));
        flow.deliver(ticket, UsageUpdate::Board(Box::new(board(31))));
        let shown = flow.shown();
        assert!(
            shown.contains("65% remaining") && shown.contains("66% remaining"),
            "{shown}"
        );
        assert!(!shown.lines().any(|line| line.trim() == "Priority"));
        flow.capture("all-usage-first");
        flow.key(KeyCode::End);
        assert!(flow.shown().contains("95% remaining"), "{}", flow.shown());
        flow.capture("all-usage-last");
        flow.focus(WidgetId::of("usage.connected_board").sub("save"));
        let focused = flow.app.shell.focus.current();
        flow.deliver(ticket, UsageUpdate::Board(Box::new(board(31))));
        assert_eq!(flow.app.shell.focus.current(), focused);
        flow.key(KeyCode::Enter);
        assert!(
            flow.shown().contains("Detail marker 30"),
            "{}",
            flow.shown()
        );
        flow.focus(WidgetId::of("usage.connected_board").sub("pin"));
        assert_eq!(flow.shown().matches('▎').count(), 1, "{}", flow.shown());
        flow.capture("last-reading-details");
        flow.board_action("save");
        assert!(flow.shown().contains("95% remaining"), "{}", flow.shown());
        flow.capture("last-reading-back");
        flow.focus(WidgetId::of("usage.connected_board").sub("row"));
        flow.key(KeyCode::Home);
        assert!(flow.shown().contains("65% remaining"), "{}", flow.shown());
        flow.board_action("reload");
        assert!(matches!(
            flow.next().1,
            UsageAction::Board {
                edit: BoardEdit::Refresh(None),
                ..
            }
        ));
    }
}

#[test]
fn accounts_tree_offers_manual_refresh_only_for_pollable_usage() {
    let mut flow = Flow::new((140, 40));
    flow.app.go(Go::AllUsage);
    let (ticket, _) = flow.next();
    let mut data = board(0);
    data.providers = vec![
        BoardProvider {
            id: "antigravity".into(),
            name: "Antigravity".into(),
            accounts: vec![entry("antigravity", "Google fixture")],
            unavailable_reason: None,
        },
        BoardProvider {
            id: "claude".into(),
            name: "Claude".into(),
            accounts: vec![entry("claude", "Anthropic fixture")],
            unavailable_reason: None,
        },
    ];
    flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
    flow.key(KeyCode::Char('m'));
    assert!(flow.shown().contains("Google fixture"), "{}", flow.shown());
    assert!(
        !flow.shown().contains("Refresh") || flow.shown().contains("Reconnect Antigravity"),
        "{}",
        flow.shown()
    );
    flow.key(KeyCode::Esc);
    assert!(matches!(
        flow.next().1,
        UsageAction::Board {
            edit: BoardEdit::Read,
            ..
        }
    ));
    assert!(matches!(flow.next().1, UsageAction::Cancel));
    flow.key(KeyCode::Down);
    flow.key(KeyCode::Char('m'));
    flow.action("refresh");
    let (_, action) = flow.next();
    assert!(
        matches!(&action, UsageAction::Refresh(id) if id == "fixture-claude"),
        "unexpected action: {action:?}"
    );
}

#[test]
fn inventory_is_visible_loading_failure_and_multiple_provider_labels_are_distinct() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        let (ticket, _) = flow.next();
        let execution_epoch = flow.app.world.epochs().accounts;
        let mut data = board(0);
        data.providers = vec![
            BoardProvider {
                id: "codex".into(),
                name: "ChatGPT / Codex".into(),
                accounts: vec![entry("codex", "Fixture work")],
                unavailable_reason: None,
            },
            BoardProvider {
                id: "claude".into(),
                name: "Claude".into(),
                accounts: vec![entry("claude", "Fixture work")],
                unavailable_reason: None,
            },
        ];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        let shown = flow.shown();
        assert!(
            shown.contains("Fixture work")
                && shown.contains("ChatGPT / Codex")
                && shown.contains("Claude"),
            "{shown}"
        );
        assert_eq!(flow.app.world.epochs().accounts, execution_epoch);
        flow.capture("accounts-inventory");
        flow.key(KeyCode::Char('m'));
        assert!(flow.shown().contains("65% remaining"), "{}", flow.shown());
        flow.capture("account-details");
        flow.action("refresh");
        assert!(matches!(flow.next().1, UsageAction::Refresh(id) if id == "fixture-codex"));
    }
}

#[path = "evidence.rs"]
mod evidence;

#[test]
fn regional_and_device_choices_are_sent_for_the_selected_provider() {
    for size in [(140, 40), (80, 24)] {
        for provider in ["kimi", "minimax"] {
            for region in [0, 1] {
                for device in [0, 1] {
                    let mut flow = Flow::new(size);
                    flow.key(KeyCode::Char('n'));
                    flow.choose(
                        "provider",
                        PRODUCTS.iter().position(|(id, _)| *id == provider).unwrap(),
                    );
                    flow.choose("region", region);
                    flow.choose("auth", device);
                    flow.capture(&format!("{provider}-region-{region}-method-{device}"));
                    flow.action("save");
                    assert!(
                        matches!(flow.next().1, UsageAction::Begin(choice) if choice.provider == provider && choice.region.as_deref() == Some(if region == 0 { "global" } else { "cn" }) && choice.device_login == Some(device == 1))
                    );
                }
            }
        }
        for (region, expected) in [None, Some("cn"), Some("sgp"), Some("ams")]
            .into_iter()
            .enumerate()
        {
            let mut flow = Flow::new(size);
            flow.key(KeyCode::Char('n'));
            flow.choose("provider", 7);
            flow.choose("mimo_region", region);
            flow.action("save");
            assert!(
                matches!(flow.next().1, UsageAction::Begin(choice) if choice.provider == "mimo" && choice.region.as_deref() == expected)
            );
        }
    }
}

#[test]
fn saved_usage_appears_in_inventory_and_account_details_scroll_and_confirm_safely() {
    use jackin_console::usage_connections::ResetItem;
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.key(KeyCode::Char('n'));
        flow.choose("provider", 5);
        flow.action("save");
        let (ticket, _) = flow.next();
        flow.deliver(
            ticket,
            UsageUpdate::Key {
                url: "https://example.test/fixture-keys".into(),
            },
        );
        flow.focus(WidgetId::of("accounts.usage_connection").sub("input"));
        flow.key(KeyCode::Enter);
        for character in "fixture-token-only".chars() {
            flow.key(KeyCode::Char(character));
        }
        flow.key(KeyCode::Enter);
        assert!(!flow.shown().contains("fixture-token-only"));
        flow.capture("masked-api-key");
        flow.action("save");
        assert!(
            matches!(flow.next().1, UsageAction::Submit(key) if key.expose() == "fixture-token-only")
        );
        let mut account = entry("zai", "Fixture saved account");
        account.details = (0..31)
            .map(|index| format!("Reading {index:02}: 65% remaining · resets in 58m"))
            .collect();
        account.resets = vec![ResetItem { index: 0, identity: "fixture-reset".into(), description: "Weekly reset expires 2026-12-31 23:59 UTC and immediately refills the weekly limit for this fixture account".into(), usable: true }];
        flow.deliver(ticket, UsageUpdate::Saved(account.clone()));
        assert!(flow.shown().contains("Reading 00"));
        flow.capture("long-account-first");
        for _ in 0..12 {
            flow.key(KeyCode::PageDown);
        }
        assert!(flow.shown().contains("Reading 30"), "{}", flow.shown());
        assert!(flow.shown().contains("PgUp/PgDn"));
        flow.capture("long-account-last");
        flow.action("resets");
        flow.action("save");
        let shown = flow
            .shown()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(shown.contains("2026-12-31 23:59 UTC"), "{shown}");
        flow.capture("reset-confirmation");
        flow.key(KeyCode::Esc);
        assert!(matches!(flow.next().1, UsageAction::Cancel));
        assert!(flow.backend.pending.lock().unwrap().is_empty());
        assert!(!flow.shown().contains("Confirm redemption"));
        assert!(flow.shown().contains("Accounts & Usage"));
    }
}

#[test]
fn inventory_loading_and_failure_do_not_invent_a_zero_usage_count() {
    for size in [(140, 40), (80, 24)] {
        let (app, backend) = accounts_with_usage();
        let requests = std::mem::take(&mut *backend.pending.lock().unwrap());
        let ticket = requests.last().unwrap().0;
        let mut flow = Flow { app, backend, size };
        assert!(flow.shown().contains("Loading usage…"), "{}", flow.shown());
        flow.capture("accounts-loading");
        flow.deliver(
            ticket,
            UsageUpdate::Failed("Fixture inventory unavailable".into()),
        );
        assert!(
            flow.shown().contains("Fixture inventory unavailable"),
            "{}",
            flow.shown()
        );
        flow.capture("accounts-unavailable");
    }
}

#[test]
fn gemini_fields_optional_skips_browser_failure_and_workspace_selection_are_interactive() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.key(KeyCode::Char('n'));
        flow.choose("provider", 8);
        flow.action("save");
        let (ticket, _) = flow.next();
        flow.deliver(
            ticket,
            UsageUpdate::Field {
                label: "Desktop OAuth client ID".into(),
                optional: false,
                masked: false,
            },
        );
        flow.focus(WidgetId::of("accounts.usage_connection").sub("input"));
        flow.key(KeyCode::Enter);
        for character in "fixture-client-id".chars() {
            flow.key(KeyCode::Char(character));
        }
        flow.key(KeyCode::Enter);
        flow.action("save");
        assert!(
            matches!(flow.next().1, UsageAction::Submit(value) if value.expose() == "fixture-client-id")
        );
        for (label, masked) in [("Client secret", true), ("Google Cloud project", false)] {
            flow.deliver(
                ticket,
                UsageUpdate::Field {
                    label: label.into(),
                    optional: true,
                    masked,
                },
            );
            flow.capture(if masked {
                "gemini-optional-secret"
            } else {
                "gemini-optional-project"
            });
            flow.action("save");
            assert!(matches!(flow.next().1, UsageAction::Skip));
        }
        flow.deliver(
            ticket,
            UsageUpdate::Browser {
                url: "https://example.test/gemini-oauth".into(),
                accepts_paste: false,
            },
        );
        flow.action("open");
        assert!(matches!(flow.next().1, UsageAction::OpenBrowser));
        flow.deliver(ticket, UsageUpdate::OpenFailed);
        assert!(flow.shown().contains("Could not open the browser"));
        flow.capture("gemini-browser-fallback");
        flow.key(KeyCode::Esc);
        assert!(matches!(flow.next().1, UsageAction::Cancel));

        flow.key(KeyCode::Char('n'));
        flow.action("save");
        let (ticket, _) = flow.next();
        flow.deliver(
            ticket,
            UsageUpdate::Workspaces(vec![
                "Fixture workspace one".into(),
                "Fixture workspace two".into(),
            ]),
        );
        flow.choose("workspace", 1);
        flow.action("save");
        assert!(matches!(flow.next().1, UsageAction::ChooseWorkspace(1)));
    }
}

#[test]
fn empty_priority_offers_all_usage_and_stale_scope_replies_do_not_steal_it() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::Usage { select: None });
        flow.shown();
        let (priority_ticket, action) = flow.next();
        assert!(matches!(
            action,
            UsageAction::Board {
                priority: true,
                edit: BoardEdit::DefaultTab
            }
        ));
        assert!(flow.shown().contains("All Accounts"));
        let mut priority = board(0);
        priority.priority = true;
        priority.summary = "No priority readings pinned".into();
        flow.deliver(
            priority_ticket,
            UsageUpdate::Board(Box::new(priority.clone())),
        );
        flow.capture("empty-priority");
        flow.board_action("switch");
        let (all_ticket, action) = flow.next();
        assert!(matches!(
            action,
            UsageAction::Board {
                priority: false,
                edit: BoardEdit::Read
            }
        ));
        assert_ne!(priority_ticket, all_ticket);
        flow.deliver(priority_ticket, UsageUpdate::Board(Box::new(priority)));
        assert!(!flow.shown().contains("No priority readings pinned"));
        flow.deliver(all_ticket, UsageUpdate::Board(Box::new(board(3))));
        assert!(flow.shown().contains("65% remaining") && flow.shown().contains("67% remaining"));
    }
}

#[test]
fn reset_redemption_requires_a_usable_item_and_an_explicit_confirmation() {
    use jackin_console::usage_connections::ResetItem;
    for size in [(140, 40), (80, 24)] {
        for usable in [false, true] {
            let mut flow = Flow::new(size);
            flow.app.go(Go::AllUsage);
            let (ticket, _) = flow.next();
            let mut account = entry("zai", "Fixture reset account");
            account.resets = vec![ResetItem {
                index: 7,
                identity: "fixture-reset-identity".into(),
                description: "Fixture weekly reset expires 2026-12-31 23:59 UTC".into(),
                usable,
            }];
            let mut data = board(0);
            data.providers = vec![BoardProvider {
                id: "zai".into(),
                name: "Z.AI".into(),
                accounts: vec![account],
                unavailable_reason: None,
            }];
            flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
            flow.key(KeyCode::Char('m'));
            flow.action("resets");
            flow.action("save");
            assert!(flow.backend.pending.lock().unwrap().is_empty());
            if usable {
                assert!(flow.shown().contains("Confirm redemption"));
                flow.action("save");
                assert!(
                    matches!(flow.next().1, UsageAction::Redeem { account, index: 7, identity } if account == "fixture-zai" && identity == "fixture-reset-identity")
                );
            } else {
                assert!(flow.shown().contains("cannot currently be redeemed"));
                assert!(!flow.shown().contains("Confirm redemption"));
            }
        }
    }
}

#[test]
fn usage_row_refresh_shortcut_never_refreshes_execution_bindings() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        let execution = flow.app.world.accounts.clone();
        flow.app.go(Go::AllUsage);
        let (ticket, _) = flow.next();
        let mut data = board(0);
        data.providers = vec![BoardProvider {
            id: "codex".into(),
            name: "ChatGPT / Codex".into(),
            accounts: vec![entry("codex", "Fixture usage account")],
            unavailable_reason: None,
        }];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        flow.key(KeyCode::Char('m'));
        flow.action("refresh");
        assert!(matches!(flow.next().1, UsageAction::Refresh(id) if id == "fixture-codex"));
        assert_eq!(flow.app.world.accounts, execution);
    }
}

#[test]
fn all_usage_compares_limits_per_account_and_preserves_the_selected_identity() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        flow.shown();
        let (ticket, _) = flow.next();
        let mut data = board(5);
        let accounts = ["Personal", "Team", "Offline"]
            .map(|label| {
                let mut account = entry("codex", label);
                account.id = label.into();
                account
            })
            .to_vec();
        let mut duplicate = entry("claude", "Personal");
        duplicate.id = "claude-personal".into();
        data.providers = vec![
            BoardProvider {
                id: "codex".into(),
                name: "ChatGPT".into(),
                accounts,
                unavailable_reason: None,
            },
            BoardProvider {
                id: "claude".into(),
                name: "Claude".into(),
                accounts: vec![duplicate],
                unavailable_reason: None,
            },
        ];
        for (row, label) in data
            .rows
            .iter_mut()
            .zip(["Personal", "Personal", "Team", "Team"])
        {
            row.account = Some(label.into());
            row.title = format!("{label} · {}", row.label);
        }
        data.rows[0].bounded = false;
        data.rows[0].label = "Last 30 days".into();
        data.rows[0].value = "71 tokens".into();
        data.rows[1].metric = "session".into();
        data.rows[2].label = "Weekly".into();
        data.rows[2].value = ">99% remaining".into();
        data.rows[3].metric = "session".into();
        data.rows[3].value = "<1% remaining".into();
        data.rows[3].exact_value = "0.42% remaining".into();
        data.rows[3].bar = Some((1, Some(40)));
        data.rows[3].severity = termrock::theme::Tone::Error;
        data.rows[4].account = Some("claude-personal".into());
        data.rows[4].provider = "claude".into();
        data.rows[4].title = "Personal · Session".into();
        data.rows[4].value = "31% remaining".into();
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data.clone())));
        let shown = flow.shown();
        assert!(shown.contains("ChatGPT"), "{shown}");
        assert!(shown.contains("Claude"), "{shown}");
        for (label, value) in [
            ("Personal", "66% remaining"),
            ("Personal", "31% remaining"),
            ("Team", "<1% remaining"),
            ("Offline", "No visible readings"),
        ] {
            assert!(
                shown
                    .lines()
                    .any(|line| line.contains(label) && line.contains(value)),
                "{shown}"
            );
        }
        flow.capture("account-compare");
        flow.key(KeyCode::Down);
        let shown = flow.shown();
        assert!(
            shown.contains(">99% remaining") && shown.contains("│ pace"),
            "{shown}"
        );
        flow.capture("account-preview");
        flow.key(KeyCode::Enter);
        flow.focus(WidgetId::of("usage.connected_board").sub("readings"));
        flow.key(KeyCode::Enter);
        let shown = flow.shown();
        assert!(
            shown.contains("Detail marker 03") && shown.contains("0.42% remaining"),
            "{shown}"
        );
        flow.capture("account-metric-detail");
        flow.key(KeyCode::Esc);
        assert_eq!(
            flow.app.shell.focus.current(),
            Some(WidgetId::of("usage.connected_board").sub("row"))
        );
        data.rows.rotate_left(2);
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        assert!(flow.shown().lines().any(|line| {
            line.contains("▎") && line.contains("Team") && line.contains("Session")
        }));
    }
}

#[test]
fn usage_account_shows_current_limits_before_full_history() {
    for size in [(140, 40), (80, 24)] {
        let mut flow = Flow::new(size);
        flow.app.go(Go::AllUsage);
        let (ticket, _) = flow.next();
        let mut account = entry("codex", "Fixture team");
        account.summary = Box::new(["Weekly quota · 25% remaining".into()]);
        account.details = vec!["Fixture full usage history".into()];
        let mut data = board(0);
        data.providers = vec![BoardProvider {
            id: "codex".into(),
            name: "ChatGPT / Codex".into(),
            accounts: vec![account],
            unavailable_reason: None,
        }];
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        assert!(!flow.shown().contains("Fixture full usage history"));
        flow.key(KeyCode::Char('m'));
        let shown = flow.shown();
        assert!(
            shown.contains("25% remaining") && !shown.contains("Fixture full usage history"),
            "{shown}"
        );
        flow.capture("usage-account-summary");
        flow.action("save");
        assert!(flow.shown().contains("Fixture full usage history"));
        flow.capture("usage-account-history");
        flow.action("save");
        assert!(!flow.shown().contains("Fixture full usage history"));
    }
}

#[test]
fn cached_usage_remains_browsable_after_refresh_failure() {
    let mut flow = Flow::new((80, 24));
    flow.app.go(Go::AllUsage);
    let (ticket, _) = flow.next();
    flow.deliver(ticket, UsageUpdate::Board(Box::new(board(1))));
    flow.board_action("reload");
    let (refresh, _) = flow.next();
    flow.deliver(refresh, UsageUpdate::Failed("Refresh unavailable".into()));
    assert!(flow.shown().contains("Refresh unavailable"));
    flow.board_action("save");
    assert!(
        flow.shown().contains("Detail marker 00"),
        "{}",
        flow.shown()
    );
    flow.board_action("save");
    assert!(flow.backend.pending.lock().unwrap().is_empty());
    flow.board_action("reload");
    assert!(matches!(
        flow.next().1,
        UsageAction::Board {
            edit: BoardEdit::Refresh(None),
            ..
        }
    ));
}

#[test]
fn usage_quota_gauges_require_a_bounded_reading() {
    for bounded in [false, true] {
        let mut flow = Flow::new((80, 24));
        flow.app.go(Go::AllUsage);
        let (ticket, _) = flow.next();
        let mut data = board(1);
        data.rows[0].bar = Some((55, Some(40)));
        data.rows[0].bounded = bounded;
        flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
        let preview_pace = flow.shown().contains("│ pace");
        flow.board_action("save");
        let detail_pace = flow.shown().contains("expected pace");
        assert_eq!((preview_pace, detail_pace), (bounded, bounded));
    }
}

#[test]
fn usage_account_filter_matches_overview_and_full_details() {
    let mut flow = Flow::new((140, 40));
    flow.app.go(Go::AllUsage);
    let (ticket, _) = flow.next();
    let mut matching = entry("codex", "Matching account");
    matching.summary = Box::new(["Current quota".into()]);
    matching.details = vec!["Raw history".into()];
    let mut data = board(0);
    data.providers = vec![BoardProvider {
        id: "codex".into(),
        name: "ChatGPT / Codex".into(),
        accounts: vec![matching],
        unavailable_reason: None,
    }];
    flow.deliver(ticket, UsageUpdate::Board(Box::new(data)));
    assert!(flow.shown().contains("Current quota"));
    flow.key(KeyCode::Char('m'));
    assert!(flow.shown().contains("Current quota"));
    flow.action("save");
    assert!(flow.shown().contains("Raw history"));
}
