//! All normative graph and dataset isomorphism clauses have executable cases.
use super::{Node, Scratch, bridge, compare, finder, pair, run};
use crate::graph_analysis::GraphSelection;

/// Requirement RDF11-ISOMORPHISM-BIJECTIVE: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#graph-isomorphism>
/// Requirement RDF12-ISOMORPHISM-BIJECTIVE: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn exhaustive_search_finds_last_bijection_and_rejects_collapsing_blanks() {
    run(async {
        let (left, right) = pair(
            vec![(None, vec![[0, 2, 3], [1, 2, 4]])],
            vec![(None, vec![[1, 4, 0], [5, 4, 2]])],
        );
        let mut scratch = Scratch::default();
        assert!(
            finder()
                .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
                .await
                .unwrap()
        );
        assert!(
            scratch.bindings > 2,
            "first permutation must genuinely fail"
        );
        let (_, collapsed) = pair(vec![], vec![(None, vec![[1, 4, 0], [1, 4, 2]])]);
        assert!(!compare(&left, &collapsed).await);
        let (loops, cycle) = pair(
            vec![(None, vec![[0, 2, 0], [1, 2, 1]])],
            vec![(None, vec![[1, 4, 5], [5, 4, 1]])],
        );
        assert!(!compare(&loops, &cycle).await);
    });
}
/// Requirement RDF11-ISOMORPHISM-BLANKS: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#graph-isomorphism>
/// Requirement RDF12-ISOMORPHISM-BLANKS: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn blanks_never_map_to_fixed_terms_or_fixed_graph_names() {
    run(async {
        let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[3, 4, 2]])]);
        assert!(!compare(&left, &right).await);
        let (left, right) = pair(
            vec![(None, vec![]), (Some(0), vec![])],
            vec![(None, vec![]), (Some(3), vec![])],
        );
        assert!(!compare(&left, &right).await);
    });
}
/// Requirement RDF11-ISOMORPHISM-FIXED-TERMS: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#graph-isomorphism>
/// Requirement RDF12-ISOMORPHISM-FIXED-TERMS: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn disjoint_native_dictionaries_compare_complete_fixed_identity() {
    run(async {
        let (left, right) = pair(vec![(None, vec![[5, 2, 3]])], vec![(None, vec![[3, 4, 2]])]);
        assert!(compare(&left, &right).await);
        // Explicit identity strings distinguish lexical, datatype, language and direction fields.
        for changed in [
            "literal:01^^urn:t",
            "literal:a^^urn:other",
            "literal:a@fr",
            "literal:a@en--rtl",
            "iri:other",
        ] {
            let mut right = right.clone();
            let mut nodes = (*right.nodes).clone();
            nodes[2] = Node::Fixed(changed);
            right.nodes = std::sync::Arc::new(nodes);
            assert!(!compare(&left, &right).await);
        }
        let (_, changed_predicate) = pair(vec![], vec![(None, vec![[3, 3, 2]])]);
        assert!(!compare(&left, &changed_predicate).await);
    });
}
/// Requirement RDF11-ISOMORPHISM-GRAPH-EQUIVALENCE: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#graph-isomorphism>
/// Requirement RDF12-ISOMORPHISM-GRAPH-EQUIVALENCE: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn both_direction_membership_ignores_duplicates_but_detects_extra_assertions() {
    run(async {
        let (left, right) = pair(
            vec![(None, vec![[0, 2, 3], [0, 2, 3], [1, 2, 4]])],
            vec![(None, vec![[1, 4, 0], [5, 4, 2], [1, 4, 0]])],
        );
        assert!(compare(&left, &right).await);
        let (_, extra) = pair(vec![], vec![(None, vec![[1, 4, 0], [5, 4, 2], [1, 4, 2]])]);
        assert!(!compare(&left, &extra).await);
    });
}
/// Requirement RDF12-ISOMORPHISM-TRIPLE-TERMS: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn nested_and_asserted_occurrences_share_one_injective_mapping() {
    run(async {
        let (left, right) = pair(
            vec![(None, vec![[1, 2, 6], [0, 2, 3]])],
            vec![(None, vec![[1, 4, 6], [5, 4, 2]])],
        );
        assert!(compare(&left, &right).await);
        let mut split = right.clone();
        let mut nodes = (*split.nodes).clone();
        nodes[6] = Node::Triple([1, 4, 2]);
        split.nodes = std::sync::Arc::new(nodes);
        assert!(!compare(&left, &split).await);
        let (_, asserted) = pair(vec![], vec![(None, vec![[1, 4, 6], [5, 4, 2], [5, 4, 0]])]);
        assert!(!compare(&left, &asserted).await);
    });
}
/// Requirement RDF11-DATASET-ISOMORPHISM: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset-isomorphism>
/// Requirement RDF12-DATASET-ISOMORPHISM: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset-isomorphism>
#[test]
fn dataset_mapping_is_global_across_names_default_graph_and_empty_graphs() {
    run(async {
        let (left, right) = pair(
            vec![(None, vec![[0, 2, 3], [1, 2, 4]]), (Some(0), vec![])],
            vec![(None, vec![[5, 4, 2], [1, 4, 0]]), (Some(5), vec![])],
        );
        assert!(compare(&left, &right).await);
        let (_, inconsistent) = pair(
            vec![],
            vec![(None, vec![[5, 4, 2], [1, 4, 0]]), (Some(1), vec![])],
        );
        assert!(!compare(&left, &inconsistent).await);
        let mut scratch = Scratch::default();
        assert!(
            finder()
                .graph_isomorphic(
                    &left,
                    &GraphSelection::Default,
                    &inconsistent,
                    &GraphSelection::Default,
                    &bridge(&left, &inconsistent),
                    &mut scratch
                )
                .await
                .unwrap()
        );
        let (_, missing) = pair(vec![], vec![(None, vec![[5, 4, 2], [1, 4, 0]])]);
        assert!(!compare(&left, &missing).await);
        let (empty, extra) = pair(
            vec![(None, vec![])],
            vec![(None, vec![]), (Some(3), vec![])],
        );
        assert!(!compare(&empty, &extra).await);
        let (left, right) = pair(
            vec![(None, vec![]), (Some(5), vec![[0, 2, 3]])],
            vec![(None, vec![[5, 4, 2]]), (Some(3), vec![])],
        );
        assert!(!compare(&left, &right).await);
    });
}

/// Requirement RDF11-DATASET-ISOMORPHISM: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset-isomorphism>
/// Requirement RDF12-DATASET-ISOMORPHISM: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset-isomorphism>
#[test]
fn duplicate_catalog_records_and_empty_datasets_preserve_set_identity() {
    run(async {
        let (left, right) = pair(
            vec![
                (None, vec![[0, 2, 3]]),
                (Some(5), vec![[1, 2, 4]]),
                (Some(5), vec![[1, 2, 4]]),
            ],
            vec![(None, vec![[5, 4, 2]]), (Some(3), vec![[1, 4, 0]])],
        );
        assert!(compare(&left, &right).await);
        let (left, right) = pair(
            vec![(None, vec![]), (Some(5), vec![])],
            vec![(None, vec![]), (Some(3), vec![])],
        );
        assert!(compare(&left, &right).await);
        let (left, right) = pair(vec![(None, vec![])], vec![(None, vec![])]);
        assert!(compare(&left, &right).await);
    });
}

/// Requirement RDF12-DATASET-ISOMORPHISM: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset-isomorphism>
/// Requirement RDF12-ISOMORPHISM-TRIPLE-TERMS: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#graph-isomorphism>
#[test]
fn one_mapping_couples_default_named_nested_and_graph_name_occurrences() {
    run(async {
        let (left, right) = pair(
            vec![
                (None, vec![[1, 2, 6]]),
                (Some(0), vec![[0, 2, 3]]),
                (Some(5), vec![[1, 2, 4]]),
            ],
            vec![
                (None, vec![[1, 4, 6]]),
                (Some(5), vec![[5, 4, 2]]),
                (Some(3), vec![[1, 4, 0]]),
            ],
        );
        assert!(compare(&left, &right).await);
        let (_, inconsistent) = pair(
            vec![],
            vec![
                (None, vec![[1, 4, 6]]),
                (Some(1), vec![[5, 4, 2]]),
                (Some(3), vec![[1, 4, 0]]),
            ],
        );
        assert!(!compare(&left, &inconsistent).await);
    });
}
