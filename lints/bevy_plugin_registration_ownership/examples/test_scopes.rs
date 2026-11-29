#![allow(dead_code)]

use bevy_app::{App, Plugin};

#[cfg(test)]
mod white_box {
    use super::*;
    use bevy_app::Update;

    struct TestPlugin;

    impl Plugin for TestPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(Update, feature::tick);
        }
    }

    #[test]
    fn schedules_feature_in_isolation() {
        App::new().add_plugins(TestPlugin).update();
    }
}

mod feature {
    use super::*;

    struct FeaturePlugin;

    impl Plugin for FeaturePlugin {
        fn build(&self, _: &mut App) {}
    }

    pub(super) fn tick() {}
}

fn main() {}
