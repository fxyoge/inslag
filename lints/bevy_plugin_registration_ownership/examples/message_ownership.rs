#![expect(dead_code)]

use bevy_app::{App, Plugin};
use bevy_ecs::message::Message;

mod feature {
    use super::*;

    pub struct FeaturePlugin;

    impl Plugin for FeaturePlugin {
        fn build(&self, _: &mut App) {}
    }

    #[derive(Message)]
    pub struct Frame;
}

mod host {
    use super::*;

    struct HostPlugin;

    impl Plugin for HostPlugin {
        fn build(&self, app: &mut App) {
            app.add_message::<feature::Frame>();
        }
    }
}

fn main() {}
