use super::{Fixture, Name, inspector, run};
use crate::graph_analysis::GraphSelection;

/// Requirement RDF11-GRAPH-NODES: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-triples>
/// Requirement RDF12-GRAPH-NODES: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-triples>
#[test]
fn nodes_are_only_asserted_subjects_and_objects() {
    run(async {
        let source = Fixture::new();
        let inspection = inspector();
        let graph = GraphSelection::Default;
        assert!(inspection.contains_node(&source, &graph, &1).await.unwrap());
        assert!(inspection.contains_node(&source, &graph, &9).await.unwrap());
        assert!(!inspection.contains_node(&source, &graph, &2).await.unwrap());
        assert!(!inspection.contains_node(&source, &graph, &4).await.unwrap());
        assert!(!inspection.contains_node(&source, &graph, &6).await.unwrap());
        assert!(
            inspection
                .contains_node(&source, &GraphSelection::Named(Name::Iri), &6)
                .await
                .unwrap()
        );
    });
}

/// Requirement RDF12-GRAPH-TERM-OCCURRENCE: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-terms>
#[test]
fn occurrences_include_predicates_and_nested_components_without_asserting_them() {
    run(async {
        let source = Fixture::new();
        let inspection = inspector();
        let graph = GraphSelection::Default;
        for key in [1, 2, 9, 4, 5, 6] {
            assert!(
                inspection
                    .contains_occurrence(&source, &graph, &key)
                    .await
                    .unwrap()
            );
        }
        assert!(
            !inspection
                .contains_occurrence(&source, &graph, &7)
                .await
                .unwrap()
        );
        assert!(!inspection.contains_node(&source, &graph, &5).await.unwrap());
    });
}

/// Requirement RDF12-GRAPH-GROUNDNESS: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-terms>
#[test]
fn groundness_inspects_nested_blanks_and_completes_empty_graphs() {
    run(async {
        let source = Fixture::new();
        let inspection = inspector();
        assert!(
            !inspection
                .is_ground(&source, &GraphSelection::Default)
                .await
                .unwrap()
        );
        assert!(
            inspection
                .is_ground(&source, &GraphSelection::Named(Name::Iri))
                .await
                .unwrap()
        );
        assert!(
            inspection
                .is_ground(&source, &GraphSelection::Named(Name::Empty))
                .await
                .unwrap()
        );
    });
}

/// Requirement RDF11-DATASET-DEFAULT: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset>
/// Requirement RDF12-DATASET-DEFAULT: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset>
/// Requirement RDF11-EMPTY-GRAPH-DECLARATION: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset>
/// Requirement RDF12-EMPTY-GRAPH-DECLARATION: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset>
#[test]
fn named_catalog_keeps_empty_and_blank_names_distinct_from_default() {
    run(async {
        let source = Fixture::new();
        let inspection = inspector();
        for name in [Name::Iri, Name::Blank(1), Name::Empty] {
            assert!(inspection.has_named_graph(&source, &name).await.unwrap());
        }
        assert!(
            !inspection
                .has_named_graph(&source, &Name::Absent)
                .await
                .unwrap()
        );
        // The same lexical blank label in another scope has a different key.
        assert!(
            !inspection
                .has_named_graph(&source, &Name::Blank(2))
                .await
                .unwrap()
        );
        assert!(
            inspection
                .contains_node(&source, &GraphSelection::Named(Name::Absent), &1)
                .await
                .is_err()
        );
        assert!(
            !inspection
                .contains_node(&source, &GraphSelection::Named(Name::Empty), &1)
                .await
                .unwrap()
        );
        assert!(
            inspection
                .contains_node(&source, &GraphSelection::Default, &1)
                .await
                .unwrap()
        );
        assert!(
            !inspection
                .contains_node(&source, &GraphSelection::Named(Name::Iri), &1)
                .await
                .unwrap()
        );
    });
}

#[test]
fn duplicate_triples_preserve_membership_and_groundness() {
    run(async {
        let mut source = Fixture::new();
        source.duplicate = true;
        let inspection = inspector();
        assert!(
            inspection
                .contains_node(&source, &GraphSelection::Default, &1)
                .await
                .unwrap()
        );
        assert!(
            inspection
                .contains_occurrence(&source, &GraphSelection::Default, &4)
                .await
                .unwrap()
        );
        assert!(
            !inspection
                .is_ground(&source, &GraphSelection::Default)
                .await
                .unwrap()
        );
    });
}

/// Requirement RDF11-GRAPH-NODES: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-triples>
/// Requirement RDF12-GRAPH-NODES: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-triples>
#[test]
fn ordering_and_duplicate_physical_records_preserve_logical_queries() {
    run(async {
        for reverse in [false, true] {
            for duplicate in [false, true] {
                let mut source = Fixture::new();
                source.reverse = reverse;
                source.duplicate = duplicate;
                let i = inspector();
                let graph = GraphSelection::Named(Name::Iri);
                assert!(i.has_named_graph(&source, &Name::Empty).await.unwrap());
                assert!(!i.has_named_graph(&source, &Name::Absent).await.unwrap());
                assert!(i.contains_node(&source, &graph, &6).await.unwrap());
                assert!(!i.contains_node(&source, &graph, &5).await.unwrap());
                assert!(i.contains_occurrence(&source, &graph, &5).await.unwrap());
                assert!(i.is_ground(&source, &graph).await.unwrap());
            }
        }
    });
}

/// Requirement RDF11-DATASET-DEFAULT: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset>
/// Requirement RDF12-DATASET-DEFAULT: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset>
#[test]
fn empty_default_graph_is_not_replaced_by_a_named_graph_union() {
    run(async {
        let mut source = Fixture::new();
        source.default_empty = true;
        let i = inspector();
        assert!(
            i.is_ground(&source, &GraphSelection::Default)
                .await
                .unwrap()
        );
        assert!(
            !i.contains_node(&source, &GraphSelection::Default, &6)
                .await
                .unwrap()
        );
        assert!(
            i.contains_node(&source, &GraphSelection::Named(Name::Iri), &6)
                .await
                .unwrap()
        );
    });
}
