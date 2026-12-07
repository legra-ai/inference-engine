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
