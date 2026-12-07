#![cfg(feature = "demo")]

use crate::common::{app_with, click_text, press, screen, screen_at};
use jackin_console::backend::{Backend, Completion, Effect, Ticket};
use jackin_console::domain::launch::LaunchContent;
use jackin_console::fixtures::{Scenario, world_for};
use jackin_console::launch::{LaunchFeed, LaunchTarget};
use jackin_console::panes::{PaneBody, PaneRequest, PaneSpawn};
use jackin_console::screens::Go;
use jackin_console::sim::SimBackend;
use jackin_console::usage_connections::{UsageAction, UsageConnections, UsageEntry, UsageUpdate};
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

fn accounts_with_usage() -> (jackin_console::app::App, Arc<Boundary>) {
    let scenario = Scenario::AccountsMixed;
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    let mut app = app_with(scenario, world);
    app.go(Go::Accounts { select: None });
    screen(&mut app);
    (app, backend)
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
    let scenario = Scenario::AccountsMixed;
    let mut world = world_for(scenario);
    let grants = world.accounts.clone();
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    let mut app = app_with(scenario, world);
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
    let saved = UsageUpdate::Saved(UsageEntry {
        id: "42".into(),
        label: "Work".into(),
        provider: "zai".into(),
        summary: Box::default(),
        details: vec!["Session · 12% used".into()],
        resets: vec![],
        hub: None,
        region: None,
        device_login: false,
        linked_profiles: vec![],
    });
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
    use jackin_console::usage_connections::{BoardEdit, BoardMetric, BoardSettings, UsageBoard};
    let scenario = Scenario::AccountsMixed;
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    let mut app = app_with(scenario, world);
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
    let mut data = UsageBoard {
        providers: vec![],
        priority: true,
        summary: "Two hours to reset".into(),
        notices: vec![],
        attention: vec![],
        empty: false,
        alerts: vec![],
        rows: vec![BoardMetric {
            member_preferences: Vec::new(),
            account: Some("owned".into()),
            members: vec![],
            provider: "zai".into(),
            metric: "session".into(),
            title: "Work quota".into(),
            label: "Session".into(),
            bounded: true,
            value: "0% remaining".into(),
            exact_value: String::new(),
            group: "Pinned".into(),
            bar: Some((0, None)),
            severity: termrock::theme::Tone::Warning,
            reset: None,
            inspector: vec![],
            details: vec!["Last good response".into()],
            pinned: true,
        }],
        share: "{}".into(),
        settings: BoardSettings {
            flags: vec![("remaining", "Remaining", true)],
            warning: 35,
            critical: 10,
            hidden: vec![],
            proxy: false,
        },
        local_profiles: vec![],
    };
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
    data.attention.push(UsageEntry {
        id: "failed".into(),
        provider: "claude".into(),
        label: "Fix target".into(),
        summary: Box::default(),
        details: vec!["Sign in again required".into()],
        resets: vec![],
        hub: None,
        region: None,
        device_login: false,
        linked_profiles: vec![],
    });
    send(&mut app, &data);
    activate(&mut app, ROOT, "more");
    activate(&mut app, ROOT, "fix");
    assert!(screen(&mut app).contains("Sign in again required"));
    let focus = app.shell.focus.current();
    send(&mut app, &data);
    assert_eq!(app.shell.focus.current(), focus);
    press(&mut app, "esc");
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
    send(&mut app, &data);
    assert!(screen(&mut app).contains("0% remaining"));
    activate(&mut app, ROOT, "save");
    data.attention.clear();
    data.empty = true;
    data.rows.clear();
    send(&mut app, &data);
    activate(&mut app, ROOT, "add");
    assert!(screen(&mut app).contains("Add usage account"));
    press(&mut app, "esc");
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
    use jackin_console::usage_connections::{
        BoardEdit, BoardMetric, BoardProvider, BoardSettings, UsageBoard,
    };
    let scenario = Scenario::AccountsMixed;
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    let mut app = app_with(scenario, world);
    app.go(Go::Usage { select: None });
    screen(&mut app);
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let settings = BoardSettings {
        flags: vec![("remaining", "Remaining", true)],
        warning: 35,
        critical: 10,
        hidden: vec![],
        proxy: false,
    };
    let entry = |id: &str, provider: &str, label: &str| UsageEntry {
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
    };
    let metric = |provider: &str, account: &str, label: &str, value: &str| BoardMetric {
        member_preferences: Vec::new(),
        account: Some(account.into()),
        members: vec![],
        provider: provider.into(),
        metric: label.into(),
        title: label.into(),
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
    };
    let long_account = "Alexander Verylongaccountname Person";
    let long_reading = "Weekly session usage window";
    let mut data = UsageBoard {
        providers: vec![
            BoardProvider {
                id: "claude".into(),
                name: "Claude".into(),
                accounts: vec![entry("a1", "claude", long_account)],
                unavailable_reason: None,
            },
            BoardProvider {
                id: "zai".into(),
                name: "ZAI".into(),
                accounts: vec![entry("a2", "zai", "Work")],
                unavailable_reason: None,
            },
        ],
        priority: false,
        summary: "All Usage".into(),
        notices: vec![],
        attention: vec![],
        empty: false,
        alerts: vec![],
        rows: vec![
            metric("zai", "a2", "Session", "90% remaining"),
            metric("claude", "a1", long_reading, "10% remaining"),
        ],
        share: "{}".into(),
        settings,
        local_profiles: vec![],
    };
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
    let scenario = Scenario::FirstUse;
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend;
    let mut app = app_with(scenario, world);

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
        accounts: vec![UsageEntry {
            id: "a1".into(),
            provider: "claude".into(),
            label: "work".into(),
            summary: Box::default(),
            details: vec![],
            resets: vec![],
            hub: None,
            region: None,
            device_login: false,
            linked_profiles: vec![],
        }],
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
    use jackin_console::usage_connections::{BoardMetric, BoardProvider};
    let (mut app, backend) = accounts_with_usage();
    press(&mut app, "a");
    let (ticket, _) = backend.pending.lock().unwrap().pop().unwrap();
    let mut data = empty_board(false);
    data.providers = vec![BoardProvider {
        id: "claude".into(),
        name: "Claude".into(),
        accounts: vec![UsageEntry {
            id: "a1".into(),
            provider: "claude".into(),
            label: "work".into(),
            summary: Box::default(),
            details: vec![],
            resets: vec![],
            hub: None,
            region: None,
            device_login: false,
            linked_profiles: vec!["~/.claude2 (claude2)".into()],
        }],
        unavailable_reason: None,
    }];
    let mk_metric = |metric: &str, label: &str| BoardMetric {
        member_preferences: Vec::new(),
        account: Some("a1".into()),
        members: vec![],
        provider: "claude".into(),
        metric: metric.into(),
        title: "work".into(),
        label: label.into(),
        bounded: true,
        value: "80% left".into(),
        exact_value: String::new(),
        group: "Claude".into(),
        bar: Some((20, None)),
        severity: termrock::theme::Tone::Normal,
        reset: None,
        inspector: vec![],
        details: vec![],
        pinned: false,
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
    let scenario = Scenario::FirstUse;
    let mut world = world_for(scenario);
    let backend = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world.backend = backend.clone();
    let mut app = app_with(scenario, world);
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
    let mut world2 = world_for(Scenario::FirstUse);
    let backend2 = Arc::new(Boundary {
        pending: Mutex::default(),
        opened: AtomicUsize::new(0),
        sim: SimBackend::shared(),
    });
    world2.backend = backend2.clone();
    let mut app2 = app_with(Scenario::FirstUse, world2);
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
    data.providers = vec![BoardProvider {
        id: "claude".into(),
        name: "Claude".into(),
        accounts: vec![UsageEntry {
            id: "acct-claude-work".into(),
            provider: "claude".into(),
            label: "work@example.com".into(),
            summary: Box::new(["5h: 82% left".into()]),
            details: vec![],
            resets: vec![],
            hub: None,
            region: None,
            device_login: false,
            linked_profiles: vec!["~/.claude2 (claude2)".into()],
        }],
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
fn product_label_resolves_raw_slugs() {
    use jackin_console::usage_connections::product_label;
    assert_eq!(product_label("openai-platform"), "OpenAI Platform");
    assert_eq!(product_label("google-cloud-billing"), "Google Cloud");
    assert_eq!(product_label("zai"), "Z.AI");
    assert_eq!(product_label("codex"), "ChatGPT / Codex");
    assert_eq!(product_label("cursor"), "Cursor");
    assert_eq!(product_label("amp"), "Amp");
}
