#![feature(default_field_values, rustc_private)]

extern crate rustc_ast;
extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

mod registration;
mod test_scopes;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use registration::{Call, Target};
use rustc_errors::DiagDecorator;
use rustc_hir::{
    Expr,
    def::DefKind,
    def_id::{CrateNum, DefId, LocalDefId},
};
use rustc_lint::{LateContext, LateLintPass, LintContext};
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::Span;
use test_scopes::TestScopes;

rustc_lint::declare_lint! {
    pub BEVY_PLUGIN_REGISTRATION_OWNERSHIP,
    Warn,
    "Bevy plugins register items belonging to another module's plugins"
}

type PluginModules = HashMap<DefId, Vec<DefId>>;

struct PluginRegistrationOwnership {
    test_scopes: Arc<Mutex<Vec<Span>>>,
    modules: HashMap<DefId, PluginModules>,
}

rustc_lint::impl_lint_pass!(PluginRegistrationOwnership => [BEVY_PLUGIN_REGISTRATION_OWNERSHIP]);
dylint_linting::dylint_library!();

#[unsafe(no_mangle)]
pub fn register_lints(_: &rustc_session::Session, store: &mut rustc_lint::LintStore) {
    let scopes = Arc::new(Mutex::new(Vec::new()));
    let early_scopes = Arc::clone(&scopes);
    store.register_pre_expansion_lint_pass(Box::new(move || {
        Box::new(TestScopes(Arc::clone(&early_scopes)))
    }));
    store.register_lints(&[BEVY_PLUGIN_REGISTRATION_OWNERSHIP]);
    store.register_late_lint_pass(Box::new(move |_| {
        Box::new(PluginRegistrationOwnership {
            test_scopes: Arc::clone(&scopes),
            modules: HashMap::new(),
        })
    }));
}

impl<'tcx> LateLintPass<'tcx> for PluginRegistrationOwnership {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        if expr.span.from_expansion() {
            return;
        }
        let Some(call) = Call::resolve(cx.typeck_results(), expr) else {
            return;
        };
        let tcx = cx.tcx;
        let body = tcx.hir_enclosing_body_owner(expr.hir_id);
        let Some((plugin, plugin_trait)) = plugin_hook(tcx, body) else {
            return;
        };
        let targets = call.registration_targets(cx);
        if targets.is_empty() {
            return;
        }
        let test_scopes = self.test_scopes.lock().unwrap();
        if test_scopes::contains(cx, expr.hir_id, expr.span, &test_scopes) {
            return;
        }
        let modules = self
            .modules
            .entry(plugin_trait)
            .or_insert_with(|| plugin_modules(cx, plugin_trait, &test_scopes));
        for target in targets {
            let Some((module, candidates)) = nearest_plugins(tcx, modules, target.def) else {
                continue;
            };
            if !candidates.contains(&plugin) {
                report(cx, target, plugin, module, candidates);
            }
        }
    }
}

fn canonical(tcx: TyCtxt<'_>, krate: CrateNum, name: &str, path: &[&str]) -> Option<DefId> {
    if tcx.crate_name(krate).as_str() != name {
        return None;
    }
    let mut module = krate.as_def_id();
    for segment in path {
        let children = if let Some(local) = module.as_local() {
            tcx.module_children_local(local)
        } else {
            tcx.module_children(module)
        };
        module = children
            .iter()
            .find(|child| child.ident.name.as_str() == *segment)?
            .res
            .opt_def_id()?;
    }
    Some(module)
}

fn defining_module(tcx: TyCtxt<'_>, mut def: DefId) -> DefId {
    while tcx.def_kind(def) != DefKind::Mod {
        def = tcx.parent(def);
    }
    def
}

fn plugin_module(tcx: TyCtxt<'_>, plugin: DefId) -> DefId {
    let module = defining_module(tcx, plugin);
    if let Some(parent) = tcx.opt_parent(module)
        && tcx.item_name(module).as_str() == "plugins"
    {
        // A feature's plugins.rs wires up the feature rather than defining a child feature.
        parent
    } else {
        module
    }
}

fn plugin_type(tcx: TyCtxt<'_>, implementation: DefId) -> Option<DefId> {
    let self_ty = tcx
        .type_of(implementation)
        .instantiate_identity()
        .skip_norm_wip();
    if let ty::Adt(adt, _) = self_ty.kind()
        && adt.did().is_local()
    {
        Some(adt.did())
    } else {
        None
    }
}

fn plugin_hook(tcx: TyCtxt<'_>, body: LocalDefId) -> Option<(DefId, DefId)> {
    let body = body.to_def_id();
    let method = tcx.opt_associated_item(body)?.trait_item_def_id()?;
    if !matches!(
        tcx.item_name(method).as_str(),
        "build" | "finish" | "cleanup"
    ) {
        return None;
    }
    let trait_id = tcx.parent(method);
    if canonical(tcx, trait_id.krate, "bevy_app", &["Plugin"]) != Some(trait_id) {
        return None;
    }
    Some((plugin_type(tcx, tcx.parent(body))?, trait_id))
}

fn plugin_modules(
    cx: &LateContext<'_>,
    plugin_trait: DefId,
    test_scopes: &[Span],
) -> PluginModules {
    let tcx = cx.tcx;
    let mut modules = PluginModules::new();
    for &implementation in tcx.local_trait_impls(plugin_trait) {
        if let Some(plugin) = plugin_type(tcx, implementation.to_def_id())
            && !test_scopes::contains(
                cx,
                tcx.local_def_id_to_hir_id(implementation),
                tcx.def_span(implementation),
                test_scopes,
            )
        {
            let plugins = modules.entry(plugin_module(tcx, plugin)).or_default();
            if !plugins.contains(&plugin) {
                plugins.push(plugin);
            }
        }
    }
    for plugins in modules.values_mut() {
        plugins.sort_by_key(|plugin| tcx.def_span(*plugin).lo());
    }
    modules
}

fn nearest_plugins<'a>(
    tcx: TyCtxt<'_>,
    modules: &'a PluginModules,
    target: LocalDefId,
) -> Option<(DefId, &'a [DefId])> {
    let mut module = defining_module(tcx, target.to_def_id());
    while let Some(parent) = tcx.opt_parent(module) {
        if let Some(plugins) = modules.get(&module) {
            return Some((module, plugins));
        }
        module = parent;
    }
    // Crates can have several plugins without carving the crate root into another feature.
    None
}

fn report(
    cx: &LateContext<'_>,
    target: Target,
    plugin: DefId,
    module: DefId,
    candidates: &[DefId],
) {
    let tcx = cx.tcx;
    let path = |id| tcx.def_path_str(id);
    let definition = target.def.to_def_id();
    let item = tcx.item_name(definition);
    let module_path = path(module);
    let destination = match candidates {
        [only] => format!("`{}`", path(*only)),
        [first, second] => format!("`{}` or `{}`", path(*first), path(*second)),
        _ => format!("a plugin in `{module_path}`"),
    };
    cx.emit_span_lint(
        BEVY_PLUGIN_REGISTRATION_OWNERSHIP,
        target.span,
        DiagDecorator(|diag| {
            diag.primary_message(format!(
                "`{}` registers `{}`; only plugins in `{module_path}` should register it",
                path(plugin),
                path(definition),
            ));
            diag.help(format!("register `{item}` in {destination}"));
            let caller_module = plugin_module(tcx, plugin);
            if tcx.opt_parent(caller_module).is_some() {
                let caller_path = path(caller_module);
                let role = target.role;
                diag.help(format!(
                    "if `{item}` is {role} that belongs to `{caller_path}` rather than `{module_path}`, move its definition to `{caller_path}`"
                ));
            }
        }),
    );
}

#[cfg(test)]
mod tests;
