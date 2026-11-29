#![allow(dead_code)]
#![deny(unfulfilled_lint_expectations)]

use bevy_app::{App, Plugin, Update};

mod feature {
    use super::*;

    struct FeaturePlugin;

    impl Plugin for FeaturePlugin {
        fn build(&self, _: &mut App) {}
    }

    pub(super) fn run() {}
}

struct HostPlugin;

impl Plugin for HostPlugin {
    fn build(&self, app: &mut App) {
        #[cfg_attr(
            dylint_lib = "bevy_plugin_registration_ownership",
            expect(bevy_plugin_registration_ownership)
        )]
        app.add_systems(Update, feature::run);
    }
}

fn main() {}
