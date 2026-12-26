use super::ConstructError;
use super::tests::{query, same, shown, unbound};
use crate::sparql_rl::Rule;

fn rules(text: &str) -> Vec<Rule> {
    let rules = query(text).unwrap().into_rules(None, None);
    rules.unwrap_or_else(|error| panic!("{text}: {error}"))
}
/// How many triples each rule has.
fn sizes(text: &str) -> Vec<usize> {
    rules(text).iter().map(|rule| rule.head.len()).collect()
}

#[test]
fn a_query_becomes_a_rule_with_and_one_without_the_value() {
    let text = "CONSTRUCT { ?x :r ?z ; a :Done } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) }";
    let found = rules(text);
    assert_eq!(sizes(text), [2, 1]);
    // The first is the rule that needs the value.
    let only = "CONSTRUCT { ?x :r ?z ; a :Done } WHERE { ?x :p ?y BIND (?y + 1 AS ?z)
        FILTER (BOUND(?z)) }";
    let [with] = &rules(only)[..] else {
        panic!("{only}");
    };
    assert_eq!(shown(&found[0]), shown(with));
}
#[test]
fn a_value_that_is_always_there_needs_one_rule() {
    for expression in [
        ":a",
        "1",
        "?y",
        "BNODE()",
        "UUID()",
        "BOUND(?y)",
        "COALESCE(?y + 1, 0)",
    ] {
        let text = format!(
            "CONSTRUCT {{ ?x :r ?z ; a :Done }} WHERE {{ ?x :p ?y BIND ({expression} AS ?z) }}"
        );
        assert_eq!(sizes(&text), [2], "{expression}");
    }
    // It has no value yet.
    let text = "CONSTRUCT { ?x :r ?z ; a :Done } WHERE { ?x :p ?y BIND (?u AS ?z) ?y :q ?u }";
    assert_eq!(sizes(text), [2, 1]);
}
#[test]
fn each_variable_without_a_value_doubles_the_rules() {
    for (where_clause, expected) in [
        ("BIND (?y + 1 AS ?a) BIND (?y * 2 AS ?b)", vec![3, 2, 2, 1]),
        // Without the first value there is no second one.
        (
            "BIND (?y + 1 AS ?a) BIND (COALESCE(?a, 0) AS ?b)",
            vec![3, 2],
        ),
        (
            "BIND (?y + 1 AS ?a) FILTER (?a > 1) BIND (?y * 2 AS ?b)",
            vec![3, 2],
        ),
    ] {
        let text = format!(
            "CONSTRUCT {{ ?x a :Done ; :a ?a ; :b ?b }} WHERE {{ ?x :p ?y {where_clause} }}"
        );
        assert_eq!(sizes(&text), expected, "{where_clause}");
    }
    let many = |count: usize| {
        let binds: String = (0..count)
            .map(|n| format!("BIND (?y + {n} AS ?v{n}) "))
            .collect();
        let head: String = (0..count).map(|n| format!("; :v ?v{n} ")).collect();
        format!("CONSTRUCT {{ ?x a :Done {head} }} WHERE {{ ?x :p ?y {binds} }}")
    };
    assert_eq!(rules(&many(4)).len(), 16);
    let error = query(&many(5)).unwrap().into_rules(None, None).unwrap_err();
    assert!(matches!(
        error,
        ConstructError::TooManyCases { limit: 16, .. }
    ));
    assert!(error.to_string().contains("more than 16 rules"), "{error}");
}
#[test]
fn what_reads_the_missing_value_decides_the_rest() {
    for (rest, expected) in [
        // The pattern gives it a value.
        ("?x :q ?z", vec![2, 2]),
        ("FILTER (!BOUND(?z))", vec![2, 1]),
        ("FILTER (?y > 1 || ?z > 1)", vec![2, 1]),
        ("FILTER (COALESCE(?z, 1) > 0)", vec![2, 1]),
        ("FILTER NOT EXISTS { ?x :q ?z }", vec![2, 1]),
        (
            "FILTER NOT EXISTS { ?x :q ?v FILTER (?v = ?z) }",
            vec![2, 1],
        ),
    ] {
        let text = format!(
            "CONSTRUCT {{ ?x a :Done ; :z ?z }} WHERE {{ ?x :p ?y BIND (?y + 1 AS ?z) {rest} }}"
        );
        assert_eq!(sizes(&text), expected, "{rest}");
    }
}
#[test]
fn a_select_cannot_give_the_same_variable() {
    unbound(
        "CONSTRUCT { ?x a :C ; :n ?n } WHERE { ?x :p ?y BIND (?y + 1 AS ?z)
            { SELECT ?z (COUNT(*) AS ?n) WHERE { ?z :p ?v } GROUP BY ?z } }",
        "z",
    );
    same(
        "CONSTRUCT { ?x :r ?z } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) }",
        "RULE { ?x :r ?z } WHERE { ?x :p ?y SET (?z := ?y + 1) }",
    );
}
