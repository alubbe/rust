//! Runs the MIR inliner on the functions of the crate in a single query, so that it can use the
//! optimized MIR of a callee from this crate.
//!
//! Asking the `optimized_mir` query for such a callee is a query cycle if optimizing the callee
//! asks for the caller in turn, for example because the two call each other. This query
//! optimizes a callee when the inliner asks for it instead, and hands it out unless the two
//! functions are in a call cycle: a strongly connected component of the graph of these
//! requests, found with Tarjan's algorithm. As no function is inlined into another function of
//! its call cycle, the result does not depend on the order in which the functions are started.
//!
//! The optimization passes after the inliner do not ask for the MIR of other functions. They
//! run in this query on the functions whose MIR the inliner asks for, and in `optimized_mir`
//! on all others.

use std::cell::RefCell;

use rustc_attr_ir::lang_items::LangItem;
use rustc_data_structures::fx::FxIndexSet;
use rustc_hir as hir;
use rustc_hir::def::DefKind;
use rustc_hir::def_id::{LocalDefId, LocalDefIdMap};
use rustc_middle::mir::{Body, BodyOptimizedWithCrate};
use rustc_middle::ty::TyCtxt;

use crate::{
    cross_crate_inline, inline, mir_before_optimizations, optimized_mir_after_inlining,
    run_optimization_passes_through_inlining,
};

/// Whether `def_id` is optimized with the help of `optimized_mir_of_crate`, which is the case
/// for the functions that the MIR inliner runs on.
///
/// All other bodies are optimized on their own by `optimized_mir`. That never asks for the MIR
/// of a function that is optimized with the crate, so their MIR can be asked for at any time.
pub(crate) fn is_optimized_with_crate(tcx: TyCtxt<'_>, def_id: LocalDefId) -> bool {
    let is_candidate = match tcx.def_kind(def_id) {
        DefKind::Fn | DefKind::AssocFn => {
            // Comptime fns do not have optimized MIR.
            !matches!(tcx.constness(def_id), hir::Constness::Const { always: true })
                // Forced inlining happens in all bodies, including shims.
                && !inline::ForceInline::should_run_pass_for_callee(tcx, def_id.to_def_id())
                // Async drop shims are built from the MIR of this function.
                && !tcx.is_lang_item(def_id.to_def_id(), LangItem::AsyncDropInPlace)
        }
        // The `optimized_mir` of coroutines is used for layout computation and to build their
        // drop shims.
        DefKind::Closure => !tcx.is_coroutine(def_id.to_def_id()),
        _ => false,
    };
    is_candidate && inline::Inline::should_run_pass_for_body(tcx, def_id.to_def_id())
}

/// The MIR of the functions of the crate, while `optimized_mir_of_crate` computes it.
pub(crate) struct CrateBodies<'tcx> {
    tcx: TyCtxt<'tcx>,
    /// The functions that the inliner has run on.
    bodies: RefCell<LocalDefIdMap<BodyOptimizedWithCrate<'tcx>>>,
    /// The functions that the inliner is running on and the ones it has run on that are in a
    /// call cycle with one of them, in the order in which they were started.
    open: RefCell<FxIndexSet<LocalDefId>>,
    /// For each function that the inliner is running on, innermost last: the index in `open` of
    /// the first function that it is in a call cycle with, as far as known. That is the function
    /// itself unless it reaches one that was started before it.
    lowlinks: RefCell<Vec<usize>>,
    /// The functions for which `is_cross_crate_inlinable` is known.
    cross_crate_inlinable: RefCell<LocalDefIdMap<bool>>,
}

impl<'tcx> CrateBodies<'tcx> {
    /// Returns the optimized MIR of `def_id`, unless it is in a call cycle with the function
    /// that the inliner is running on.
    pub(crate) fn try_optimized_mir(&self, def_id: LocalDefId) -> Option<&'tcx Body<'tcx>> {
        self.optimize_through_inlining(def_id);

        if let Some(index) = self.open.borrow().get_index_of(&def_id) {
            self.reach(index);
            return None;
        }

        let body = self.bodies.borrow()[&def_id];
        Some(match body {
            BodyOptimizedWithCrate::Optimized(body) => body,
            BodyOptimizedWithCrate::Inlined(body) => {
                let body = optimized_mir_after_inlining(self.tcx, body);
                self.bodies.borrow_mut().insert(def_id, BodyOptimizedWithCrate::Optimized(body));
                body
            }
        })
    }

    /// Like the `cross_crate_inlinable` query, which may ask for the `optimized_mir` of `def_id`.
    /// Returns `false` if that is needed and `try_optimized_mir` returns `None`.
    pub(crate) fn is_cross_crate_inlinable(&self, def_id: LocalDefId) -> bool {
        if let Some(&inlinable) = self.cross_crate_inlinable.borrow().get(&def_id) {
            return inlinable;
        }

        let mut in_call_cycle = false;
        let inlinable = cross_crate_inline::is_cross_crate_inlinable(self.tcx, def_id, || {
            let body = self.try_optimized_mir(def_id);
            in_call_cycle = body.is_none();
            body
        });
        // The answer for a function in a call cycle only holds within that cycle.
        if !in_call_cycle {
            self.cross_crate_inlinable.borrow_mut().insert(def_id, inlinable);
        }
        inlinable
    }

    /// Runs the optimization passes up to and including the inliner on `def_id`, unless that
    /// has been started already.
    fn optimize_through_inlining(&self, def_id: LocalDefId) {
        if self.bodies.borrow().contains_key(&def_id) || self.open.borrow().contains(&def_id) {
            return;
        }

        let (index, _) = self.open.borrow_mut().insert_full(def_id);
        self.lowlinks.borrow_mut().push(index);

        let body = match mir_before_optimizations(self.tcx, def_id) {
            Ok(mut body) => {
                run_optimization_passes_through_inlining(self.tcx, &mut body, Some(self));
                BodyOptimizedWithCrate::Inlined(self.tcx.alloc_steal_mir(body))
            }
            Err(body) => BodyOptimizedWithCrate::Optimized(self.tcx.arena.alloc(body)),
        };
        self.bodies.borrow_mut().insert(def_id, body);

        let lowlink = self.lowlinks.borrow_mut().pop().unwrap();
        if lowlink == index {
            // Neither `def_id` nor the functions started after it reach a function that the
            // inliner is still running on, so their call cycles are complete.
            self.open.borrow_mut().truncate(index);
        } else {
            // `def_id` is in a call cycle with a function that was started before it. The
            // function that asked for `def_id` is part of that cycle.
            self.reach(lowlink);
        }
    }

    /// Records that the function that the inliner is running on reaches the function at `index`
    /// in `open`.
    fn reach(&self, index: usize) {
        let mut lowlinks = self.lowlinks.borrow_mut();
        let lowlink = lowlinks.last_mut().unwrap();
        *lowlink = index.min(*lowlink);
    }
}

pub(crate) fn optimized_mir_of_crate<'tcx>(
    tcx: TyCtxt<'tcx>,
    (): (),
) -> LocalDefIdMap<BodyOptimizedWithCrate<'tcx>> {
    let bodies = CrateBodies {
        tcx,
        bodies: Default::default(),
        open: Default::default(),
        lowlinks: Default::default(),
        cross_crate_inlinable: Default::default(),
    };

    for &def_id in tcx.mir_keys(()) {
        if is_optimized_with_crate(tcx, def_id) {
            bodies.optimize_through_inlining(def_id);
        }
    }

    bodies.bodies.into_inner()
}
