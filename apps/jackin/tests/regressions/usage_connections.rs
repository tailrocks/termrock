#![cfg(feature = "demo")]

use crate::common::{app_with, click_text, press, screen, screen_at};
use jackin_console::backend::{Backend, Completion, Effect, Ticket};
use jackin_console::domain::launch::LaunchContent;
use jackin_console::fixtures::{Scenario, world_for};
use jackin_console::launch::{LaunchFeed, LaunchTarget};
use jackin_console::panes::{PaneBody, PaneRequest, PaneSpawn};
use jackin_console::screens::Go;
use jackin_console::sim::SimBackend;
use jackin_console::usage_connections::{
    UsageAction, UsageBoard, UsageConnections, UsageEntry, UsageUpdate,
};
use jackin_console::world::{Msg, World};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use termrock::core::id::WidgetId;

struct Boundary {
    pending: Mutex<Vec<(Ticket, UsageAction)>>,
    opened: AtomicUsize,
    sim: Arc<dyn Backend>,
}
impl std::fmt::Debug for Boundary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Boundary")
    }
}
impl UsageConnections for Boundary {
    fn accounts_opened(&self) {
        self.opened.fetch_add(1, Ordering::Relaxed);
    }
    fn has_connected_accounts(&self) -> bool {
        true
    }
    fn request(&self, t: Ticket, action: UsageAction) {
        self.pending.lock().unwrap().push((t, action));
    }
}
impl Backend for Boundary {
    fn usage_connections(&self) -> Option<&dyn UsageConnections> {
        Some(self)
    }
    fn perform(&self, e: &Effect, w: &World) -> Option<Completion> {
        self.sim.perform(e, w)
    }
    fn launch_content(&self) -> Arc<LaunchContent> {
        self.sim.launch_content()
    }
    fn launch(&self, w: &World, t: &LaunchTarget) -> Box<dyn LaunchFeed> {
        self.sim.launch(w, t)
    }
    fn spawn_pane(&self, p: &PaneRequest, s: PaneSpawn) -> Box<dyn PaneBody> {
        self.sim.spawn_pane(p, s)
    }
}

fn activate(app: &mut jackin_console::app::App, root: &str, target: &str) {
    let save = WidgetId::of(root).sub(target);
    for _ in 0..16 {
        if app.shell.focus.current() == Some(save) {
            press(app, "enter");
            return;
        }
        press(app, "tab");
    }
    panic!("{target} unreachable by keyboard");
}

fn setup_boundary(scenario: Scenario) -> (jackin_console::app::App, Arc<Boundary>) {
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    (app_with(scenario, world), backend)
}

fn accounts_with_usage() -> (jackin_console::app::App, Arc<Boundary>) {
    let (mut app, backend) = setup_boundary(Scenario::AccountsMixed);
    app.go(Go::Accounts { select: None });
    screen(&mut app);
    (app, backend)
}

fn usage_entry(id: &str, provider: &str, label: &str) -> UsageEntry {
    UsageEntry {
        id: id.into(),
        provider: provider.into(),
        label: label.into(),
        summary: Box::default(),
        details: vec![],
        resets: vec![],
        hub: None,
        region: None,
        device_login: false,
        linked_profiles: vec![],
    }
}

fn board_metric(
    provider: &str,
    account: Option<&str>,
    metric: &str,
    title: &str,
    label: &str,
    value: &str,
) -> jackin_console::usage_connections::BoardMetric {
    jackin_console::usage_connections::BoardMetric {
        member_preferences: Vec::new(),
        account: account.map(str::to_owned),
        members: vec![],
        provider: provider.into(),
        metric: metric.into(),
        title: title.into(),
        label: label.into(),
        bounded: true,
        value: value.into(),
        exact_value: String::new(),
        group: provider.into(),
        bar: None,
        severity: termrock::theme::Tone::Normal,
        reset: None,
        inspector: vec![],
        details: vec![],
        pinned: false,
    }
}

fn empty_board(priority: bool) -> jackin_console::usage_connections::UsageBoard {
    use jackin_console::usage_connections::{BoardSettings, UsageBoard};
    UsageBoard {
        providers: vec![],
        priority,
        summary: if priority {
            "Priority".into()
        } else {
            "All Accounts".into()
        },
        notices: vec![],
        attention: vec![],
        empty: false,
        alerts: vec![],
        rows: vec![],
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

fn connection_form_is_open(app: &mut jackin_console::app::App) {
    let shown = screen(app);
    assert!(
        shown.contains("Continue") && shown.contains("CLIProxyAPI hubs…"),
        "{shown}"
    );
}

#[test]
fn keyboard_n_opens_connection_form_from_unified_screen() {
    let (mut app, _) = accounts_with_usage();
    press(&mut app, "n");
    connection_form_is_open(&mut app);
}

#[test]
fn lens_bar_switches_between_priority_all_local_and_execution() {
    let (mut app, backend) = accounts_with_usage();
    let shown = screen(&mut app);
    assert!(shown.contains("Accounts & Usage"), "{shown}");
    assert!(shown.contains("1/p Priority"), "{shown}");
    assert!(shown.contains("2/a All Accounts"), "{shown}");
    assert!(shown.contains("3/l Local Profiles"), "{shown}");
    assert!(shown.contains("4/e Execution"), "{shown}");

    click_text(&mut app, "4/e Execution");
    let shown = screen(&mut app);
    assert!(shown.contains("Execution accounts"), "{shown}");
    assert!(!shown.contains("sentinel"), "{shown}");
    assert!(!shown.contains("not discovered"), "{shown}");

    click_text(&mut app, "2/a All Accounts");
    let (_, action) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("all accounts request");
    assert!(matches!(
        action,
        UsageAction::Board {
            priority: false,
            ..
        }
    ));
}

#[test]
fn keyboard_connection_shows_usage_and_ignores_a_cancelled_reply() {
    let (mut app, backend) = setup_boundary(Scenario::AccountsMixed);
    let grants = app.world.accounts.clone();
    app.go(Go::Accounts { select: None });
    screen(&mut app);
    press(&mut app, "n");
    assert!(
        screen(&mut app).contains("Add usage account"),
        "{}",
        screen(&mut app)
    );
    press(&mut app, "enter down down down down down enter");
    activate(&mut app, "accounts.usage_connection", "save");
    let (ticket, action) = backend.pending.lock().unwrap().pop().unwrap();
    assert!(matches!(action,UsageAction::Begin(choice) if choice.provider=="zai"));
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Key {
            url: "https://example.test/keys".into(),
        },
    });
    assert!(screen(&mut app).contains("API key"));
    assert!(screen_at(&mut app, 80, 24).contains("API key"));
    press(&mut app, "enter t e s t k e y enter");
    assert!(!screen(&mut app).contains("testkey"));
    activate(&mut app, "accounts.usage_connection", "save");
    assert!(
        matches!(backend.pending.lock().unwrap().pop(),Some((_,UsageAction::Submit(key))) if key.expose()=="testkey")
    );
    let mut saved = usage_entry("42", "zai", "Work");
    saved.details = vec!["Session · 12% used".into()];
    let saved = UsageUpdate::Saved(saved);
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: saved.clone(),
    });
    assert!(screen(&mut app).contains("Session · 12% used"));
    press(&mut app, "esc n");
    activate(&mut app, "accounts.usage_connection", "save");
    let (aborted, _) = backend.pending.lock().unwrap().pop().unwrap();
    press(&mut app, "esc");
    assert!(
        matches!(backend.pending.lock().unwrap().pop(),Some((t,UsageAction::Cancel)) if t==aborted)
    );
    app.deliver(&Msg::UsageConnection {
        ticket: aborted,
        update: saved,
    });
    assert!(!screen(&mut app).contains("Session · 12% used"));
    assert_eq!(grants, app.world.accounts);
}

#[test]
fn dashboard_keyboard_hides_restores_and_persists_settings() {
    use jackin_console::usage_connections::BoardEdit;
    let (mut app, backend) = setup_boundary(Scenario::AccountsMixed);
    app.go(Go::Usage { select: None });
    screen(&mut app);

    let (ticket, action) = backend.pending.lock().unwrap().pop().unwrap();
    assert!(matches!(
        action,
        UsageAction::Board {
            priority: true,
            edit: BoardEdit::DefaultTab
        }
    ));
    let mut data = empty_board(true);
    data.summary = "Two hours to reset".into();
    let mut row = board_metric(
        "zai",
        Some("owned"),
        "session",
        "Work quota",
        "Session",
        "0% remaining",
    );
    row.group = "Pinned".into();
    row.bar = Some((0, None));
    row.severity = termrock::theme::Tone::Warning;
    row.details = vec!["Last good response".into()];
    row.pinned = true;
    data.rows = vec![row];
    let active = std::cell::Cell::new(ticket);
    let pending = || {
        let (ticket, action) = backend.pending.lock().unwrap().pop()?;
        active.set(ticket);
        Some((ticket, action))
    };
    let send = |app: &mut jackin_console::app::App, d: &UsageBoard| {
        app.deliver(&Msg::UsageConnection {
            ticket: active.get(),
            update: UsageUpdate::Board(Box::new(d.clone())),
        })
    };
    send(&mut app, &data);
    assert!(screen(&mut app).contains("0% remaining"));
    assert!(screen_at(&mut app, 80, 24).contains("0% remaining"));
    const ROOT: &str = "usage.connected_board";
    activate(&mut app, ROOT, "save");
    assert!(screen(&mut app).contains("Last good response"));
    activate(&mut app, ROOT, "hide");
    assert!(matches!(
        pending(),
        Some((
            _,
            UsageAction::Board {
                edit: BoardEdit::Hide { hidden: true, .. },
                ..
            }
        ))
    ));
    let rows = std::mem::take(&mut data.rows);
    send(&mut app, &data);
    activate(&mut app, ROOT, "more");
    activate(&mut app, ROOT, "undo");
    assert!(matches!(
        pending(),
        Some((
            _,
            UsageAction::Board {
                edit: BoardEdit::Hide {
                    hidden: false,
                    restore_pin: true,
                    ..
                },
                ..
            }
        ))
    ));
    data.rows = rows;
    send(&mut app, &data);
    let mut attn = usage_entry("failed", "claude", "Fix target");
    attn.details = vec!["Sign in again required".into()];
    data.attention.push(attn);
    send(&mut app, &data);
    activate(&mut app, ROOT, "more");
    activate(&mut app, ROOT, "fix");
    assert!(screen(&mut app).contains("Sign in again required"));
    let focus = app.shell.focus.current();
    send(&mut app, &data);
    assert_eq!(app.shell.focus.current(), focus);
    let assert_cancel_reloads = |app: &mut jackin_console::app::App| {
        press(app, "esc");
        assert!(matches!(pending(), Some((_, UsageAction::Cancel))));
        assert!(matches!(
            pending(),
            Some((
                _,
                UsageAction::Board {
                    edit: BoardEdit::Read,
                    ..
                }
            ))
        ));
    };
    assert_cancel_reloads(&mut app);
    send(&mut app, &data);
    assert!(screen(&mut app).contains("0% remaining"));
    activate(&mut app, ROOT, "save");
    data.attention.clear();
    data.empty = true;
    data.rows.clear();
    send(&mut app, &data);
    activate(&mut app, ROOT, "add");
    assert!(screen(&mut app).contains("Add usage account"));
    assert_cancel_reloads(&mut app);
    send(&mut app, &data);
    activate(&mut app, ROOT, "more");
    activate(&mut app, ROOT, "settings");
    press(&mut app, "space");
    activate(&mut app, ROOT, "save");
    assert!(
        matches!(pending(),Some((_,UsageAction::Board{edit:BoardEdit::Settings(s),..})) if !s.flags[0].2)
    );
    send(&mut app, &data);
    assert!(screen(&mut app).contains("Two hours to reset"));
    press(&mut app, "a");
    assert!(matches!(
        pending(),
        Some((
            _,
            UsageAction::Board {
                priority: false,
                ..
            }
        ))
    ));
}

#[test]
fn all_usage_table_groups_by_provider_wraps_and_aligns_values() {
    use jackin_console::usage_connections::{BoardEdit, BoardProvider};
    let (mut app, backend) = setup_boundary(Scenario::AccountsMixed);
    app.go(Go::Usage { select: None });
    screen(&mut app);
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let long_account = "Alexander Verylongaccountname Person";
    let long_reading = "Weekly session usage window";
    let mut data = empty_board(false);
    data.summary = "All Usage".into();
    data.providers = vec![
        BoardProvider {
            id: "claude".into(),
            name: "Claude".into(),
            accounts: vec![usage_entry("a1", "claude", long_account)],
            unavailable_reason: None,
        },
        BoardProvider {
            id: "zai".into(),
            name: "ZAI".into(),
            accounts: vec![usage_entry("a2", "zai", "Work")],
            unavailable_reason: None,
        },
    ];
    data.rows = vec![
        board_metric(
            "zai",
            Some("a2"),
            "Session",
            "Session",
            "Session",
            "90% remaining",
        ),
        board_metric(
            "claude",
            Some("a1"),
            long_reading,
            long_reading,
            long_reading,
            "10% remaining",
        ),
    ];
    let active = std::cell::Cell::new(ticket);
    let send = |app: &mut jackin_console::app::App, d: &UsageBoard| {
        app.deliver(&Msg::UsageConnection {
            ticket: active.get(),
            update: UsageUpdate::Board(Box::new(d.clone())),
        });
    };
    // Land on Priority first, then switch to All Usage through the real button.
    data.priority = true;
    send(&mut app, &data);
    activate(&mut app, "usage.connected_board", "switch");
    let (ticket, action) = backend.pending.lock().unwrap().pop().unwrap();
    assert!(matches!(
        action,
        UsageAction::Board {
            priority: false,
            edit: BoardEdit::Read
        }
    ));
    active.set(ticket);
    data.priority = false;
    send(&mut app, &data);

    for width in [80u16, 120] {
        let shown = screen_at(&mut app, width, 40);
        assert!(shown.contains("Claude"), "width {width}:\n{shown}");
        assert!(shown.contains("ZAI"), "width {width}:\n{shown}");
        assert!(shown.contains("Account"), "width {width}:\n{shown}");
        assert!(shown.contains("Reading"), "width {width}:\n{shown}");
        // Left block wraps instead of ellipsis-truncating.
        for line in shown.lines() {
            if line.contains("Alexander")
                || line.contains("Verylongaccountname")
                || line.contains("Weekly")
            {
                assert!(!line.contains('…'), "width {width}: {line}");
            }
        }
        assert!(shown.contains("Alexander"), "width {width}:\n{shown}");
        assert!(shown.contains("Person"), "width {width}:\n{shown}");
        assert!(shown.contains("Weekly"), "width {width}:\n{shown}");
        assert!(shown.contains("window"), "width {width}:\n{shown}");
        // One aligned Value start column across providers.
        let value_start = |needle: &str, account: &str| {
            shown
                .lines()
                .find(|line| line.contains(needle) && line.contains(account))
                .and_then(|line| line.find(needle).map(|byte| line[..byte].chars().count()))
                .unwrap_or_else(|| panic!("{needle} row missing at width {width}:\n{shown}"))
        };
        assert_eq!(
            value_start("10% remaining", "Alexander"),
            value_start("90% remaining", "Work"),
            "width {width}:\n{shown}"
        );
    }
}

#[path = "usage_connections/flows.rs"]
mod flows;
#[path = "usage_connections/management.rs"]
mod management;

#[test]
fn unified_accounts_usage_routing_and_zero_bounce_hints() {
    let (mut app, _backend) = setup_boundary(Scenario::FirstUse);

    press(&mut app, "c");
    let shown_c = screen(&mut app);
    assert!(shown_c.contains("Accounts & Usage"), "{shown_c}");
    assert!(!shown_c.contains("Manage in Accounts"), "{shown_c}");

    press(&mut app, "4");
    let shown_exec = screen(&mut app);
    assert!(
        shown_exec.contains("OpenShell gateway execution accounts"),
        "{shown_exec}"
    );
    assert!(
        shown_exec.contains("Add execution account…"),
        "{shown_exec}"
    );
    assert!(!shown_exec.contains("sentinel"), "{shown_exec}");
    assert!(!shown_exec.contains("not discovered"), "{shown_exec}");

    press(&mut app, "esc");
    press(&mut app, "u");
    let shown_u = screen(&mut app);
    assert!(shown_u.contains("Accounts & Usage"), "{shown_u}");
}

#[test]
fn priority_no_doubled_provider_responsive_width_and_dedup_preview() {
    use jackin_console::usage_connections::{BoardMetric, BoardProvider};
    let (mut app, backend) = accounts_with_usage();
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(true);
    data.providers = vec![BoardProvider {
        id: "openai-platform".into(),
        name: "OpenAI Platform".into(),
        accounts: vec![],
        unavailable_reason: None,
    }];
    let full_value = "11.83 USD · expires 11 Dec (in 4d 0h)";
    data.rows = vec![BoardMetric {
        member_preferences: Vec::new(),
        account: Some("acct-a".into()),
        members: vec![],
        provider: "openai-platform".into(),
        metric: "credits".into(),
        title: "EXPIRING · OpenAI Platform · acct-a".into(),
        label: "API credit balance".into(),
        bounded: false,
        value: full_value.into(),
        exact_value: full_value.into(),
        group: "OpenAI Platform".into(),
        bar: None,
        severity: termrock::theme::Tone::Warning,
        reset: None,
        inspector: vec![full_value.into(), "Plan: Prepaid".into()],
        details: vec!["Captured 2m ago".into()],
        pinned: false,
    }];
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });
    let shown = screen_at(&mut app, 120, 30);
    assert!(
        shown.contains("EXPIRING · OpenAI Platform · acct-a"),
        "{shown}"
    );
    assert!(
        !shown.contains("EXPIRING · OpenAI Platform · acct-a · OpenAI Platform"),
        "doubled provider in priority:\n{shown}"
    );
    assert_eq!(
        shown.matches("11.83 USD · expires 11 Dec").count(),
        2,
        "value should appear once in list and once in deduplicated preview:\n{shown}"
    );
    assert!(shown.contains("Plan: Prepaid"), "{shown}");
    assert!(shown.contains("Captured 2m ago"), "{shown}");

    let shown_100 = screen_at(&mut app, 100, 30);
    assert!(
        shown_100
            .lines()
            .any(|line| line.contains("EXPIRING · OpenAI Platform") && line.contains("11.83 USD")),
        "left list must not drop value at 100 cols:\n{shown_100}"
    );
}

#[test]
fn all_clear_card_renders_when_priority_has_no_rows() {
    use jackin_console::usage_connections::{BoardProvider, LocalProfileRow};
    let (mut app, backend) = accounts_with_usage();
    assert!(backend.opened.load(Ordering::Relaxed) >= 1);
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(true);
    data.summary = "No priority readings pinned".into();
    data.providers = vec![BoardProvider {
        id: "claude".into(),
        name: "Claude".into(),
        accounts: vec![usage_entry("a1", "claude", "work")],
        unavailable_reason: None,
    }];
    data.local_profiles = vec![LocalProfileRow {
        id: "c1".into(),
        tool: "Claude Code".into(),
        name: "default".into(),
        path: "~/.claude".into(),
        active: true,
        ..Default::default()
    }];
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });
    let shown = screen_at(&mut app, 100, 24);
    assert!(shown.contains("All clear"), "{shown}");
    assert!(shown.contains("No priority readings pinned"), "{shown}");
    assert!(
        shown.contains("Connected: 1 account across 1 provider"),
        "{shown}"
    );
    assert!(
        shown.contains("Local profiles: 1 discovered · 1 active"),
        "{shown}"
    );
}

#[test]
fn all_accounts_renders_linked_profiles_for_single_and_multi_reading_accounts() {
    use jackin_console::usage_connections::BoardProvider;
    let (mut app, backend) = accounts_with_usage();
    press(&mut app, "a");
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(false);
    let mut acct = usage_entry("a1", "claude", "work");
    acct.linked_profiles = vec!["~/.claude2 (claude2)".into()];
    data.providers = vec![BoardProvider {
        id: "claude".into(),
        name: "Claude".into(),
        accounts: vec![acct],
        unavailable_reason: None,
    }];
    let mk_metric = |metric: &str, label: &str| {
        let mut m = board_metric("claude", Some("a1"), metric, "work", label, "80% left");
        m.group = "Claude".into();
        m.bar = Some((20, None));
        m
    };
    data.rows = vec![mk_metric("session", "Session")];
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });
    let shown_one = screen_at(&mut app, 120, 30);
    assert!(
        shown_one.contains("Local profiles: ~/.claude2 (claude2)"),
        "{shown_one}"
    );

    press(&mut app, "r");
    let (ticket_two, _) = backend.pending.lock().unwrap().pop().unwrap();
    data.rows = vec![
        mk_metric("session", "Session"),
        mk_metric("weekly", "Weekly"),
    ];
    app.deliver(&Msg::UsageConnection {
        ticket: ticket_two,
        update: UsageUpdate::Board(Box::new(data)),
    });
    let shown_two = screen_at(&mut app, 120, 30);
    assert_eq!(
        shown_two
            .matches("Local profiles: ~/.claude2 (claude2)")
            .count(),
        1,
        "expected single linked-profiles line below 2 readings:\n{shown_two}"
    );
    assert!(
        shown_two.contains("Session") && shown_two.contains("Weekly"),
        "{shown_two}"
    );
}

#[test]
fn local_profiles_focus_reconciles_on_board_delivery_and_go_usage_resets_lens() {
    use jackin_console::usage_connections::LocalProfileRow;
    let (mut app, backend) = accounts_with_usage();
    press(&mut app, "l");
    screen(&mut app);
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(false);
    data.local_profiles = vec![
        LocalProfileRow {
            id: "p1".into(),
            tool: "Claude Code".into(),
            name: "p1".into(),
            path: "~/.claude".into(),
            value: "10M tok".into(),
            ..Default::default()
        },
        LocalProfileRow {
            id: "p2".into(),
            tool: "Codex".into(),
            name: "p2".into(),
            path: "~/.codex".into(),
            value: "5M tok".into(),
            ..Default::default()
        },
    ];
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });
    let first_shown = screen_at(&mut app, 120, 30);
    assert!(first_shown.contains("Path: ~/.claude"), "{first_shown}");
    press(&mut app, "down");
    let shown = screen_at(&mut app, 120, 30);
    assert!(shown.contains("Path: ~/.codex"), "{shown}");

    backend.pending.lock().unwrap().clear();
    press(&mut app, "4");
    assert!(screen(&mut app).contains("Accounts & Usage › Execution"));
    assert!(
        backend
            .pending
            .lock()
            .unwrap()
            .iter()
            .all(|(_, action)| !matches!(action, UsageAction::List)),
        "entering Execution lens must not fire UsageAction::List"
    );
    let exec_focus = app.shell.focus.current();
    let refresh_ticket = app.world.next_ticket();
    app.deliver(&Msg::UsageConnection {
        ticket: refresh_ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });
    assert_eq!(app.shell.focus.current(), exec_focus);

    press(&mut app, "esc");
    press(&mut app, "c");
    assert!(
        screen(&mut app).contains("Accounts & Usage › Execution"),
        "Go::Accounts {{ select: None }} should keep the previous lens"
    );
    press(&mut app, "esc");
    press(&mut app, "u");
    assert!(screen(&mut app).contains("Accounts & Usage › Priority"));
}

#[test]
fn execution_enter_when_empty_opens_add_form_and_m_does_not_bounce() {
    let (mut app, backend) = setup_boundary(Scenario::FirstUse);
    app.go(Go::Accounts { select: None });
    backend.pending.lock().unwrap().clear();
    press(&mut app, "4");
    press(&mut app, "m");
    assert!(screen(&mut app).contains("Accounts & Usage › Execution"));
    press(&mut app, "N");
    assert!(
        !screen(&mut app).contains("Usage accounts"),
        "Shift+N must not open legacy Usage accounts modal"
    );
    // Deliver an initial board so Board::view transitions from Loading to Rows.
    let (mut app2, backend2) = setup_boundary(Scenario::FirstUse);
    app2.go(Go::Accounts { select: None });
    let (init_ticket, _) = backend2.pending.lock().unwrap().pop().unwrap();
    app2.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(empty_board(true))),
    });
    press(&mut app2, "4");
    backend2.pending.lock().unwrap().clear();
    press(&mut app2, "n");
    connection_form_is_open(&mut app2);
    press(&mut app2, "esc");
    assert!(
        backend2
            .pending
            .lock()
            .unwrap()
            .iter()
            .any(|(_, action)| matches!(action, UsageAction::Board { .. })),
        "closing connect dialog from Execution should refresh board"
    );
    press(&mut app, "enter");
    assert!(screen(&mut app).contains("New account"));
}

#[test]
fn execution_lens_forwards_layer_open_and_background_saves() {
    use jackin_console::world::SaveSuccess;

    let (mut app, _) = accounts_with_usage();
    press(&mut app, "4");
    press(&mut app, "down shift+f10");
    let menu_shown = screen(&mut app);
    assert!(
        !menu_shown.contains("Show usage"),
        "managed Execution context menu must not offer Show usage bounce:\n{menu_shown}"
    );
    assert!(
        termrock::shell::App::page_under_layer(&app),
        "open Execution context menu must report layer_open() to App"
    );
    press(&mut app, "1");
    assert!(
        screen(&mut app).contains("Accounts & Usage › Execution"),
        "lens shortcut must not switch away from Execution while context menu is open"
    );

    press(&mut app, "down shift+f10 esc");
    assert!(
        screen(&mut app).contains("Accounts & Usage › Execution"),
        "Esc must close the Execution context menu without leaving the screen"
    );
    press(&mut app, "1");
    assert!(screen(&mut app).contains("Accounts & Usage › Priority"));

    let mut snap = jackin_console::sim::snapshot(&app.world);
    let mut extra = snap.accounts.accounts[0].clone();
    extra.id = "acct-bg-saved".into();
    extra.display_name = "bg-saved-exec".into();
    snap.accounts.accounts.push(extra);
    let ticket = app.world.next_ticket();
    app.deliver(&Msg::AccountsSaved {
        ticket,
        added: Some("acct-bg-saved".into()),
        result: Ok(SaveSuccess {
            snapshot: Box::new(snap),
            warning: None,
        }),
    });

    press(&mut app, "4");
    let exec_shown = screen(&mut app);
    assert!(
        exec_shown.contains("bg-saved-exec"),
        "AccountsSaved received while on Priority must apply to world:\n{exec_shown}"
    );
}

#[test]
fn local_profiles_lens_renders_and_jumps_to_linked_account() {
    use jackin_console::usage_connections::{BoardProvider, LocalProfileRow};
    let (mut app, backend) = accounts_with_usage();
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(true);
    let mut acct = usage_entry("acct-claude-work", "claude", "work@example.com");
    acct.summary = Box::new(["5h: 82% left".into()]);
    acct.linked_profiles = vec!["~/.claude2 (claude2)".into()];
    data.providers = vec![BoardProvider {
        id: "claude".into(),
        name: "Claude".into(),
        accounts: vec![acct],
        unavailable_reason: None,
    }];
    data.local_profiles = vec![LocalProfileRow {
        id: "claude2".into(),
        tool: "Claude Code".into(),
        name: "claude2".into(),
        path: "~/.claude2".into(),
        aliases: vec!["claude2".into()],
        active: true,
        routing: "OAuth · Claude".into(),
        linked_account: Some("acct-claude-work".into()),
        linked_label: Some("Claude · work@example.com".into()),
        value: "84.2M tok (30d)".into(),
        details: vec!["Top model: claude-sonnet-4-6".into()],
        tone: termrock::theme::Tone::Normal,
    }];
    app.deliver(&Msg::UsageConnection {
        ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });

    press(&mut app, "l");
    let shown = screen_at(&mut app, 120, 30);
    assert!(shown.contains("Claude Code"), "{shown}");
    assert!(shown.contains("~/.claude2"), "{shown}");
    assert!(shown.contains("84.2M tok (30d)"), "{shown}");
    assert!(shown.contains("Top model: claude-sonnet-4-6"), "{shown}");

    press(&mut app, "enter");
    let (ticket_all, action) = backend.pending.lock().unwrap().pop().expect("jump request");
    assert!(matches!(
        action,
        UsageAction::Board {
            priority: false,
            ..
        }
    ));
    data.priority = false;
    app.deliver(&Msg::UsageConnection {
        ticket: ticket_all,
        update: UsageUpdate::Board(Box::new(data)),
    });
    let shown_all = screen_at(&mut app, 120, 30);
    assert!(shown_all.contains("work@example.com"), "{shown_all}");
    assert!(
        shown_all.contains("Local profiles: ~/.claude2 (claude2)"),
        "{shown_all}"
    );
}

#[test]
fn closing_connect_during_initial_loading_reloads_board() {
    use jackin_console::usage_connections::BoardEdit;
    let (mut app, backend) = setup_boundary(Scenario::AccountsMixed);
    app.go(Go::Usage { select: None });
    let loading = screen(&mut app);
    assert!(loading.contains("Loading usage…"), "{loading}");

    let (init_ticket, init_action) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("initial board request");
    assert!(matches!(
        init_action,
        UsageAction::Board {
            priority: true,
            edit: BoardEdit::DefaultTab
        }
    ));

    // Open Connect while the board is still in View::Loading.
    press(&mut app, "n");
    connection_form_is_open(&mut app);

    // Initial board response arrives while Connect is open and is discarded.
    let mut data = empty_board(true);
    let mut row = board_metric(
        "zai",
        Some("owned"),
        "session",
        "Work quota",
        "Session",
        "42% left",
    );
    row.group = "Z.AI".into();
    data.rows = vec![row];
    app.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });

    // Closing Connect during View::Loading must restart the initial board load.
    press(&mut app, "esc");
    let mut reload_ticket = None;
    for (ticket, action) in backend.pending.lock().unwrap().drain(..) {
        if matches!(
            action,
            UsageAction::Board {
                priority: true,
                edit: BoardEdit::DefaultTab
            }
        ) {
            reload_ticket = Some(ticket);
        }
    }
    let reload_ticket =
        reload_ticket.expect("closing Connect during View::Loading must reload board");
    assert_ne!(reload_ticket, init_ticket);

    // Delivering the restarted board load leaves Loading usage… and renders rows.
    app.deliver(&Msg::UsageConnection {
        ticket: reload_ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });
    let shown = screen(&mut app);
    assert!(!shown.contains("Loading usage…"), "{shown}");
    assert!(shown.contains("42% left"), "{shown}");

    // Switching to All Accounts (BoardEdit::Read, View::Loading) and closing Connect
    // after a discarded response must reload with priority: false and BoardEdit::Read.
    press(&mut app, "a");
    let (all_ticket, all_action) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("all accounts request");
    assert!(matches!(
        all_action,
        UsageAction::Board {
            priority: false,
            edit: BoardEdit::Read
        }
    ));
    press(&mut app, "n");
    connection_form_is_open(&mut app);
    data.priority = false;
    app.deliver(&Msg::UsageConnection {
        ticket: all_ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });
    press(&mut app, "esc");
    let reload_all_ticket = backend
        .pending
        .lock()
        .unwrap()
        .drain(..)
        .find_map(|(ticket, action)| {
            matches!(
                action,
                UsageAction::Board {
                    priority: false,
                    edit: BoardEdit::Read
                }
            )
            .then_some(ticket)
        })
        .expect("closing Connect during All Accounts View::Loading must reload BoardEdit::Read");
    app.deliver(&Msg::UsageConnection {
        ticket: reload_all_ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });
    let shown_all = screen(&mut app);
    assert!(!shown_all.contains("Loading usage…"), "{shown_all}");
    assert!(shown_all.contains("42% left"), "{shown_all}");
}

#[test]
fn product_label_resolves_raw_slugs() {
    use jackin_console::usage_connections::product_label;
    assert_eq!(product_label("openai-platform"), "OpenAI Platform");
    assert_eq!(product_label("google-cloud-billing"), "Google Cloud");
    assert_eq!(product_label("zai"), "Z.AI");
    assert_eq!(product_label("codex"), "ChatGPT / Codex");
    assert_eq!(product_label("cursor"), "Cursor");
    assert_eq!(product_label("amp"), "Amp");
}

fn buffer_cell_for(
    app: &mut jackin_console::app::App,
    needle: &str,
) -> (ratatui::style::Color, ratatui::style::Color) {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).expect("test terminal");
    terminal
        .draw(|f| termrock::runtime::Application::render(app, f))
        .expect("draw");
    let buf = terminal.backend().buffer();
    for y in 0..buf.area.height {
        let row: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
        if let Some(byte_idx) = row.find(needle) {
            let x = row[..byte_idx].chars().count() as u16;
            let cell = &buf[(x, y)];
            return (cell.fg, cell.bg);
        }
    }
    panic!("needle {needle:?} not found in rendered buffer");
}

#[test]
fn board_reply_while_away_from_usage_screen_still_loads_on_return() {
    let (mut app, backend) = accounts_with_usage();
    let (init_ticket, _) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("initial board request");

    // Leave Accounts & Usage while still in View::Loading.
    app.go(Go::Manager);
    screen(&mut app);

    // Deliver the board response while on another screen.
    let mut data = empty_board(true);
    let mut row = board_metric(
        "zai",
        Some("owned"),
        "session",
        "Work quota",
        "Session",
        "42% left",
    );
    row.group = "Z.AI".into();
    data.rows = vec![row];
    app.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });

    // Returning to Accounts & Usage must show the loaded board, not View::Loading.
    app.go(Go::Accounts { select: None });
    let shown = screen(&mut app);
    assert!(!shown.contains("Loading usage…"), "{shown}");
    assert!(shown.contains("42% left"), "{shown}");
}

#[test]
fn selected_lens_button_neutralizes_under_modal() {
    let (mut app, backend) = accounts_with_usage();
    let (init_ticket, _) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("initial board request");
    app.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(empty_board(true))),
    });

    let accent = termrock::theme::Theme::for_level(termrock::theme::ColorLevel::TrueColor).accent;
    let (_fg_active, bg_active) = buffer_cell_for(&mut app, "1/p Priority");
    assert_eq!(bg_active, accent, "active lens button uses accent");

    press(&mut app, "n");
    connection_form_is_open(&mut app);
    let (fg_under_modal, bg_under_modal) = buffer_cell_for(&mut app, "1/p Priority");
    assert_ne!(
        bg_under_modal, accent,
        "selected lens must neutralize bg under modal"
    );
    assert_ne!(
        fg_under_modal, accent,
        "selected lens must neutralize fg under modal"
    );
}

#[test]
fn open_account_from_local_profiles_selects_unified_reading_member() {
    use jackin_console::usage_connections::LocalProfileRow;

    let (mut app, backend) = accounts_with_usage();
    let (init_ticket, _) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("initial board request");

    let mut data = empty_board(false);
    let mut other = board_metric(
        "zai",
        Some("zai-1"),
        "session",
        "Z.AI Account",
        "Session",
        "90% left",
    );
    other.group = "Z.AI".into();

    let mut unified = board_metric(
        "codex",
        None,
        "unified",
        "Unified Codex",
        "5h Window",
        "50% left",
    );
    unified.group = "ChatGPT / Codex".into();
    unified.members = vec![usage_entry("codex-member", "codex", "Codex Member")];

    data.rows = vec![other, unified];
    data.local_profiles = vec![LocalProfileRow {
        id: "prof-1".into(),
        tool: "Codex".into(),
        name: "default".into(),
        path: "~/.codex".into(),
        linked_account: Some("codex-member".into()),
        linked_label: Some("Codex Member".into()),
        routing: "Codex Member".into(),
        value: "Active".into(),
        ..Default::default()
    }];

    app.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(data.clone())),
    });

    press(&mut app, "3");
    click_text(&mut app, "Open account");
    if let Some((all_ticket, _)) = backend.pending.lock().unwrap().pop() {
        app.deliver(&Msg::UsageConnection {
            ticket: all_ticket,
            update: UsageUpdate::Board(Box::new(data)),
        });
    }

    let shown = screen(&mut app);
    assert!(shown.contains("Unified Codex"), "{shown}");
    assert!(shown.contains("5h Window"), "{shown}");
}

#[test]
fn preview_renders_distinct_exact_value_from_inspector() {
    let (mut app, backend) = accounts_with_usage();
    let (init_ticket, _) = backend
        .pending
        .lock()
        .unwrap()
        .pop()
        .expect("initial board request");

    let mut data = empty_board(true);
    let mut row = board_metric(
        "zai",
        Some("owned"),
        "session",
        "Work quota",
        "Session",
        "50%",
    );
    row.group = "Z.AI".into();
    row.exact_value = "50 / 100 requests".into();
    row.inspector = vec!["50 / 100 requests".into()];
    data.rows = vec![row];

    app.deliver(&Msg::UsageConnection {
        ticket: init_ticket,
        update: UsageUpdate::Board(Box::new(data)),
    });

    let shown = screen(&mut app);
    assert!(shown.contains("50 / 100 requests"), "{shown}");
}
