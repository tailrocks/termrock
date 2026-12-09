use std::sync::{Arc, Mutex};

use jackin_console::backend::{Backend, Completion, Effect};
use jackin_console::domain::instance::Instance;
use jackin_console::domain::launch::LaunchContent;
use jackin_console::domain::tuple::{AccountRequirement, TupleIdentity};
use jackin_console::launch::{LaunchFeed, LaunchTarget};
use jackin_console::panes::{PaneBody, PaneRequest, PaneSpawn};
use jackin_console::sim::SimBackend;
use jackin_console::world::World;

#[derive(Debug)]
pub struct LaunchRecorder {
    inner: Arc<dyn Backend>,
    pub targets: Mutex<Vec<LaunchTarget>>,
}

impl LaunchRecorder {
    pub fn install(world: &mut World) -> Arc<Self> {
        let recorder = Arc::new(Self {
            inner: SimBackend::shared(),
            targets: Mutex::new(vec![]),
        });
        world.backend = recorder.clone();
        recorder
    }

    pub fn count(&self) -> usize {
        self.targets.lock().expect("launch records").len()
    }
}

impl Backend for LaunchRecorder {
    fn perform(&self, effect: &Effect, world: &World) -> Option<Completion> {
        self.inner.perform(effect, world)
    }

    fn launch_content(&self) -> Arc<LaunchContent> {
        self.inner.launch_content()
    }

    fn account_requirement(&self, tuple: TupleIdentity) -> AccountRequirement {
        self.inner.account_requirement(tuple)
    }

    fn launch(&self, world: &World, target: &LaunchTarget) -> Box<dyn LaunchFeed> {
        self.targets
            .lock()
            .expect("launch records")
            .push(target.clone());
        self.inner.launch(world, target)
    }

    fn spawn_pane(&self, request: &PaneRequest, spawn: PaneSpawn) -> Box<dyn PaneBody> {
        self.inner.spawn_pane(request, spawn)
    }

    fn initial_panes(&self, instance: &Instance) -> Vec<PaneRequest> {
        self.inner.initial_panes(instance)
    }
}
