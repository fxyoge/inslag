macro_rules! examples {
    ($($name:ident),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                dylint_testing::ui_test_example(env!("CARGO_PKG_NAME"), stringify!($name));
            }
        )+
    };
}

examples!(
    wrong_plugin,
    multiple_plugins,
    local_plugins,
    registrations,
    message_ownership,
    lint_levels
);

#[test]
fn test_scopes() {
    dylint_testing::ui::Test::example(env!("CARGO_PKG_NAME"), "test_scopes")
        .rustc_flags(["--test"])
        .run();
}
