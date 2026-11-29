#![expect(dead_code)]

use bevy_app::{App, Plugin, Update};
use bevy_ecs::schedule::IntoScheduleConfigs;

struct RootPlugin;

impl Plugin for RootPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(feature::FeaturePlugin);
        app.add_systems(Update, root.after(feature::wiring::step));
    }
}

fn root() {}
fn shared() {}

mod feature {
    use super::*;
    pub(super) use plugins::FeaturePlugin;

    mod plugins {
        use super::*;

        pub(crate) struct FeaturePlugin;

        impl Plugin for FeaturePlugin {
            fn build(&self, app: &mut App) {
                app.add_systems(Update, (wiring::step, shared));
            }
        }
    }

    pub(super) mod wiring {
        pub fn step() {}
    }

    struct AnotherPlugin;

    impl Plugin for AnotherPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(Update, sibling);
        }
    }

    fn sibling() {}
}

fn main() {
    App::new().add_plugins(RootPlugin);
}
