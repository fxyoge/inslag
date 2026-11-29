use rustc_hir::{
    BindingMode, Expr, ExprKind, Node, PatKind,
    def::{DefKind, Res},
    def_id::{DefId, LocalDefId},
};
use rustc_lint::LateContext;
use rustc_middle::ty::{self, GenericArgs, Ty, TyCtxt, TypeckResults};
use rustc_span::Span;

use crate::canonical;

pub(crate) struct Call<'tcx> {
    method: DefId,
    generic_args: GenericArgs<'tcx>,
    receiver: Option<&'tcx Expr<'tcx>>,
    arguments: &'tcx [Expr<'tcx>],
    span: Span,
}

impl<'tcx> Call<'tcx> {
    pub fn resolve(typeck: &TypeckResults<'tcx>, expr: &'tcx Expr<'tcx>) -> Option<Self> {
        match expr.kind {
            ExprKind::MethodCall(segment, receiver, arguments, _) => Some(Self {
                method: typeck.type_dependent_def_id(expr.hir_id)?,
                generic_args: typeck.node_args(expr.hir_id),
                receiver: Some(receiver),
                arguments,
                span: segment.ident.span,
            }),
            ExprKind::Call(callee, arguments) => {
                let ty::FnDef(method, generic_args) = *typeck.expr_ty(callee).kind() else {
                    return None;
                };
                Some(Self {
                    method,
                    generic_args: generic_args.skip_binder(),
                    receiver: None,
                    arguments,
                    span: callee.span,
                })
            }
            _ => None,
        }
    }

    fn split_receiver(&self) -> Option<(&'tcx Expr<'tcx>, &'tcx [Expr<'tcx>])> {
        if let Some(receiver) = self.receiver {
            Some((receiver, self.arguments))
        } else {
            let (receiver, args) = self.arguments.split_first()?;
            Some((receiver, args))
        }
    }

    pub fn registration_targets(&self, cx: &LateContext<'tcx>) -> Vec<Target> {
        let tcx = cx.tcx;
        let name = tcx.item_name(self.method);
        let (type_role, value) = match name.as_str() {
            "add_systems" => (None, Some((1, "a system"))),
            "add_observer" => (None, Some((0, "an observer"))),
            "init_resource" => (Some("a resource"), None),
            "add_message" => (Some("a message"), None),
            "add_state_tree_event" => (Some("a state-tree event"), None),
            "add_state_tree_effect" => (Some("a state-tree effect"), None),
            "add_state_tree_activity" => (Some("a state-tree activity"), None),
            "add_state_tree_global_binding" => (
                Some("a state-tree binding"),
                Some((1, "a state-tree binding source")),
            ),
            _ => return Vec::new(),
        };
        let Some((receiver, arguments)) = self.split_receiver() else {
            return Vec::new();
        };
        let typeck = cx.typeck_results();
        let is_state_tree = name.as_str().starts_with("add_state_tree_");
        let is_registration = if is_state_tree {
            is_app_context(tcx, typeck.expr_ty_adjusted(receiver))
                && associated_trait(tcx, self.method).is_some_and(|trait_id| {
                    canonical(tcx, trait_id.krate, "inslag_state_tree", &["StateTreeExt"])
                        == Some(trait_id)
                })
        } else {
            tcx.impl_of_assoc(self.method)
                .is_some_and(|implementation| {
                    matches!(
                        tcx.def_kind(implementation),
                        DefKind::Impl { of_trait: false }
                    ) && is_app_context(
                        tcx,
                        tcx.type_of(implementation)
                            .instantiate_identity()
                            .skip_norm_wip(),
                    )
                })
        };
        if !is_registration {
            return Vec::new();
        }
        let mut targets = Vec::new();
        if let Some(role) = type_role
            && let ty::Adt(adt, _) = self
                .generic_args
                .type_at(tcx.generics_of(self.method).parent_count)
                .kind()
            && let Some(def) = adt.did().as_local()
        {
            targets.push(Target {
                def,
                span: self.span,
                role,
            });
        }
        if let Some((index, role)) = value
            && let Some(argument) = arguments.get(index)
        {
            collect_systems(tcx, typeck, argument, role, &mut targets);
        }
        targets.dedup_by_key(|target| (target.def, target.span));
        targets
    }
}

pub(crate) struct Target {
    pub def: LocalDefId,
    pub span: Span,
    pub role: &'static str,
}

fn is_app_context(tcx: TyCtxt<'_>, ty: Ty<'_>) -> bool {
    let ty::Adt(adt, _) = ty.peel_refs().kind() else {
        return false;
    };
    let id = adt.did();
    match tcx.item_name(id).as_str() {
        name @ ("App" | "SubApp") => canonical(tcx, id.krate, "bevy_app", &[name]) == Some(id),
        "World" => canonical(tcx, id.krate, "bevy_ecs", &["world", "World"]) == Some(id),
        _ => false,
    }
}

fn associated_trait(tcx: TyCtxt<'_>, method: DefId) -> Option<DefId> {
    let parent = tcx.parent(method);
    match tcx.def_kind(parent) {
        DefKind::Trait => Some(parent),
        DefKind::Impl { of_trait: true } => Some(
            tcx.impl_trait_ref(parent)
                .instantiate_identity()
                .skip_norm_wip()
                .def_id,
        ),
        _ => None,
    }
}

fn immutable_initializer<'tcx>(
    tcx: TyCtxt<'tcx>,
    id: rustc_hir::HirId,
) -> Option<&'tcx Expr<'tcx>> {
    let Node::Pat(pat) = tcx.hir_node(id) else {
        return None;
    };
    if !matches!(pat.kind, PatKind::Binding(BindingMode::NONE, _, _, None)) {
        return None;
    }
    let Node::LetStmt(binding) = tcx.parent_hir_node(id) else {
        return None;
    };
    binding.init
}

fn collect_systems<'tcx>(
    tcx: TyCtxt<'tcx>,
    typeck: &TypeckResults<'tcx>,
    expr: &'tcx Expr<'tcx>,
    role: &'static str,
    targets: &mut Vec<Target>,
) {
    match expr.kind {
        ExprKind::Tup(items) => {
            for item in items {
                collect_systems(tcx, typeck, item, role, targets);
            }
        }
        ExprKind::Block(block, _) => {
            if let Some(tail) = block.expr {
                collect_systems(tcx, typeck, tail, role, targets);
            }
        }
        ExprKind::DropTemps(inner) => collect_systems(tcx, typeck, inner, role, targets),
        ExprKind::Path(ref path) => {
            if let Res::Local(id) = typeck.qpath_res(path, expr.hir_id)
                && let Some(init) = immutable_initializer(tcx, id)
            {
                let start = targets.len();
                collect_systems(tcx, typeck, init, role, targets);
                for target in &mut targets[start..] {
                    target.span = expr.span;
                }
            } else if let ty::FnDef(def, _) = typeck.expr_ty(expr).kind()
                && let Some(def) = def.as_local()
            {
                targets.push(Target {
                    def,
                    span: expr.span,
                    role,
                });
            }
        }
        ExprKind::Call(..) | ExprKind::MethodCall(..) => {
            if let Some(call) = Call::resolve(typeck, expr)
                && let Some((receiver, arguments)) = call.split_receiver()
                && let Some(trait_id) = associated_trait(tcx, call.method)
            {
                if canonical(
                    tcx,
                    trait_id.krate,
                    "bevy_ecs",
                    &["schedule", "IntoScheduleConfigs"],
                ) == Some(trait_id)
                {
                    collect_systems(tcx, typeck, receiver, role, targets);
                } else if canonical(tcx, trait_id.krate, "bevy_ecs", &["system", "IntoSystem"])
                    == Some(trait_id)
                {
                    collect_systems(tcx, typeck, receiver, role, targets);
                    if tcx.item_name(call.method).as_str() == "pipe"
                        && let Some(other) = arguments.first()
                    {
                        collect_systems(tcx, typeck, other, role, targets);
                    }
                }
            }
        }
        _ => {}
    }
}
