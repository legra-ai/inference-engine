//! `GROUP BY`, aggregates and `HAVING`.
use super::drafts::Asked;

const DATA: &str = ":a :p 1 , 2 , 2.0 ; :q 1 , \"x\" ; :r \"b\" , \"a\"@en . :b :p 5 . :c :s :c .";

fn asked() -> Asked<'static> {
    Asked {
        data: DATA,
        starts: &[":a", ":b", ":c", ":a"],
        constants: &[],
    }
}
/// The rows of the solutions, with short names and numbers without a datatype.
async fn rows(query: &str) -> Vec<(usize, String)> {
    let short = |value: &Option<String>| {
        let value = value.as_deref().unwrap_or("-");
        let value = value.replace("http://example.org/", ":");
        match value.split_once("^^") {
            Some((value, _)) => value.trim_matches('"').to_owned(),
            None => value.replace(['<', '>'], ""),
        }
    };
    let mut rows = Vec::new();
    for (place, row) in asked().select(query).await {
        let row: Vec<_> = row.iter().map(short).collect();
        rows.push((place, row.join(" ")));
    }
    rows
}
async fn check(query: &str, expected: &[(usize, &str)]) {
    let mut found = rows(query).await;
    found.sort();
    let mut expected: Vec<_> = expected
        .iter()
        .map(|(n, row)| (*n, (*row).to_owned()))
        .collect();
    expected.sort();
    assert_eq!(found, expected, "{query}");
}
#[tokio::test]
async fn each_start_has_groups_of_its_own() {
    for (query, expected) in [
        // Without `GROUP BY` there is a group also if there is no solution.
        (
            "SELECT (COUNT(*) AS ?n) { $this :p ?v }",
            &["3", "1", "0", "3"][..],
        ),
        (
            "SELECT (COUNT(DISTINCT *) AS ?n) { $this :p|:q ?v }",
            &["4", "1", "0", "4"],
        ),
        // SPARQL has a variable for a blank node, and for the node between two steps.
        (
            "SELECT (COUNT(DISTINCT *) AS ?n) { $this :p [] }",
            &["3", "1", "0", "3"],
        ),
        (
            "SELECT (COUNT(DISTINCT *) AS ?n) { $this :p _:b . ?x :p _:b }",
            &["3", "1", "0", "3"],
        ),
        (
            "SELECT (COUNT(DISTINCT *) AS ?n) { $this :p/^:p ?x }",
            &["3", "1", "0", "3"],
        ),
        // Inside of `^` a sequence has only its ends.
        (
            "SELECT (COUNT(DISTINCT *) AS ?n) { $this ^(:p/^:p) ?x }",
            &["1", "1", "0", "1"],
        ),
        (
            "SELECT (COUNT(*) AS ?n) { SELECT DISTINCT * { $this :p/^:p ?x . $this :p [] } }",
            &["1", "1", "0", "1"],
        ),
        (
            "SELECT (COUNT(*) AS ?n) { ?x :s ?v }",
            &["1", "1", "1", "1"],
        ),
        (
            "SELECT (COUNT(*) AS ?n) { ?x :none ?v }",
            &["0", "0", "0", "0"],
        ),
        (
            "SELECT (COUNT(*) AS ?n) { ?x :s ?v FILTER(?x = $this) }",
            &["0", "0", "1", "0"],
        ),
        (
            "SELECT (SUM(?v) AS ?n) { $this :p ?v }",
            &["5", "5", "0", "5"],
        ),
        (
            "SELECT (AVG(?v) AS ?n) { $this :q ?v FILTER(isNUMERIC(?v)) }",
            &["1", "0", "0", "1"],
        ),
        // No value of nothing.
        (
            "SELECT (MIN(?v) AS ?n) { $this :p ?v }",
            &["1", "5", "-", "1"],
        ),
        (
            "SELECT (MAX(?v) AS ?n) { $this :r ?v }",
            &["\"a\"@en", "-", "-", "\"a\"@en"],
        ),
        (
            "SELECT (SAMPLE(?v) AS ?n) { $this :p ?v }",
            &["1", "5", "-", "1"],
        ),
        ("SELECT (COUNT($this) AS ?n) { }", &["1", "1", "1", "1"]),
    ] {
        let expected: Vec<_> = expected.iter().copied().enumerate().collect();
        check(query, &expected).await;
    }
}
#[tokio::test]
async fn errors_in_aggregates() {
    for (query, expected) in [
        // `COUNT` leaves them out, and the others have none then.
        (
            "(COUNT(?v + 1) AS ?n) (SUM(?v) AS ?m) (AVG(?v) AS ?o)",
            "1 - -",
        ),
        (
            "(GROUP_CONCAT(?v) AS ?n) (GROUP_CONCAT(STR(?v)) AS ?m)",
            "- \"1 x\"",
        ),
        // No value is the lowest one.
        (
            "(MIN(?v + 1) AS ?n) (MAX(?v + 1) AS ?m) (SAMPLE(?v + 1) AS ?o)",
            "- 2 2",
        ),
        ("(COALESCE(SUM(?v), \"none\") AS ?n)", "\"none\""),
    ] {
        let query = format!("SELECT {query} {{ $this :q ?v }} VALUES ?none {{ 1 }}");
        let all = rows(&query).await;
        assert_eq!(all[0], (0, expected.to_owned()), "{query}");
    }
    check(
        "SELECT (GROUP_CONCAT(DISTINCT STR(?v); SEPARATOR=\", \") AS ?n) { $this :r|:r ?v }",
        &[(0, "\"a, b\""), (1, "\"\""), (2, "\"\""), (3, "\"a, b\"")],
    )
    .await;
}
#[tokio::test]
async fn keys_of_groups() {
    for (query, expected) in [
        (
            "SELECT ?w (COUNT(*) AS ?n) { $this ?w ?v } GROUP BY ?w",
            &[
                (0, ":p 3"),
                (0, ":q 2"),
                (0, ":r 2"),
                (1, ":p 1"),
                (2, ":s 1"),
                (3, ":p 3"),
                (3, ":q 2"),
                (3, ":r 2"),
            ][..],
        ),
        // With `GROUP BY` there is no group without a solution.
        (
            "SELECT (COUNT(*) AS ?n) { $this :q ?v } GROUP BY $this",
            &[(0, "2"), (3, "2")],
        ),
        (
            "SELECT $this (COUNT(*) AS ?n) { ?x :s ?v FILTER(BOUND($this)) } GROUP BY $this",
            &[(0, ":a 1"), (1, ":b 1"), (2, ":c 1"), (3, ":a 1")],
        ),
        (
            "SELECT $this (COUNT(*) AS ?n) { $this :p ?v } GROUP BY $this",
            &[(0, ":a 3"), (1, ":b 1"), (3, ":a 3")],
        ),
        // Errors are together in one group.
        (
            "SELECT ?k (COUNT(*) AS ?n) { $this :q|:r ?v } GROUP BY (?v + 1 AS ?k)",
            &[(0, "- 3"), (0, "2 1"), (3, "- 3"), (3, "2 1")],
        ),
        (
            "SELECT (COUNT(*) AS ?n) { $this :p ?v } GROUP BY (?v > 1)",
            &[(0, "1"), (0, "2"), (1, "1"), (3, "1"), (3, "2")],
        ),
        (
            "SELECT ?w { $this ?w ?v } GROUP BY ?w HAVING(COUNT(?v) = 2)",
            &[(0, ":q"), (0, ":r"), (3, ":q"), (3, ":r")],
        ),
        // `VALUES` comes after `HAVING`, and before the expressions.
        (
            "SELECT ?w ?k (?k + COUNT(*) AS ?n) { $this ?w ?v } GROUP BY ?w HAVING(COUNT(*) < 3) \
          VALUES (?w ?k) { (:p 1) (:q 2) }",
            &[(0, ":q 2 4"), (1, ":p 1 2"), (3, ":q 2 4")],
        ),
        // A variable that is no key stands for one of its values in the group.
        (
            "SELECT (COUNT(*) AS ?n) { $this :p ?v } HAVING(?v = 5)",
            &[(1, "1")],
        ),
        (
            "SELECT ?w { $this ?w ?v } GROUP BY ?w HAVING(EXISTS { ?x ?w 5 })",
            &[(0, ":p"), (1, ":p"), (3, ":p")],
        ),
        (
            "SELECT (COUNT(?v) + SUM(?v) * 2 AS ?n) (?n + 1 AS ?m) { $this :p ?v } GROUP BY $this \
          HAVING(COUNT(?v) = 1)",
            &[(1, "11 12")],
        ),
        (
            "SELECT ?w ?n { $this ?w ?v { SELECT ?w (COUNT(*) AS ?n) { ?x ?w ?y } GROUP BY ?w } }",
            &[
                (0, ":p 4"),
                (0, ":p 4"),
                (0, ":p 4"),
                (0, ":q 2"),
                (0, ":q 2"),
                (0, ":r 2"),
                (0, ":r 2"),
                (1, ":p 4"),
                (2, ":s 1"),
                (3, ":p 4"),
                (3, ":p 4"),
                (3, ":p 4"),
                (3, ":q 2"),
                (3, ":q 2"),
                (3, ":r 2"),
                (3, ":r 2"),
            ],
        ),
        // The values from outside are in the pattern of the inner query before it counts.
        (
            "SELECT ?n { { SELECT (COUNT(*) AS ?n) { $this :p ?v } } }",
            &[(0, "3"), (1, "1"), (2, "0"), (3, "3")],
        ),
        (
            "SELECT ?x { ?x :p 5 FILTER EXISTS { SELECT (COUNT(*) AS ?n) { ?x :p ?v } \
          HAVING(COUNT(*) = 1) } }",
            &[(0, ":b"), (1, ":b"), (2, ":b"), (3, ":b")],
        ),
    ] {
        check(query, expected).await;
    }
}
#[tokio::test]
async fn a_solution_of_a_negated_path_counts_once() {
    const DATA: &str = ":a :p :b ; :q :b . :b :s :d ; :p :a ; :q :a ; :v 5 .";
    let asked = Asked {
        data: DATA,
        starts: &[":a"],
        constants: &[],
    };
    for (path, solutions) in [
        ("!:r", 1),
        ("!^:r", 1),
        // Each direction is a set of its own.
        ("!(:r|^:r)", 2),
        ("!(:p|^:q)", 2),
        ("!:r/:s", 1),
        ("!(:r|^:r)/:s", 2),
        ("!:r|:p", 2),
        ("!:r|!:r", 2),
        (":p|:q", 2),
        ("(!:r)?", 2),
        // `:a`, `:b`, `:d` and 5, however many ways lead there.
        ("(!:r|!^:r)+", 4),
    ] {
        // From the others, all solutions lead to one node.
        let nodes = match path {
            "(!:r)?" | "(!:r|!^:r)+" => solutions,
            _ => 1,
        };
        for (aggregate, expected) in [
            ("COUNT(?y)", solutions.to_string()),
            ("COUNT(*)", solutions.to_string()),
            ("COUNT(DISTINCT *)", nodes.to_string()),
            ("SUM(?v)", (5 * solutions).to_string()),
            ("AVG(?v)", "5".to_owned()),
            ("MAX(?v)", "5".to_owned()),
            ("SAMPLE(?v)", "5".to_owned()),
            ("GROUP_CONCAT(STR(?v))", vec!["5"; solutions].join(" ")),
        ] {
            let query = format!("SELECT ({aggregate} AS ?n) {{ $this {path} ?y . :b :v ?v }}");
            let found = asked.select(&query).await;
            let [(0, row)] = &found[..] else {
                panic!("{query}: {found:?}");
            };
            let value = row[0].as_deref().unwrap_or("-");
            let value = value.split_once("^^").map_or(value, |(value, _)| value);
            let value = value.trim_matches('"').trim_end_matches(".0");
            assert_eq!(value, expected, "{query}");
        }
    }
}
