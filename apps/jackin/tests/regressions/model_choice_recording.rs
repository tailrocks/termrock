use jackin_console::app::App;
use jackin_console::domain::account::{
    Account, CredentialSource, Lifecycle, ValidationLevel, ValidationState,
};
use jackin_console::domain::agent::{Agent, Provider};
use jackin_console::domain::instance::InstanceEntry;
use jackin_console::domain::surfaces::{LiveFacts, Surfaces};
use jackin_console::domain::tuple::{InstanceChoice, ModelChoice, TupleOffer};
use jackin_console::fixtures::{Scenario, app_with_world, world_for};
use jackin_console::screens::Go;
use jackin_console::sim::SimBackend;
use jackin_console::world::World;
use termrock::core::event::Input;
use termrock::motion::Motion;
use termrock::runtime::Application;
use termrock::theme::{ColorLevel, Theme};

use crate::common::launch_recorder::LaunchRecorder;

fn ready_account(id: &str, name: &str, provider: Provider) -> Account {
    let mut account = Account::registered(
        id,
        name,
        provider,
        CredentialSource::PlainApiKey {
            fingerprint: format!("fixture-{id}"),
            tail: "test".into(),
        },
    );
    account.lifecycle = Lifecycle::Available;
    account.default_for_provider = true;
    account.validation = ValidationState::Valid(ValidationLevel::IdentityAuthenticated);
    account
}

fn live_tuple_world(tuples: Vec<TupleOffer>, accounts: Vec<Account>) -> World {
    let mut world = world_for(Scenario::Returning);
    world.surfaces = Surfaces::openshell(LiveFacts {
        version: "test".into(),
        config_path: "/tmp/jackin-test.toml".into(),
        gateway: None,
    });
    world.surfaces.tuples = tuples;
    jackin_console::domain::openshell::global(&mut world.global);
    let providers: Vec<Provider> = accounts.iter().map(|account| account.provider).collect();
    world
        .accounts
        .accounts
        .retain(|existing| !providers.contains(&existing.provider));
    for account in accounts {
        world.accounts.insert(account);
    }
    world.backend = SimBackend::shared();
    world
}

fn started(world: World) -> App {
    app_with_world(
        Scenario::LaunchChecks,
        world,
        Motion::Reduced,
        0,
        Theme::for_level(ColorLevel::TrueColor),
    )
}

fn tick_until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    for _ in 0..600 {
        if done(app) {
            return;
        }
        Application::handle(app, Input::Tick);
    }
    panic!("never reached: {what}");
}

#[test]
fn automatic_and_explicit_model_choices_survive_simulated_launch_recording() {
    for model in [
        ModelChoice::Automatic("dummy-model".into()),
        ModelChoice::Explicit("dummy-model".into()),
    ] {
        let mut world = live_tuple_world(
            vec![TupleOffer::supported(
                Agent::Codex,
                Provider::OpenAi,
                &["dummy-model"],
            )],
            vec![ready_account(
                "acct-codex-primary",
                "Codex primary",
                Provider::OpenAi,
            )],
        );
        let recorder = LaunchRecorder::install(&mut world);
        let mut app = started(world);
        let choice = InstanceChoice {
            agent: Agent::Codex,
            provider: Provider::OpenAi,
            account: Some("acct-codex-primary".into()),
            model: model.clone(),
        };
        app.go(Go::LaunchMany {
            workspace: Some(1),
            role: "the-architect".into(),
            instances: vec![choice],
            task: None,
        });
        tick_until(&mut app, "the launch result is recorded", |app| {
            app.world.instances.iter().any(|instance| {
                instance.as_available().is_some_and(|instance| {
                    instance
                        .agents
                        .iter()
                        .any(|agent| agent.model == "dummy-model")
                })
            })
        });
        let targets = recorder.targets.lock().expect("launch records").clone();
        let [target] = targets.as_slice() else {
            panic!("one launch target expected");
        };
        assert_eq!(target.instances[0].model, model);
        let recorded = app
            .world
            .instances
            .iter()
            .filter_map(InstanceEntry::as_available)
            .find(|instance| {
                instance
                    .agents
                    .iter()
                    .any(|agent| agent.model == "dummy-model")
            })
            .expect("simulated launch record");
        let [agent] = recorded.agents.as_slice() else {
            panic!("one recorded agent expected");
        };
        assert_eq!(agent.model, "dummy-model");
        assert_eq!(agent.model_choice, model);
    }
}
