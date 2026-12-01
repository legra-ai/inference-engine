//! The controller and SHACL declarations use the same checked RDF model cohort.

use inference_engine::shacl12::Rule;
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term, TermView};
use shacl_structural_model::inference::{RuleNumber, RuleSchedule};

#[test]
fn scheduled_rules_borrow_shared_identity_and_exact_numeric_metadata() {
    let order = RuleNumber::try_from_literal(
        Literal::typed(
            "0007.500",
            Iri::parse("http://www.w3.org/2001/XMLSchema#decimal")
                .unwrap()
                .into(),
        )
        .unwrap(),
    )
    .unwrap();
    let id: Term = Term::iri(Iri::parse("urn:example:rule").unwrap().into());
    let rule = Rule::new(id, RuleSchedule::new().with_order(order));
    let TermView::Iri(view) = rule.id().view() else {
        panic!("rule identity changed category");
    };
    let Term::Iri(original) = rule.id() else {
        unreachable!();
    };
    assert_eq!(view.as_str().as_ptr(), original.as_str().as_ptr());

    // A typed assignment catches two distinct RDF model types at this boundary.
    let literal: &Literal = rule.schedule().order().unwrap().literal();
    let borrowed = literal.as_ref();
    assert_eq!(borrowed.lexical(), "0007.500");
    assert_eq!(borrowed.lexical().as_ptr(), literal.lexical().as_ptr());
    let decoded: RuleSchedule =
        serde_json::from_str(&serde_json::to_string(rule.schedule()).unwrap()).unwrap();
    assert_eq!(decoded, *rule.schedule());
}
