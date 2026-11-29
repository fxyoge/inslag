# bevy_plugin_registration_ownership

### What it does

Checks for Bevy plugins that register items belonging to another module's plugins. This includes:

- Systems added with `add_systems`, including systems in tuples and chains.
- App-wide observers, resource initialization, and messages.
- State-tree events, effects, activities, and global bindings.

An item belongs to the nearest enclosing module with a plugin. Any plugin in that module can register it, including plugins defined in its `plugins.rs`. Items from other crates and references used only for scheduling are not flagged.

### Why is this bad?

Installing a feature's plugin should be enough to use it. Registering its systems or messages elsewhere makes the feature depend on wiring its callers may not know about.

### Example

```rust,no_run
use bevy_app::{App, Plugin, Update};

struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, combat::tick);
    }
}

mod combat {
    use super::*;

    pub(super) struct CombatPlugin;

    impl Plugin for CombatPlugin {
        fn build(&self, _: &mut App) {}
    }

    pub(super) fn tick() {}
}
```

Use instead:

```rust,no_run
use bevy_app::{App, Plugin, Update};

struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(combat::CombatPlugin);
    }
}

mod combat {
    use super::*;

    pub(super) struct CombatPlugin;

    impl Plugin for CombatPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(Update, tick);
        }
    }

    fn tick() {}
}
```
