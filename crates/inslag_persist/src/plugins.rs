use bevy_app::{Last, PreStartup};
use bevy_time::{Real, Time};

use super::*;
use crate::{
    backend::Storage,
    lifecycle::{CheckReadiness, SaveSession, has_work, process, update_interval},
};
use std::sync::Arc;

#[derive(Default)]
pub struct SaveContext {
    metadata: SaveMetadata,
}

impl SaveContext {
    pub fn insert_metadata(&mut self, key: impl Into<String>, value: impl Into<Vec<u8>>) {
        self.metadata.0.insert(key.into(), value.into());
    }
}

type OnSave = dyn Fn(&World, &mut SaveContext) + Send + Sync;

#[derive(Resource)]
pub(crate) struct SaveHook(Arc<OnSave>);

impl SaveHook {
    pub(crate) fn run(world: &World) -> SaveMetadata {
        let mut context = SaveContext::default();
        if let Some(hook) = world.get_resource::<Self>() {
            (hook.0)(world, &mut context);
        }
        context.metadata
    }
}

pub struct SavePlugin {
    storage: Box<dyn Fn() -> Storage + Send + Sync>,
    interval: Option<Duration>,
    readiness: Option<ConfigureReadiness>,
    on_save: Option<Arc<OnSave>>,
}

impl SavePlugin {
    #[cfg_attr(
        not(any(
            all(feature = "sqlite", not(target_family = "wasm")),
            all(feature = "indexeddb", target_arch = "wasm32", target_os = "unknown")
        )),
        expect(dead_code, reason = "no backend enabled")
    )]
    pub(crate) fn new(storage: impl Fn() -> Storage + Send + Sync + 'static) -> Self {
        Self {
            storage: Box::new(storage),
            interval: None,
            readiness: None,
            on_save: None,
        }
    }

    /// Save at a real-time interval, even while the simulation is paused.
    ///
    /// Install [`TimePlugin`](bevy_time::TimePlugin) first. The interval must be nonzero.
    pub fn autosave(mut self, interval: Duration) -> Self {
        assert!(!interval.is_zero(), "autosave interval must be positive");
        self.interval = Some(interval);
        self
    }

    /// Allow loading and saving only while this condition is true.
    ///
    /// Use this to wait for assets or other setup.
    pub fn enabled_when<M>(
        mut self,
        condition: impl SystemCondition<M> + Clone + Send + Sync + 'static,
    ) -> Self {
        self.readiness = Some(Box::new(move |app| {
            app.add_systems(
                CheckReadiness,
                condition.clone().pipe(lifecycle::set_enabled),
            );
        }));
        self
    }

    pub fn on_save(
        mut self,
        hook: impl Fn(&World, &mut SaveContext) + Send + Sync + 'static,
    ) -> Self {
        self.on_save = Some(Arc::new(hook));
        self
    }
}

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<identity::Identities>()
            .init_resource::<registration::Registry>()
            .init_resource::<SaveStatus>()
            .insert_resource((self.storage)());
        assert!(
            self.interval.is_none() || app.world().contains_resource::<Time<Real>>(),
            "autosave requires TimePlugin before SavePlugin"
        );
        app.init_schedule(SaveOpened)
            .init_schedule(SaveClosed)
            .init_schedule(CheckReadiness)
            .configure_sets(SaveOpened, (SaveSet::Rebuild, SaveSet::Ready).chain())
            .configure_sets(SaveClosed, (SaveSet::Rebuild, SaveSet::Ready).chain())
            .add_message::<SaveRequest>()
            .add_message::<SaveCompleted>()
            .init_resource::<SaveSettings>()
            .insert_resource(SaveSession::default())
            .add_systems(PreStartup, registration::initialize)
            .add_systems(
                Last,
                (
                    update_interval,
                    process.run_if(has_work.or_eager(on_message::<SaveRequest>)),
                )
                    .chain()
                    .in_set(SaveSet::Save),
            );
        if self.interval.is_some() {
            app.insert_resource(SaveSettings {
                interval: self.interval,
            });
        }
        if let Some(hook) = &self.on_save {
            app.insert_resource(SaveHook(hook.clone()));
        }
        let mut declarations: Vec<_> = inventory::iter::<registration::Declaration>
            .into_iter()
            .collect();
        declarations.sort_by_key(|declaration| declaration.key);
        for declaration in declarations {
            (declaration.install)(app);
        }
        if let Some(readiness) = &self.readiness {
            readiness(app);
        }
    }
}
