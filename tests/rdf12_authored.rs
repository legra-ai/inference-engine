//! Execute published authored data with explicit incomplete-capability reporting.
mod authored_support;
#[tokio::test]
async fn published_rdf12_authored_context_proofs() {
    let report = authored_support::run().await;
    println!("{}", serde_json::to_string(&report).unwrap());
    assert_eq!(report.cases.len(), 20);
    assert_eq!(report.passed(), 20);
    assert_eq!(report.unsupported(), 0);
    assert_eq!(report.positive_proofs(), 13);
    assert_eq!(report.negative_proofs(), 7);
    assert!(report.refuted("rdf12-quoted-content-not-asserted"));
    assert!(report.refuted("rdf12-conflicting-repeated-blank"));
    assert!(report.refuted("rdf12-conflicting-inner-and-outer-blank"));
    assert!(report.refuted("rdf12-nonempty-string-not-fixed-user-iri"));
    assert!(report.refuted("rdf12-target-predicate-not-arbitrary-property"));
    assert!(report.refuted("rdf12-target-construction-untyped-predicate"));
    assert_eq!(report.failed(), 0);
    assert_eq!(report.errors(), 0);
    assert!(report.proved("rdf12-established-source-term-preserves-resource-proof"));
    assert!(report.refuted("rdf12-unestablished-target-term-not-self-supporting"));
}
