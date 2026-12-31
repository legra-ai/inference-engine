//! A part of a node expression that nobody needs is not evaluated, so it cannot fail.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

const DATA: &str = ":a :p 1 . :b :q 1 .";
/// Functions of the shapes graph, for the calls below.
const FUNCTIONS: &str = "
    :same a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:arg 0 ] .
    :fixed a sh:ListParameterExpressionFunction ; sh:bodyExpression 1 .
    :two a sh:ListParameterExpressionFunction ; sh:bodyExpression ( 1 2 ) .
    :half a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:divide ( [ shnex:arg 0 ] 0 ) ] .
    :outer a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:abs ( [ :half ( [ shnex:arg 0 ] ) ] ) ] .
    :named a sh:NamedParameterExpressionFunction ; sh:bodyExpression [ :two () ] ;
        sh:parameter [ sh:path :key ; sh:keyParameter true ] .
";
/// Expressions that fail whenever they are evaluated.
const FAILING: [&str; 12] = [
    "[ shnex:pathValues :q ; shnex:focusNode ( :a :b ) ]",
    "[ shnex:instancesOf ( 1 ) ]",
    "[ sparql:abs ( ( 1 2 ) ) ]",
    "[ sparql:divide ( 1 0 ) ]",
    // An argument with two nodes, also if the body leaves it out.
    "[ :same ( ( 1 2 ) ) ]",
    "[ :fixed ( ( 1 2 ) ) ]",
    // A body with two nodes, or without a result.
    "[ :two () ]",
    "[ :half ( 1 ) ]",
    // A call in a body, and in an argument.
    "[ :outer ( 1 ) ]",
    "[ :key 1 ]",
    "[ :fixed ( [ :same ( ( 1 2 ) ) ] ) ]",
    "[ :same ( [ :half ( 1 ) ] ) ]",
];
/// What the rules cannot say about any graph, so that they are refused if they need it.
const UNSUPPORTED: &str = "[ shnex:instancesOf [ shnex:pathValues :q ] ]";
/// What can be around an expression that gives `1`, and still be `1`.
const AROUND: [[&str; 2]; 7] = [
    ["", ""],
    ["[ sparql:abs ( ", " ) ]"],
    ["[ sparql:abs ( [ sparql:abs ( ", " ) ] ) ]"],
    ["[ sparql:abs ( [ shnex:distinct ", " ] ) ]"],
    ["[ sparql:abs ( [ shnex:concat ( ", " ) ] ) ]"],
    ["[ sparql:abs ( [ shnex:if true ; shnex:then ", " ] ) ]"],
    [
        "[ sparql:abs ( [ shnex:if false ; shnex:then 2 ; shnex:else ",
        " ] ) ]",
    ],
];

/// Each expression that fails, with what can be around it: all of it for the first ones, and for
/// each call one form in turn, as calls differ from them only on the inside.
fn failing() -> impl Iterator<Item = (&'static str, [&'static str; 2])> {
    FAILING
        .into_iter()
        .enumerate()
        .flat_map(|(number, failing)| {
            let forms = AROUND.into_iter().enumerate();
            let forms = forms.filter(move |(form, _)| number < 4 || *form == number % AROUND.len());
            forms.map(move |(_, around)| (failing, around))
        })
}
/// The facts of a triple rule with this object, or the message if the run fails.
fn inferred(node: &str, object: &str) -> Result<String, String> {
    let shapes = format!(
        ":S sh:targetNode {node} ; sh:rule [ a sh:TripleRule ;
            sh:subject :s ; sh:predicate :r ; sh:object {object} ] ."
    );
    output_of(&shapes)
}
/// What a run with these shapes writes.
fn output_of(shapes: &str) -> Result<String, String> {
    let args = "data.ttl shapes.ttl --no-metadata --rules rdfs-core --output-format nt";
    let output = run(&format!("{FUNCTIONS}{shapes}"), DATA, args);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(!errors.contains("was used"), "{shapes}: {errors}");
    match output.status.success() {
        true => Ok(String::from_utf8(output.stdout).unwrap()),
        false => Err(errors),
    }
}

#[test]
fn a_branch_that_no_graph_needs_cannot_fail() {
    let exists = ["[ shnex:if [ shnex:exists ", " ] ; shnex:then 1 ]"];
    let first = FAILING[0];
    let others = [(UNSUPPORTED, AROUND[0]), (first, exists)];
    for (failing, [before, after]) in failing().chain(others) {
        for choice in [
            format!("[ shnex:if true ; shnex:then 1 ; shnex:else {failing} ]"),
            format!("[ shnex:if false ; shnex:then {failing} ; shnex:else 1 ]"),
        ] {
            let object = format!("{before}{choice}{after}");
            let facts = inferred(":a", &object).unwrap();
            assert!(facts.contains("/s> <http://e.org/r> \"1\""), "{object}");
        }
    }
}
#[test]
fn a_branch_fails_only_for_the_nodes_that_need_it() {
    for (failing, [before, after]) in failing() {
        let choice = format!(
            "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
                shnex:then 1 ; shnex:else {failing} ]"
        );
        let object = format!("{before}{choice}{after}");
        let facts = inferred(":a", &object).unwrap();
        assert!(facts.contains("/s> <http://e.org/r> \"1\""), "{object}");
        for nodes in [":b", ":a , :b"] {
            let message = inferred(nodes, &object).unwrap_err();
            assert!(message.contains(" fails: "), "{object}: {message}");
        }
    }
}
/// "If any of these evaluations produces an evaluation failure, then the execution of the triple
/// rule produces a failure", and "If any of the rules reports a failure during execution, then the
/// execution of a rule set also produces a failure" (SHACL 1.2 Inference Rules).
#[test]
fn every_failure_that_the_data_decides_ends_the_run_in_the_same_way() {
    let branch = |failing: &str| {
        format!(
            "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
                shnex:then 1 ; shnex:else {failing} ]"
        )
    };
    let [path, class, several, divide, ..] = FAILING.map(branch);
    // The first two depend on a value of the data, and have no branch.
    let by_data =
        "[ sparql:divide ( 1 [ shnex:pathValues [ sh:alternativePath ( :p :zero ) ] ] ) ]";
    let by_kind = "[ sparql:abs ( [ shnex:pathValues [ sh:alternativePath ( :p :other ) ] ] ) ]";
    let cases = [
        (by_data, "http://www.w3.org/ns/sparql#divide"),
        (by_kind, "http://www.w3.org/ns/sparql#abs"),
        (&divide, "http://www.w3.org/ns/sparql#divide"),
        (&several, "http://www.w3.org/ns/sparql#abs"),
        (&path, "http://www.w3.org/ns/shacl-node-expr#focusNode"),
        (&class, "http://www.w3.org/ns/shacl-node-expr#instancesOf"),
    ];
    for (object, part) in cases {
        let shapes = format!(
            ":S sh:targetNode :a , :b , :c ; sh:rule :R . :R a sh:TripleRule ;
                sh:subject [ shnex:var \"focusNode\" ] ; sh:predicate :r ; sh:object {object} ."
        );
        let data = ":a :p 1 . :b :zero 0 ; :other :x . :c :p 1 .";
        let args = "data.ttl shapes.ttl --no-metadata --rules rdfs-core --output-format nt";
        let output = run(&shapes, data, args);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(1), "{object}: {errors}");
        let start = format!("inference-engine: rule <http://e.org/R>: <{part}> fails: ");
        assert!(errors.starts_with(&start), "{object}: {errors}");
        let end = ", for <http://e.org/b> in the default graph\n";
        assert!(errors.ends_with(end), "{object}: {errors}");
    }
}
/// The call that fails is what the message is about, with the reason and the node.
#[test]
fn a_call_in_a_branch_ends_the_run_only_for_the_node_that_needs_it() {
    const ONE: &str = "an argument of a function has to be one node, and here are several";
    const NONE: &str = "the function has no result for its arguments";
    let values = "[ shnex:pathValues :v ]";
    // What fails for two nodes of the data, for a body that has two, and for any data.
    let cases = [
        (format!("[ :same ( {values} ) ]"), "same", ONE),
        (format!("[ :fixed ( {values} ) ]"), "fixed", ONE),
        (
            format!("[ :same ( [ :fixed ( {values} ) ] ) ]"),
            "fixed",
            ONE,
        ),
        ("[ :all () ]".to_owned(), "all", ONE),
        ("[ :same ( [ :all () ] ) ]".to_owned(), "all", ONE),
        ("[ :around ( 1 ) ]".to_owned(), "all", ONE),
        ("[ :same ( ( 1 2 ) ) ]".to_owned(), "same", ONE),
        ("[ :two () ]".to_owned(), "two", ONE),
        ("[ :key 1 ]".to_owned(), "two", ONE),
        ("[ :outer ( 1 ) ]".to_owned(), "divide", NONE),
        (
            "[ :outer ( [ shnex:pathValues :one ] ) ]".to_owned(),
            "divide",
            NONE,
        ),
    ];
    let functions = format!(
        "{FUNCTIONS}
        :all a sh:ListParameterExpressionFunction ; sh:bodyExpression {values} .
        :around a sh:ListParameterExpressionFunction ;
            sh:bodyExpression [ :fixed ( [ :all () ] ) ] ."
    );
    // All have two values, and only `:b` needs the branch.
    let data = ":a :p 1 ; :v 1 , 2 ; :one 1 . :b :v 1 , 2 ; :one 1 . :c :p 1 ; :v 1 , 2 .";
    let args = "data.ttl shapes.ttl --no-metadata --rules rdfs-core --output-format nt";
    for (call, function, reason) in cases {
        for condition in [
            "[ shnex:exists [ shnex:pathValues :p ] ]",
            "[ sparql:equals ( [ shnex:pathValues :p ] 1 ) ]",
            "[ sparql:equals ( [ :same ( [ shnex:pathValues :p ] ) ] 1 ) ]",
        ] {
            let shapes = |nodes: &str| {
                format!(
                    "{functions} :S sh:targetNode {nodes} ; sh:rule :R . :R a sh:TripleRule ;
                        sh:subject [ shnex:var \"focusNode\" ] ; sh:predicate :r ; sh:object
                        [ shnex:if {condition} ; shnex:then 1 ; shnex:else {call} ] ."
                )
            };
            let output = run(&shapes(":a , :c"), data, args);
            let errors = String::from_utf8(output.stderr).unwrap();
            assert!(output.status.success(), "{call}: {errors}");
            assert!(!errors.contains("was used"), "{call}: {errors}");
            let facts = String::from_utf8(output.stdout).unwrap();
            assert_eq!(facts.matches("/r> \"1\"").count(), 2, "{call}: {facts}");
            let output = run(&shapes(":a , :b , :c"), data, args);
            let errors = String::from_utf8(output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(1), "{call}: {errors}");
            let space = match function {
                "divide" => "http://www.w3.org/ns/sparql#",
                _ => "http://e.org/",
            };
            let wanted = format!(
                "inference-engine: rule <http://e.org/R>: <{space}{function}> fails: {reason}, \
                    for <http://e.org/b> in the default graph\n"
            );
            assert_eq!(errors, wanted, "{call}");
        }
    }
}
/// "If N is empty and no argument of expr produces an evaluation failure, then the output nodes of
/// expr are the empty list" (SHACL 1.2 Node Expressions), so the body is not evaluated.
#[test]
fn a_body_fails_only_for_the_nodes_with_all_arguments() {
    let functions = format!(
        "{FUNCTIONS} :from a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ shnex:pathValues :p ; shnex:focusNode
                [ shnex:concat ( [ shnex:var \"focusNode\" ] [ shnex:arg 0 ] ) ] ] ."
    );
    // Only `:a` has the property.
    let value = "[ shnex:pathValues :p ]";
    for call in [
        format!("[ :two ( {value} ) ]"),
        format!("[ :half ( {value} ) ]"),
        format!("[ :from ( {value} ) ]"),
        format!("[ :from ( [ :from ( {value} ) ] ) ]"),
        format!("[ :same ( [ :outer ( {value} ) ] ) ]"),
        format!("[ :fixed ( {value} [ :from ( {value} ) ] ) ]"),
    ] {
        let run = |nodes: &str| {
            let shapes = format!(
                "{functions} :S sh:targetNode {nodes} ; sh:rule [ a sh:TripleRule ;
                    sh:subject :s ; sh:predicate :r ; sh:object {call} ] ."
            );
            let args = "data.ttl shapes.ttl --no-metadata --rules rdfs-core --output-format nt";
            let output = run(&shapes, DATA, args);
            let errors = String::from_utf8(output.stderr).unwrap();
            assert!(!errors.contains("was used"), "{call}: {errors}");
            let facts = String::from_utf8(output.stdout).unwrap();
            (
                output.status.success(),
                facts.contains("/s> <http://e.org/r>"),
            )
        };
        assert_eq!(run(":b"), (true, false), "{call}");
        assert!(!run(":a").0, "{call}");
    }
}
/// Two ways to the same nodes begin with one condition, and no way may be there.
#[test]
fn a_condition_can_be_a_choice_with_a_condition() {
    let object = "[ shnex:if [ shnex:exists [
            shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
            shnex:then [ shnex:pathValues [ sh:zeroOrOnePath :p ] ] ] ] ;
        shnex:then 1 ; shnex:else 2 ]";
    for (node, result) in [(":a", 1), (":b", 2)] {
        let facts = inferred(node, object).unwrap();
        let all = facts
            .lines()
            .filter(|line| line.contains("/s> <http://e.org/r>"));
        let all: Vec<_> = all.collect();
        assert!(
            all.len() == 1 && all[0].contains(&format!("\"{result}\"")),
            "{node}: {all:?}"
        );
    }
}
#[test]
fn a_default_value_fails_only_for_the_nodes_without_a_value() {
    for failing in FAILING {
        let shapes = |node: &str| {
            format!(
                "{FUNCTIONS} :S sh:targetNode {node} ; sh:property [ sh:path :v ;
                    sh:values [ shnex:pathValues :p ] ; sh:defaultValue {failing} ;
                    sh:minCount 2 ] ."
            )
        };
        assert_eq!(check(&shapes(":a"), DATA), ["a "], "{failing}");
        let output = run(&shapes(":b"), DATA, "check data.ttl --shapes shapes.ttl");
        assert_eq!(output.status.code(), Some(2), "{failing}");
    }
}
#[test]
fn a_constraint_does_not_need_the_other_branch_either() {
    for (failing, [before, after]) in failing() {
        let shapes = |node: &str, condition: &str| {
            format!(
                "{FUNCTIONS} :S sh:targetNode {node} ; sh:expression [ sparql:less-than ( {before}
                        [ shnex:if {condition} ; shnex:then 1 ; shnex:else {failing} ]
                    {after} 1 ) ] ."
            )
        };
        // It is not less, so there is a result.
        let known = shapes(":a", "true");
        assert_eq!(check(&known, DATA), ["a a"], "{known}");
        let exists = "[ shnex:exists [ shnex:pathValues :p ] ]";
        let used = shapes(":a", exists);
        assert_eq!(check(&used, DATA), ["a a"], "{used}");
        let output = run(
            &shapes(":b", exists),
            DATA,
            "check data.ttl --shapes shapes.ttl",
        );
        assert_eq!(output.status.code(), Some(2), "{failing}{before}");
    }
}
/// The same in SPARQL, where an error only counts if the other side does not decide.
/// `V` is 1, `E` is a number that is an error, and `B` a condition that is one.
const IN_QUERIES: [(&str, Option<&str>); 26] = [
    ("IF(V = 1, V, E)", Some("1")),
    ("IF(V = 2, E, V)", Some("1")),
    ("IF(V = 1, E, V)", None),
    ("IF(B, V, V)", None),
    ("ABS(IF(V = 1, V, E))", Some("1")),
    ("IF(IF(V = 1, true, B), V, E)", Some("1")),
    ("COALESCE(V, E)", Some("1")),
    ("COALESCE(E, V)", Some("1")),
    ("COALESCE(?none, E, V)", Some("1")),
    ("COALESCE(E, ?none)", None),
    ("ABS(COALESCE(V, E))", Some("1")),
    ("COALESCE(IF(V = 1, E, V), 5)", Some("5")),
    ("IF(COALESCE(B, true), V, E)", Some("1")),
    ("V = 2 && B", Some("false")),
    ("B && V = 2", Some("false")),
    ("V = 1 && B", None),
    ("V = 1 || B", Some("true")),
    ("B || V = 1", Some("true")),
    ("V = 2 || B", None),
    ("(B || V = 1) && !(B && V = 2)", Some("true")),
    ("COALESCE(V = 1 && B, 5)", Some("5")),
    ("!B", None),
    ("V IN (E, V)", Some("true")),
    ("EXISTS { ?s <http://e.org/p> ?o } || B", Some("true")),
    ("B && NOT EXISTS { ?s <http://e.org/p> ?o }", Some("false")),
    (
        "EXISTS { ?s <http://e.org/p> ?o FILTER(B || ?o = 1) }",
        Some("true"),
    ),
];
fn in_query(expression: &str, value: &str) -> String {
    // Names of functions and forms have these letters too.
    let parts = expression.split_inclusive(|c: char| !c.is_ascii_alphanumeric() && c != '?');
    let parts = parts.map(|part| match part.trim_end_matches([' ', ')', ',']) {
        "V" => part.replace('V', value),
        "E" => part.replace('E', &format!("({value} / 0)")),
        "B" => part.replace('B', &format!("({value} / 0 = {value})")),
        _ => part.to_owned(),
    });
    parts.collect()
}
#[test]
fn an_error_in_a_query_counts_only_if_it_decides() {
    for (expression, wanted) in IN_QUERIES {
        let text = in_query(expression, "?v");
        let shapes = format!(
            ":S sh:targetNode :a ; sh:rule [ a sh:SPARQLRule ; sh:construct '''CONSTRUCT {{
                <http://e.org/s> <http://e.org/r> ?x }} WHERE {{ $this <http://e.org/p> ?v
                BIND({text} AS ?x) }}''' ] ."
        );
        let facts = output_of(&shapes).unwrap();
        let mut found = facts
            .lines()
            .filter_map(|line| line.strip_prefix("<http://e.org/s> <http://e.org/r> \""))
            .map(|rest| rest.split('"').next().unwrap());
        assert_eq!(found.next(), wanted, "{text}");
        assert_eq!(found.next(), None, "{text}");
    }
}
#[test]
fn an_error_in_a_constraint_counts_only_if_it_decides() {
    for (expression, wanted) in IN_QUERIES {
        let text = in_query(expression, "$value");
        let same = format!("STR({text}) = '{}'", wanted.unwrap_or("1"));
        let shapes = format!(
            ":S sh:targetNode :a ; sh:property [ sh:path :p ;
                sh:expression [ sh:sparqlExpr \"{same}\" ] ] ."
        );
        // An error gives no node, and then there is a result.
        let expected: &[&str] = if wanted.is_some() { &[] } else { &["a 1"] };
        assert_eq!(check(&shapes, DATA), expected, "{same}");
    }
}
#[test]
fn a_filter_with_an_error_drops_only_what_it_is_about() {
    for (filter, is_there) in [
        ("FILTER((?v / 0 = 1) || ?v = 1)", true),
        ("FILTER(!(?v / 0 = 1))", false),
        (
            "FILTER NOT EXISTS { $this <http://e.org/p> ?o FILTER(?o / 0 = 1) }",
            true,
        ),
        (
            "FILTER EXISTS { $this <http://e.org/p> ?o FILTER(?o / 0 = 1) }",
            false,
        ),
    ] {
        let shapes = format!(
            ":S sh:targetNode :a ; sh:rule [ a sh:SPARQLRule ; sh:construct '''CONSTRUCT {{
                <http://e.org/s> <http://e.org/r> ?v }} WHERE {{ $this <http://e.org/p> ?v
                {filter} }}''' ] ."
        );
        let facts = output_of(&shapes).unwrap();
        let found = facts.contains("/s> <http://e.org/r> \"1\"");
        assert_eq!(found, is_there, "{filter}");
    }
}
