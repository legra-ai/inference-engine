//! Functions that make a new term, inside `coalesce`, `if`, `&&` and `||` of node expressions.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, results, run};
use std::collections::{BTreeMap, BTreeSet};

/// `:a` has an identifier and `:b` has none.
const DATA: &str = ":a a :T ; :id \"known\" . :b a :T .";
const RULE_ARGS: &str = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
/// What makes a term, and the kind of that term.
const MAKERS: [(&str, &str); 4] = [
    ("[ sparql:uuid () ]", "iri"),
    ("[ sparql:struuid () ]", "text"),
    ("[ sparql:bnode () ]", "node"),
    (
        "[ sparql:concat ( [ sparql:struuid () ] \"-x\" ) ]",
        "longer",
    ),
];

fn rule(expression: &str) -> String {
    format!(
        ":S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    )
}
/// The kind of a new term, or the text of a known one.
fn kind(value: &str) -> &str {
    let text = value.split('"').nth(1);
    match text {
        _ if value.starts_with("<urn:uuid:") => "iri",
        _ if value.starts_with("_:") => "node",
        Some(text) if text.len() == 36 => "text",
        Some(text) if text.len() == 38 && text.ends_with("-x") => "longer",
        Some(text) => text,
        None => value,
    }
}
/// The values of each node.
fn values(shapes: &str, data: &str, args: &str) -> BTreeMap<String, Vec<String>> {
    let output = run(shapes, data, args);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{shapes}: {errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines() {
        if let Some((node, value)) = line.split_once(" <http://e.org/r> ") {
            let node = node.trim_start_matches("<http://e.org/");
            let node = node.trim_end_matches('>').to_owned();
            let value = value.trim_end_matches(" .").to_owned();
            all.entry(node).or_default().push(value);
        }
    }
    all
}
/// Functions of the shapes graph, for the calls below.
const CALLED: &str = "
    :first a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:coalesce ( [ shnex:arg 0 ] 1 ) ] .
    :twice a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ sparql:coalesce ( [ sparql:sameTerm ( [ shnex:arg 0 ] [ shnex:arg 0 ] ) ] 1 ) ] .
";
/// The kinds of the values of `:a` and `:b`. No two nodes may have the same new term.
fn kinds(expression: &str) -> [String; 2] {
    let all = values(&format!("{CALLED}{}", rule(expression)), DATA, RULE_ARGS);
    let terms: Vec<_> = all.values().flatten().collect();
    let made = terms.iter().filter(|term| {
        let kinds = ["iri", "text", "node", "longer"];
        kinds.contains(&kind(term))
    });
    let made: Vec<_> = made.collect();
    let different: BTreeSet<_> = made.iter().collect();
    assert_eq!(made.len(), different.len(), "{expression}: {all:?}");
    ["a", "b"].map(|node| {
        let values = all.get(node).into_iter().flatten();
        values
            .map(|value| kind(value))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

#[test]
fn a_new_term_is_a_value_for_the_functions_that_accept_errors() {
    for (new, made) in MAKERS {
        // Text has a truth value, which an IRI and a blank node have not.
        let is_text = ["text", "longer"].contains(&made);
        let or_error = |value| if is_text { value } else { "error" };
        let cases = [
            ("[ sparql:coalesce ( NEW ) ]", [made; 2]),
            ("[ sparql:coalesce ( NEW 1 ) ]", [made; 2]),
            ("[ sparql:coalesce ( 1 NEW ) ]", ["1"; 2]),
            (
                "[ sparql:coalesce ( [ sparql:abs ( \"x\" ) ] NEW 1 ) ]",
                [made; 2],
            ),
            // The value that is there, or else a new one.
            (
                "[ sparql:coalesce ( [ shnex:pathValues :id ] NEW ) ]",
                ["known", made],
            ),
            (
                "[ sparql:if ( [ shnex:exists [ shnex:pathValues :id ] ] 1 NEW ) ]",
                ["1", made],
            ),
            // Only the branch that is taken matters.
            ("[ sparql:if ( true NEW 1 ) ]", [made; 2]),
            ("[ sparql:if ( true 1 NEW ) ]", ["1"; 2]),
            ("[ sparql:if ( false 1 NEW ) ]", [made; 2]),
            ("[ sparql:if ( false NEW 1 ) ]", ["1"; 2]),
            ("[ sparql:if ( true NEW NEW ) ]", [made; 2]),
            // As a condition.
            (
                "[ sparql:coalesce ( [ sparql:if ( NEW 1 2 ) ] \"error\" ) ]",
                [or_error("1"); 2],
            ),
            (
                "[ sparql:coalesce ( [ sparql:logical-and ( NEW true ) ] \"error\" ) ]",
                [or_error("true"); 2],
            ),
            (
                "[ sparql:coalesce ( [ sparql:logical-and ( true NEW ) ] \"error\" ) ]",
                [or_error("true"); 2],
            ),
            (
                "[ sparql:coalesce ( [ sparql:logical-or ( false NEW ) ] \"error\" ) ]",
                [or_error("true"); 2],
            ),
            (
                "[ sparql:coalesce ( [ sparql:logical-or ( NEW false ) ] \"error\" ) ]",
                [or_error("true"); 2],
            ),
            ("[ sparql:logical-and ( NEW false ) ]", ["false"; 2]),
            ("[ sparql:logical-or ( NEW true ) ]", ["true"; 2]),
            // Inside one another, and in other functions.
            (
                "[ sparql:coalesce ( [ sparql:if ( true [ sparql:coalesce ( NEW 1 ) ] 2 ) ] 3 ) ]",
                [made; 2],
            ),
            (
                "[ shnex:distinct [ sparql:coalesce ( NEW 1 ) ] ]",
                [made; 2],
            ),
            (
                "[ sparql:coalesce ( [ sparql:sameTerm ( NEW NEW ) ] 1 ) ]",
                ["false"; 2],
            ),
            ("[ :first ( NEW ) ]", [made; 2]),
            // An argument has one value, however often the body has it.
            ("[ :twice ( NEW ) ]", ["true"; 2]),
        ];
        for (pattern, expected) in cases {
            let expression = pattern.replace("NEW", new);
            assert_eq!(kinds(&expression), expected, "{pattern} with {new}");
        }
    }
}
/// SPARQL 1.2, 17.4.2.9: "calls with the same simple literal" give the same node for one solution.
#[test]
fn a_blank_node_can_belong_to_a_text() {
    for (expression, expected) in [
        (
            "[ sparql:coalesce ( [ sparql:bnode ( \"k\" ) ] 1 ) ]",
            "node",
        ),
        ("[ sparql:coalesce ( [ sparql:bnode ( 5 ) ] 1 ) ]", "1"),
        (
            "[ sparql:coalesce ( [ sparql:bnode ( [ sparql:struuid () ] ) ] 1 ) ]",
            "node",
        ),
        (
            "[ sparql:coalesce ( [ sparql:sameTerm (
                [ sparql:bnode ( \"k\" ) ] [ sparql:bnode ( \"k\" ) ] ) ] 1 ) ]",
            "true",
        ),
        (
            "[ sparql:coalesce ( [ sparql:sameTerm (
                [ sparql:bnode ( \"k\" ) ] [ sparql:bnode ( \"l\" ) ] ) ] 1 ) ]",
            "false",
        ),
    ] {
        assert_eq!(kinds(expression), [expected; 2], "{expression}");
    }
}
/// An expression has one value for a node, however many ways lead to a condition in it.
#[test]
fn a_condition_that_matches_twice_makes_one_term() {
    let many = "[ shnex:exists [ shnex:pathValues :many ] ]";
    let data = ":a a :T ; :many 1 , 2 , 3 . :b a :T .";
    for (new, made) in MAKERS {
        for (pattern, expected) in [
            ("[ sparql:if ( MANY NEW 1 ) ]", [vec![made], vec!["1"]]),
            (
                "[ sparql:coalesce ( [ shnex:if MANY ; shnex:then NEW ] 1 ) ]",
                [vec![made], vec!["1"]],
            ),
            (
                "[ sparql:coalesce ( [ sparql:if ( MANY NEW NEW ) ] ) ]",
                [vec![made], vec![made]],
            ),
            // The condition of one part and the term of another.
            (
                "[ sparql:if ( [ sparql:logical-or ( MANY true ) ] NEW 1 ) ]",
                [vec![made], vec![made]],
            ),
            ("[ shnex:if MANY ; shnex:then NEW ]", [vec![made], vec![]]),
            (
                "[ shnex:concat ( [ shnex:if MANY ; shnex:then 1 ; shnex:else 2 ] NEW NEW ) ]",
                [vec!["1", made, made], vec!["2", made, made]],
            ),
        ] {
            let expression = pattern.replace("MANY", many).replace("NEW", new);
            let all = values(&rule(&expression), data, RULE_ARGS);
            for (node, expected) in ["a", "b"].into_iter().zip(expected) {
                let values = all.get(node).into_iter().flatten();
                let mut found: Vec<_> = values.map(|value| kind(value)).collect();
                found.sort_unstable();
                let mut expected = expected.clone();
                expected.sort_unstable();
                assert_eq!(found, expected, "{node}: {pattern} with {new}");
            }
        }
    }
}
/// "For each combination of members s of S, p of P and o of O, infer a triple", and each of the
/// three is evaluated once.
#[test]
fn each_use_of_a_function_makes_one_term() {
    let data = ":a a :T ; :next :b , :c ; :last :d .";
    let subject = "[ shnex:concat ( [ shnex:pathValues :next ] [ shnex:pathValues :last ] :e ) ]";
    for (new, made) in MAKERS {
        let same = format!("[ sparql:coalesce ( {new} ) ]");
        let shapes = format!(
            ":S sh:targetClass :T ; sh:rule [ a sh:TripleRule ; sh:subject {subject} ;
                sh:predicate :r ; sh:object [ shnex:concat ( {new} {new} {same} ) ] ] ,
                [ a sh:TripleRule ; sh:predicate :r ; sh:object {new} ] ."
        );
        let all = values(&shapes, data, RULE_ARGS);
        let terms: BTreeSet<_> = all.values().flatten().collect();
        assert_eq!(terms.len(), 4, "{new}: {all:?}");
        assert!(terms.iter().all(|term| kind(term) == made), "{all:?}");
        for subject in ["b", "c", "d", "e"] {
            assert_eq!(all[subject].len(), 3, "{new}: {all:?}");
            let own: BTreeSet<_> = all[subject].iter().collect();
            assert_eq!(own, all["b"].iter().collect(), "{new}: {all:?}");
        }
        assert_eq!(all["a"].len(), 1, "{new}: {all:?}");
    }
}
#[test]
fn a_condition_on_a_new_term_has_one_answer() {
    let nodes: Vec<_> = (0..200).map(|n| format!(":n{n} a :T .")).collect();
    let data = nodes.join(" ");
    let new = "[ sparql:struuid () ]";
    let has = format!("[ sparql:contains ( {new} \"abc\" ) ]");
    let first = format!("[ sparql:greater-than ( [ sparql:substr ( {new} 1 1 ) ] \"7\" ) ]");
    for expression in [
        format!("[ sparql:if ( {first} 1 2 ) ]"),
        format!("[ sparql:if ( [ sparql:logical-or ( {first} {has} ) ] 1 2 ) ]"),
        format!("[ sparql:coalesce ( [ shnex:if {first} ; shnex:then 1 ; shnex:else 2 ] 3 ) ]"),
        // The case of the first argument decides how many terms there are before the second.
        format!(
            "[ sparql:coalesce ( [ sparql:plus ( [ sparql:if ( {first} [ sparql:strlen ( {new} ) ] 0 ) ]
                [ sparql:if ( {first} 1 2 ) ] ) ] 3 ) ]"
        ),
    ] {
        let all = values(&rule(&expression), &data, RULE_ARGS);
        assert_eq!(all.len(), 200, "{expression}");
        assert!(all.values().all(|one| one.len() == 1), "{expression}");
        let answers: BTreeSet<_> = all.values().flatten().collect();
        assert!(answers.len() > 1, "{expression}: {answers:?}");
    }
}
#[test]
fn later_rounds_make_no_other_term() {
    // Each round finds one more node of the class, and so a round for each.
    let data: String = (0..12)
        .map(|n| format!(":n{n} :next :n{} . ", n + 1))
        .collect();
    let data = format!("{data} :n0 a :T . :n5 :id \"known\" .");
    for (new, made) in MAKERS {
        let shapes = format!(
            "{} :S sh:rule [ a sh:TripleRule ; sh:subject [ shnex:pathValues :next ] ;
                sh:predicate rdf:type ; sh:object :T ] .",
            rule(&format!(
                "[ sparql:coalesce ( [ shnex:pathValues :id ] {new} ) ]"
            ))
        );
        let mut nodes = BTreeSet::new();
        for more in [
            "--workers 1",
            "--workers 8",
            "--max-memory 1",
            "--workers 8 --max-memory 1",
        ] {
            let all = values(&shapes, &data, &format!("{RULE_ARGS} {more}"));
            assert_eq!(all.len(), 13, "{new} {more}: {all:?}");
            for (node, values) in &all {
                let expected = if node == "n5" { "known" } else { made };
                let found: Vec<_> = values.iter().map(|value| kind(value)).collect();
                assert_eq!(found, [expected], "{node} {new} {more}");
            }
            nodes.insert(all.into_values().flatten().collect::<BTreeSet<_>>().len());
        }
        assert_eq!(nodes, BTreeSet::from([13]), "{new}");
    }
}
#[test]
fn a_check_can_use_a_new_node() {
    let shapes = |values: &str, constraint: &str| {
        format!(
            ":S sh:targetClass :T ; sh:property [ sh:path :none ; sh:values {values} ; {constraint} ] ."
        )
    };
    let new = "[ sparql:coalesce ( [ shnex:pathValues :id ] [ sparql:bnode () ] ) ]";
    let found = check(&shapes(new, "sh:nodeKind sh:BlankNode"), DATA);
    assert_eq!(found, ["a known"]);
    assert!(check(&shapes(new, "sh:minCount 1 ; sh:maxCount 1"), DATA).is_empty());
    let unused = "[ sparql:if ( true 1 [ sparql:bnode () ] ) ]";
    assert!(check(&shapes(unused, "sh:hasValue 1 ; sh:maxCount 1"), DATA).is_empty());
    // A check does not make these terms, also inside another function.
    for name in ["uuid", "struuid"] {
        let new = format!("[ sparql:coalesce ( [ sparql:{name} () ] 1 ) ]");
        let args = "check data.ttl --shapes shapes.ttl";
        let output = run(&shapes(&new, "sh:in ( 1 )"), DATA, args);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{errors}");
        let wanted = format!("{} is not supported yet", name.to_uppercase());
        assert!(errors.contains(&wanted), "{errors}");
    }
}
/// A check has several queries for one expression.
#[test]
fn a_check_makes_one_node_for_each_use() {
    let data = ":a a :T ; :many 1 , 2 , 3 . :b a :T .";
    let new = "[ sparql:bnode () ]";
    let many = "[ shnex:exists [ shnex:pathValues :many ] ]";
    let [three, none] = [3, 0].map(|count| format!("sh:minCount {count} ; sh:maxCount {count}"));
    let cases = [
        // Three matches, and nothing for the other node.
        ("[ shnex:if MANY ; shnex:then NEW ]", "sh:maxCount 1", ""),
        ("[ shnex:if MANY ; shnex:then NEW ]", none.as_str(), "a"),
        ("[ sparql:if ( MANY NEW 1 ) ]", "sh:maxCount 1", ""),
        (
            "[ sparql:coalesce ( [ shnex:if MANY ; shnex:then NEW ] 1 ) ]",
            "sh:maxCount 1",
            "",
        ),
        // Each use is another node, in all of the queries.
        (
            "[ shnex:concat ( NEW NEW [ sparql:coalesce ( NEW ) ] ) ]",
            three.as_str(),
            "",
        ),
        (
            "[ shnex:concat ( [ shnex:if MANY ; shnex:then NEW ] NEW NEW ) ]",
            three.as_str(),
            "b",
        ),
        (
            "[ shnex:concat ( [ shnex:if MANY ; shnex:then NEW ] NEW NEW ) ]",
            "sh:maxCount 2",
            "a",
        ),
    ];
    for (pattern, constraint, expected) in cases {
        let values = pattern.replace("MANY", many).replace("NEW", new);
        let shapes = format!(
            ":S sh:targetClass :T ; sh:property [ sh:path :none ; sh:values {values} ; {constraint} ] ."
        );
        let found: Vec<_> = check(&shapes, data)
            .iter()
            .map(|one| one.trim().to_owned())
            .collect();
        let expected: Vec<_> = expected.split_whitespace().collect();
        assert_eq!(found, expected, "{pattern} with {constraint}");
    }
    // Only a list of one `true` is right, and two of them are two nodes.
    let is_new =
        format!("[ sparql:isBlank ( [ shnex:if {many} ; shnex:then {new} ; shnex:else {new} ] ) ]");
    let shapes = |list: &str| format!(":S sh:targetClass :T ; sh:expression {list} .");
    assert!(check(&shapes(&is_new), data).is_empty());
    let twice = format!("[ shnex:concat ( {is_new} {is_new} ) ]");
    assert_eq!(check(&shapes(&twice), data), ["a a", "b b"]);
    // Two focus nodes do not share a node.
    let values = format!("[ shnex:if {many} ; shnex:then {new} ; shnex:else {new} ]");
    let shapes = format!(
        ":S sh:targetClass :T ; sh:property [ sh:path :none ; sh:values {values} ; sh:nodeKind sh:IRI ] ."
    );
    let found = check_apart(&shapes, data);
    assert_eq!(found.len(), 2, "{found:?}");
    let nodes: BTreeSet<_> = found.iter().filter_map(|one| one.split_once(' ')).collect();
    let nodes: BTreeSet<_> = nodes.into_iter().map(|(_, node)| node).collect();
    assert_eq!(nodes.len(), 2, "{found:?}");
}
/// The results of one run. Another run can give other labels.
fn check_apart(shapes: &str, data: &str) -> Vec<String> {
    results(&run(shapes, data, "check data.ttl --shapes shapes.ttl"))
}
/// A new term has no triples, so such a path leads from it to itself, and to nothing else.
#[test]
fn a_path_from_a_new_term_can_be_an_argument() {
    let functions = format!(
        "{CALLED} :same a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:arg 0 ] .
         :new a sh:ListParameterExpressionFunction ; sh:bodyExpression [ sparql:bnode () ] .
         :end a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:pathValues
            [ sh:zeroOrMorePath :next ] ; shnex:focusNode [ sparql:bnode () ] ] ."
    );
    let data = ":a a :T ; :next :b , :c . :b a :T . :c :next :d .";
    let mut cases: Vec<(String, &str)> = Vec::new();
    for path in [
        "sh:zeroOrMorePath :next",
        "sh:zeroOrOnePath :next",
        "sh:zeroOrMorePath [ sh:inversePath :next ]",
    ] {
        let from =
            |start: &str| format!("[ shnex:pathValues [ {path} ] ; shnex:focusNode {start} ]");
        for (new, made) in MAKERS {
            cases.push((format!("[ :same ( {} ) ]", from(new)), made));
            // A path from the end of a path, and one from the result of a function.
            cases.push((from(&from(new)), made));
            cases.push((from(&format!("[ :same ( {new} ) ]")), made));
        }
        let node = from("[ sparql:bnode () ]");
        cases.push((format!("[ sparql:isBlank ( {node} ) ]"), "true"));
        cases.push((format!("[ sparql:sameTerm ( {node} {node} ) ]"), "false"));
        cases.push((format!("[ :twice ( {node} ) ]"), "true"));
        cases.push((format!("[ :same ( {} ) ]", from("[ :new () ]")), "node"));
        let branch = format!(
            "[ shnex:if [ shnex:exists [ shnex:pathValues :none ] ] ; shnex:then 1 ; shnex:else {node} ]"
        );
        cases.push((format!("[ :same ( {branch} ) ]"), "node"));
        cases.push((
            format!("[ :same ( [ shnex:concat ( {node} [ shnex:pathValues :none ] ) ] ) ]"),
            "node",
        ));
    }
    cases.push(("[ :end () ]".to_owned(), "node"));
    for (expression, expected) in &cases {
        let shapes = format!("{functions}{}", rule(expression));
        let all = values(&shapes, data, RULE_ARGS);
        let found: Vec<_> = all.values().flatten().map(|value| kind(value)).collect();
        assert_eq!(found, [*expected; 2], "{expression}: {all:?}");
        let different: BTreeSet<_> = all.values().flatten().collect();
        let is_new = ["iri", "text", "node", "longer"].contains(expected);
        assert_eq!(different.len(), if is_new { 2 } else { 1 }, "{all:?}");
    }
    // In a check, too.
    let shapes = |values: &str| {
        format!(
            "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :none ; sh:values {values} ; sh:nodeKind sh:IRI ] ."
        )
    };
    assert_eq!(
        check_apart(&shapes("[ :same ( [ :end () ] ) ]"), data).len(),
        2
    );
    // Two new terms are still several nodes, and so are the nodes of a path from a known one.
    for several in [
        "[ :same ( [ shnex:concat ( [ :end () ] [ :end () ] ) ] ) ]",
        // As a member, the empty list is the node `rdf:nil`.
        "[ :same ( [ shnex:concat ( [ :end () ] () ) ] ) ]",
        "[ :same ( [ shnex:pathValues [ sh:zeroOrMorePath :next ] ] ) ]",
    ] {
        let output = run(&format!("{functions}{}", rule(several)), data, RULE_ARGS);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{several}: {errors}");
        assert!(errors.contains("here are several"), "{several}: {errors}");
    }
}
/// An argument is translated a second time to look for another node. A condition in it then has
/// to be about the same new terms, in the same order.
#[test]
fn a_condition_on_new_terms_in_an_argument_has_one_answer() {
    let (iri, node) = ("[ sparql:uuid () ]", "[ sparql:bnode () ]");
    let many = "[ shnex:pathValues [ sh:zeroOrMorePath :next ] ]";
    // This makes a term, and gives no node.
    let nothing = format!("[ sparql:str ( [ shnex:pathValues :next ; shnex:focusNode {iri} ] ) ]");
    let is_node =
        format!("[ shnex:if [ sparql:isBlank ( {node} ) ] ; shnex:then 1 ; shnex:else {many} ]");
    let never = "[ shnex:exists [ shnex:pathValues :none ] ]";
    for argument in [
        format!(
            "[ shnex:if [ sparql:sameTerm ( {node} {node} ) ] ; shnex:then {many} ; shnex:else 1 ]"
        ),
        format!(
            "[ shnex:if [ sparql:logical-and ( [ sparql:isIRI ( {iri} ) ]
                [ sparql:isBlank ( {node} ) ] ) ] ; shnex:then 1 ; shnex:else {many} ]"
        ),
        format!("[ shnex:concat ( {nothing} {is_node} ) ]"),
        format!("[ shnex:if {never} ; shnex:then {nothing} ; shnex:else {is_node} ]"),
    ] {
        let shapes = format!(
            ":same a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:arg 0 ] . {}",
            rule(&format!("[ :same ( {argument} ) ]"))
        );
        let all = values(&shapes, ":a a :T ; :next :b , :c .", RULE_ARGS);
        let found: Vec<_> = all.values().flatten().map(|value| kind(value)).collect();
        assert_eq!(found, ["1"], "{argument}: {all:?}");
    }
}
