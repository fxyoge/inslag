#![allow(dead_code)]

use bevy_app::{App, Plugin, SubApp};
use bevy_ecs::prelude::*;
use state_tree::{Activity, StateTreeActivity, StateTreeBinding, StateTreeEvent, StateTreeExt};

mod feature {
    use super::*;

    pub struct FeaturePlugin;

    impl Plugin for FeaturePlugin {
        fn build(&self, _: &mut App) {}
    }

    #[derive(Default, Resource)]
    pub struct Cache;

    #[derive(Event, StateTreeEvent)]
    #[state_tree(name = "feature.signal", broadcast)]
    pub struct Signal;

    #[derive(Message)]
    pub struct Frame;

    #[derive(Message, state_tree::StateTreeInput)]
    pub struct Refresh;

    #[derive(state_tree::StateTreeInput)]
    pub struct Job;

    impl StateTreeActivity for Job {
        type Output = ();
        type Error = ();
    }

    #[derive(EntityEvent, StateTreeEvent)]
    #[state_tree(name = "feature.sampled")]
    pub struct Sampled {
        pub entity: Entity,
    }

    #[derive(state_tree::StateTreeInput)]
    pub struct Binding;

    impl StateTreeBinding for Binding {
        type Value = u8;
        type Event = Sampled;

        fn event(&self, entity: Entity, _: &Self::Value) -> Self::Event {
            Sampled { entity }
        }
    }

    pub fn observe(_: On<Signal>) {}
}

struct HostPlugin;

impl Plugin for HostPlugin {
    fn build(&self, app: &mut App) {
        use feature::*;
        type HostApp = App;
        type Alias = Cache;

        HostApp::init_resource::<Alias>(app);
        app.add_message::<Frame>();
        StateTreeExt::add_state_tree_event::<Signal>(app);
        app.add_state_tree_effect::<Refresh>("feature.refresh");
        app.world_mut()
            .add_state_tree_activity(Activity::<Job>::new("feature.job"));
        app.add_state_tree_global_binding::<Binding, _, _>("feature.binding", || 0);

        let mut render = SubApp::new();
        render.add_observer(observe);
    }
}

fn main() {}
