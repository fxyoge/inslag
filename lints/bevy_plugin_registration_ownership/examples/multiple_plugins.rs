#![expect(dead_code)]

use bevy_app::{App, Plugin, Update};

mod a {
    use super::*;

    struct PluginA;

    impl Plugin for PluginA {
        fn build(&self, _: &mut App) {}

        fn finish(&self, app: &mut App) {
            App::add_systems(app, Update, b::tick);
        }
    }

    mod b {
        use super::*;

        struct PluginB;

        impl Plugin for PluginB {
            fn build(&self, _: &mut App) {}
        }

        struct PluginExtra;

        impl Plugin for PluginExtra {
            fn build(&self, _: &mut App) {}
        }

        pub(super) fn tick() {}
    }
}

fn main() {}
