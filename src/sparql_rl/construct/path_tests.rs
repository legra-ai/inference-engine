use super::tests::{same, shown, translated, written};
use crate::sparql_rl::{Element, Rule};

#[test]
fn a_choice_of_properties_is_a_pattern_and_a_filter() {
    let named = |rule: &Rule, text: &str| shown(rule).replace("predicate 1", text);
    for (path, pattern) in [
        ("?x :p|:q ?y", "?x ?by ?y FILTER (?by IN (:p, :q))"),
        (
            "?x ^(:p|(:q|a)) ?y",
            "?y ?by ?x FILTER (?by IN (:p, :q, a))",
        ),
        ("?x !:p ?y", "?x ?by ?y FILTER (?by NOT IN (:p))"),
        ("?x !(^:p|^:q) ?y", "?y ?by ?x FILTER (?by NOT IN (:p, :q))"),
        ("?x !() ?y", "?x ?by ?y FILTER (?by NOT IN ())"),
        // Between the patterns it would split the block that a blank node is in.
        (
            "?x (:p|:q)/:r ?y",
            "?x ?by _:b . _:b :r ?y FILTER (?by IN (:p, :q))",
        ),
    ] {
        let rule = translated(&format!("CONSTRUCT {{ ?x :r ?y }} WHERE {{ {path} }}")).unwrap();
        let pattern = pattern.replace(
            ", a)",
            ", <http://www.w3.org/1999/02/22-rdf-syntax-ns#type>)",
        );
        let expected = written(&format!("RULE {{ ?x :r ?y }} WHERE {{ {pattern} }}"));
        let expected = expected.replace("Labelled(BlankNodeLabel(\"b\"))", "Anonymous(1)");
        assert_eq!(named(&rule, "by"), expected, "{path}");
    }
}
#[test]
fn only_what_is_repeated_stays_a_path() {
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x ^:p/^(:q/:r) ?y }",
        "RULE { ?x :r ?y } WHERE { ?x ^:p/^(:q/:r) ?y }",
    );
    let count = |path: &str| {
        let text = format!("CONSTRUCT {{ ?x :r ?y }} WHERE {{ ?x {path} ?y }}");
        let rule = translated(&text).unwrap_or_else(|error| panic!("{path}: {error}"));
        let is_path =
            |part: &&crate::sparql_rl::RuleElement| matches!(part.element, Element::Path(_));
        [rule.body.iter().filter(is_path).count(), rule.body.len()]
    };
    for (path, expected) in [
        (":p*", [1, 1]),
        (":p/:q+/:r", [1, 3]),
        ("^(:p?/:q)", [1, 2]),
        ("(:p|^:q|!(:r|^a)|:p/:q)*", [1, 1]),
        ("((:p+)?/:q)*", [1, 1]),
        ("^:p*/^(:q+)", [2, 2]),
    ] {
        assert_eq!(count(path), expected, "{path}");
    }
}
#[test]
fn a_negated_path_stays_one_where_solutions_are_counted() {
    let paths = |text: &str| {
        let rule = translated(text).unwrap_or_else(|error| panic!("{text}: {error}"));
        format!("{:?}", rule.body).matches("Negated(").count()
    };
    for (query, expected) in [
        ("{ ?x :r ?y } { ?x !:p ?y }", 0),
        ("{ ?x :r [] } { ?x !:p ?y }", 1),
        ("{ ?x :r ?u } { ?x !:p ?y BIND (UUID() AS ?u) }", 1),
        (
            "{ ?x :r [] } { ?x :p ?y FILTER NOT EXISTS { ?x !:p ?y } }",
            0,
        ),
        ("{ ?x :r [] } { ?x (:p|:q) ?y }", 0),
        (
            "{ ?x :r ?n } { { SELECT ?x (COUNT(?y) AS ?n) { ?x !:p ?y } GROUP BY ?x } }",
            1,
        ),
        (
            "{ ?x :r ?n } { { SELECT ?x (SUM(?y) AS ?n) { ?x !:p/!:q ?y } GROUP BY ?x } }",
            2,
        ),
        (
            "{ ?x :r ?n } { { SELECT ?x (MAX(?y) AS ?n) { ?x !:p ?y } GROUP BY ?x } }",
            0,
        ),
        (
            "{ ?x :r ?n } { { SELECT ?x (COUNT(DISTINCT ?y) AS ?n) { ?x !:p ?y } GROUP BY ?x } }",
            0,
        ),
        // The group after the keys is in braces of its own.
        (
            "{ ?x :r ?n } { ?x :p ?z { SELECT ?x (COUNT(?y) AS ?n) {
                { SELECT DISTINCT ?x { ?x :p ?z } } { ?x !:p ?y } } GROUP BY ?x } }",
            1,
        ),
        // Outside of the `SELECT` nothing is counted.
        (
            "{ ?x :r ?n } { ?x !:q ?z { SELECT ?x (COUNT(?y) AS ?n) { ?x :p ?y } GROUP BY ?x } }",
            0,
        ),
    ] {
        assert_eq!(paths(&format!("CONSTRUCT {query}")), expected, "{query}");
    }
}
