use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use rustc_hir::HirId;
use rustc_lint::{EarlyContext, EarlyLintPass, LateContext, LintContext};
use rustc_span::{Span, sym};

pub(crate) struct TestScopes(pub Arc<Mutex<Vec<Span>>>);

rustc_lint::impl_lint_pass!(TestScopes => []);

impl EarlyLintPass for TestScopes {
    fn check_item(&mut self, _: &EarlyContext<'_>, item: &rustc_ast::Item) {
        if item.attrs.iter().any(|attr| {
            attr.has_name(sym::test)
                || (attr.has_name(sym::cfg)
                    && attr
                        .meta_item_list()
                        .is_some_and(|items| items.len() == 1 && items[0].has_name(sym::test)))
        }) {
            self.0.lock().unwrap().push(item.span);
        }
    }
}

pub(crate) fn contains(cx: &LateContext<'_>, id: HirId, span: Span, scopes: &[Span]) -> bool {
    let file = cx.sess().source_map().lookup_source_file(span.lo());
    let name = file.name.prefer_local_unconditionally().to_string();
    let path = Path::new(&name);
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "tests.rs" || name.ends_with("_tests.rs"))
        || path.components().any(|part| part.as_os_str() == "tests")
        || (!scopes.is_empty()
            && std::iter::once(id)
                .chain(cx.tcx.hir_parent_iter(id).map(|(id, _)| id))
                .any(|id| {
                    scopes
                        .iter()
                        .any(|scope| scope.contains(cx.tcx.hir_span(id)))
                }))
}
