use super::{Fixture, Name, inspector, run};
use crate::graph_analysis::{GraphInspectionError, GraphInspector, GraphSelection};
use crate::reasoning::{OccurrenceError, OccurrenceLimits};
use std::num::{NonZeroU32, NonZeroU64};

#[test]
fn late_errors_override_early_hits_and_blank_findings() {
    run(async {
        let mut source = Fixture::new();
        source.fail_eof = true;
        let inspection = inspector();
        assert!(matches!(
            inspection.has_named_graph(&source, &Name::Iri).await,
            Err(GraphInspectionError::Storage(_))
        ));
        assert!(matches!(
            inspection
                .contains_node(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Storage(_))
        ));
        assert!(matches!(
            inspection
                .contains_occurrence(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Occurrence(OccurrenceError::Storage(
                _
            )))
        ));
        assert!(
            inspection
                .is_ground(&source, &GraphSelection::Default)
                .await
                .is_err()
        );
    });
}

#[test]
fn cancellation_at_final_eof_never_returns_a_boolean() {
    run(async {
        let mut source = Fixture::new();
        source.cancel_eof = true;
        assert!(matches!(
            inspector()
                .contains_node(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Cancelled)
        ));
        let mut source = Fixture::new();
        source.cancel_eof = true;
        assert!(matches!(
            inspector().has_named_graph(&source, &Name::Iri).await,
            Err(GraphInspectionError::Cancelled)
        ));
        let mut source = Fixture::new();
        source.cancel_eof = true;
        assert!(
            inspector()
                .is_ground(&source, &GraphSelection::Default)
                .await
                .is_err()
        );
    });
}

#[test]
fn work_and_nested_budgets_fail_instead_of_returning_partial_truth() {
    run(async {
        let source = Fixture::new();
        let n = |v| NonZeroU64::new(v).unwrap();
        let u = |v| NonZeroU32::new(v).unwrap();
        let tiny = GraphInspector::new(n(1), OccurrenceLimits::new(u(8), n(100), n(1000)));
        assert!(matches!(
            tiny.contains_node(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::StepLimit)
        ));
        let shallow = GraphInspector::new(n(100), OccurrenceLimits::new(u(1), n(100), n(1000)));
        assert!(matches!(
            shallow.is_ground(&source, &GraphSelection::Default).await,
            Err(GraphInspectionError::Occurrence(
                OccurrenceError::DepthLimit
            ))
        ));
    });
}

#[test]
fn matching_rows_do_not_hide_eof_or_occurrence_budget_exhaustion() {
    run(async {
        let source = Fixture::new();
        let n = |v| NonZeroU64::new(v).unwrap();
        let u = |v| NonZeroU32::new(v).unwrap();
        let limits = OccurrenceLimits::new(u(8), n(100), n(1000));
        assert!(matches!(
            GraphInspector::new(n(3), limits)
                .contains_node(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::StepLimit)
        ));
        assert!(matches!(
            GraphInspector::new(n(2), limits)
                .has_named_graph(&source, &Name::Iri)
                .await,
            Err(GraphInspectionError::StepLimit)
        ));
        let one = GraphInspector::new(n(100), OccurrenceLimits::new(u(8), n(1), n(1000)));
        assert!(matches!(
            one.contains_occurrence(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Occurrence(
                OccurrenceError::OccurrenceLimit
            ))
        ));
        let reads = GraphInspector::new(n(100), OccurrenceLimits::new(u(8), n(100), n(2)));
        assert!(matches!(
            reads
                .contains_occurrence(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Occurrence(OccurrenceError::StepLimit))
        ));
    });
}

#[test]
fn missing_graph_open_errors_and_authoritative_term_errors_are_typed() {
    run(async {
        let mut source = Fixture::new();
        let i = inspector();
        assert!(matches!(
            i.is_ground(&source, &GraphSelection::Named(Name::Absent))
                .await,
            Err(GraphInspectionError::MissingGraph)
        ));
        source.fail_open = true;
        assert!(matches!(
            i.has_named_graph(&source, &Name::Iri).await,
            Err(GraphInspectionError::Storage(_))
        ));
        assert!(matches!(
            i.contains_node(&source, &GraphSelection::Default, &1).await,
            Err(GraphInspectionError::Storage(_))
        ));
        assert!(matches!(
            i.is_ground(&source, &GraphSelection::Named(Name::Iri))
                .await,
            Err(GraphInspectionError::Storage(_))
        ));
        let mut source = Fixture::new();
        source.fail_blank = true;
        assert!(matches!(
            i.is_ground(&source, &GraphSelection::Default).await,
            Err(GraphInspectionError::Storage(_))
        ));
        let mut source = Fixture::new();
        source.fail_structure = true;
        assert!(matches!(
            i.contains_occurrence(&source, &GraphSelection::Default, &1)
                .await,
            Err(GraphInspectionError::Occurrence(OccurrenceError::Storage(
                _
            )))
        ));
        // Asserted node membership does not need to hydrate a nested term.
        assert!(
            i.contains_node(&source, &GraphSelection::Default, &9)
                .await
                .unwrap()
        );
    });
}

#[test]
fn occurrence_hit_and_empty_graph_success_are_cancelled_by_eof() {
    run(async {
        for empty in [false, true] {
            let mut source = Fixture::new();
            source.cancel_eof = true;
            let graph = if empty {
                GraphSelection::Named(Name::Empty)
            } else {
                GraphSelection::Default
            };
            assert!(
                inspector()
                    .contains_occurrence(&source, &graph, &1)
                    .await
                    .is_err()
            );
            let mut source = Fixture::new();
            source.cancel_eof = true;
            assert!(inspector().is_ground(&source, &graph).await.is_err());
        }
    });
}
