#![expect(dead_code)]

use bevy_app::{App, Plugin, Update};
use bevy_ecs::schedule::IntoScheduleConfigs;

mod a {
    use super::*;

    struct PluginA;

    impl Plugin for PluginA {
        fn build(&self, app: &mut App) {
            use b::tick as update;

            app.add_systems(Update, (local, update).chain().run_if(b::ready));
        }
    }

    fn local() {}

    mod b {
        use super::*;

        struct PluginB;

        impl Plugin for PluginB {
            fn build(&self, _: &mut App) {}
        }

        pub(super) fn ready() -> bool {
            true
        }

        pub(super) fn tick() {}
    }
}

fn main() {}
