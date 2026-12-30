//! `coalesce`, `if`, `&&` and `||` in node expressions. They can have a result although an
//! argument is an error, has no node or has several. SHACL 1.2 Node Expressions calls the last
//! two an error too, and the tables are those of SPARQL.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};
use std::collections::BTreeSet;

/// Every argument has another value for them.
const NODES: [&str; 4] = [":yes", ":no", ":none", ":many"];
const DATA: &str = ":yes :flag true ; :n 1 . :no :flag false ; :n -1 .
    :none :n 0 . :many :flag true , false ; :n 1 , 2 .
    :yes :next :yes . :no :next :no . :many :next :yes , :also . :also :flag true .";
/// Functions of the shapes graph, for the calls below.
const CALLED: &str = "
    :same a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:arg 0 ] .
    :flags a sh:ListParameterExpressionFunction ; sh:bodyExpression [ shnex:pathValues :flag ] .
    :less a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:less-than ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] .
    :or a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:coalesce ( [ shnex:pathValues :flag ] [ shnex:arg 0 ] ) ] .
";
/// A value, or an error.
type Value = Option<bool>;
/// What a function gives for two arguments.
type Table = fn(Value, Value) -> Value;
const YES: Value = Some(true);
const NO: Value = Some(false);
/// Expressions, and the value of each for each node.
const ARGUMENTS: [(&str, [Value; 4]); 29] = [
    ("true", [YES; 4]),
    ("false", [NO; 4]),
    // No node, several nodes, and failures.
    ("[ shnex:var \"unbound\" ]", [None; 4]),
    ("[ shnex:if false ; shnex:then true ]", [None; 4]),
    ("( true false )", [None; 4]),
    ("[ shnex:instancesOf 42 ]", [None; 4]),
    ("[ sparql:abs ( \"x\" ) ]", [None; 4]),
    ("[ shnex:pathValues :flag ]", [YES, NO, None, None]),
    (
        "[ shnex:distinct [ shnex:pathValues :flag ] ]",
        [YES, NO, None, None],
    ),
    // One node by two ways.
    (
        "[ shnex:pathValues [ sh:alternativePath ( :flag :flag ) ] ]",
        [YES, NO, None, None],
    ),
    (
        "[ shnex:exists [ shnex:pathValues :flag ] ]",
        [YES, YES, NO, YES],
    ),
    (
        "[ sparql:greater-than ( [ shnex:count [ shnex:pathValues :flag ] ] 1 ) ]",
        [NO, NO, NO, YES],
    ),
    // A division by zero for `:none`.
    (
        "[ sparql:greater-than ( [ sparql:divide ( 1 [ shnex:pathValues :n ] ) ] 0 ) ]",
        [YES, NO, None, None],
    ),
    (
        "[ shnex:if [ shnex:exists [ shnex:pathValues :flag ] ] ;
            shnex:then true ; shnex:else [ shnex:instancesOf 42 ] ]",
        [YES, YES, None, YES],
    ),
    (
        "[ shnex:if [ shnex:exists [ shnex:pathValues :flag ] ] ; shnex:else false ]",
        [None, None, NO, None],
    ),
    (
        "[ sparql:logical-not ( [ shnex:pathValues :flag ] ) ]",
        [NO, YES, None, None],
    ),
    (
        "[ sparql:coalesce ( [ shnex:pathValues :flag ] false ) ]",
        [YES, NO, NO, NO],
    ),
    (
        "[ shnex:if [ sparql:coalesce ( [ shnex:pathValues :flag ] false ) ] ;
            shnex:then true ; shnex:else false ]",
        [YES, NO, NO, NO],
    ),
    // Calls: an argument or a body with no node or with several, and an argument that fails.
    (
        "[ :same ( [ :same ( [ shnex:pathValues :flag ] ) ] ) ]",
        [YES, NO, None, None],
    ),
    ("[ :flags () ]", [YES, NO, None, None]),
    (
        "[ :less ( 0 [ sparql:divide ( 1 [ shnex:pathValues :n ] ) ] ) ]",
        [YES, NO, None, None],
    ),
    ("[ :or ( true ) ]", [YES, NO, YES, YES]),
    // A condition that is an error for some nodes.
    (
        "[ shnex:if [ sparql:logical-and ( [ shnex:pathValues :flag ] true ) ] ;
            shnex:then true ; shnex:else false ]",
        [YES, NO, None, None],
    ),
    // Paths from another node. Both starts of `:many` lead to `true`.
    (
        "[ shnex:pathValues :flag ; shnex:focusNode [ shnex:pathValues :next ] ]",
        [YES, NO, None, None],
    ),
    // Paths without a step, from a node of the data and from one that is in no statement.
    (
        "[ shnex:pathValues [ sh:zeroOrMorePath :next ] ;
            shnex:focusNode [ shnex:pathValues :flag ] ]",
        [YES, NO, None, None],
    ),
    (
        "[ sparql:equals ( [ shnex:pathValues [ sh:zeroOrOnePath :next ] ;
            shnex:focusNode [ sparql:plus ( [ shnex:pathValues :n ] 100 ) ] ] 101 ) ]",
        [YES, NO, NO, None],
    ),
    (
        "[ sparql:isIRI ( [ shnex:pathValues [ sh:zeroOrMorePath :next ] ] ) ]",
        [YES, YES, YES, None],
    ),
    // Counts of a list with a node twice, and of a path that can have no step.
    (
        "[ sparql:greater-than ( [ shnex:count
            [ shnex:concat ( [ shnex:pathValues :flag ] [ shnex:pathValues :flag ] ) ] ] 2 ) ]",
        [NO, NO, NO, YES],
    ),
    (
        "[ sparql:less-than (
            [ shnex:count [ shnex:pathValues [ sh:zeroOrMorePath :next ] ] ] 2 ) ]",
        [YES, YES, YES, NO],
    ),
];
/// The functions with two of the arguments, and what SPARQL says about them.
const FUNCTIONS: [(&str, Table); 7] = [
    ("[ sparql:logical-and ( A B ) ]", |a, b| match (a, b) {
        (NO, _) | (_, NO) => NO,
        (YES, YES) => YES,
        _ => None,
    }),
    ("[ sparql:logical-or ( A B ) ]", |a, b| match (a, b) {
        (YES, _) | (_, YES) => YES,
        (NO, NO) => NO,
        _ => None,
    }),
    ("[ sparql:coalesce ( A B ) ]", |a, b| a.or(b)),
    (
        "[ sparql:if ( A B false ) ]",
        |a, b| if a? { b } else { NO },
    ),
    (
        "[ sparql:if ( A true B ) ]",
        |a, b| if a? { YES } else { b },
    ),
    // Inside one another, and inside a function that does not handle errors.
    (
        "[ sparql:coalesce ( [ sparql:logical-and ( A B ) ] [ sparql:if ( B A true ) ] true ) ]",
        |a, b| {
            let and = match (a, b) {
                (NO, _) | (_, NO) => NO,
                (YES, YES) => YES,
                _ => None,
            };
            let choice = b.and_then(|b| if b { a } else { YES });
            and.or(choice).or(YES)
        },
    ),
    (
        "[ sparql:logical-not ( [ sparql:coalesce ( A B ) ] ) ]",
        |a, b| a.or(b).map(|value| !value),
    ),
];
/// Every use of a function with two arguments, and its value for each node.
fn uses() -> impl Iterator<Item = (String, [Value; 4])> {
    let functions = FUNCTIONS.iter().enumerate();
    functions.flat_map(|(number, (function, result))| {
        let pairs = (0..ARGUMENTS.len())
            .flat_map(|one| (0..ARGUMENTS.len()).map(move |other| (one, other)));
        // Each pair is for one of the first five functions, which would take minutes otherwise.
        // The last two need too many rules if both arguments have parts of their own.
        let pairs = pairs.filter(move |(one, other)| {
            (one * 3 + other + number) % 5 == 0 && (number < 5 || one.min(other) < &8)
        });
        pairs.map(move |(one, other)| {
            let [(one, first), (other, second)] = [&ARGUMENTS[one], &ARGUMENTS[other]];
            let text = function.replace('A', one).replace('B', other);
            let values = std::array::from_fn(|at| result(first[at], second[at]));
            (text, values)
        })
    })
}
fn rule(node: &str, name: &str, object: &str) -> String {
    format!(
        "{name}Shape sh:targetNode {node} ; sh:rule {name} . {name} a sh:TripleRule ;
            sh:subject [ shnex:var \"focusNode\" ] ; sh:predicate {name}Is ; sh:object {object} .\n"
    )
}
const RUN: &str = "data.ttl shapes.ttl --no-metadata --rules rdfs-core --output-format nt";

#[test]
fn a_value_is_the_one_that_sparql_gives() {
    let all: Vec<_> = uses().collect();
    let mut known = 0;
    for part in all.chunks(40) {
        let mut shapes = CALLED.to_owned();
        let mut expected = BTreeSet::new();
        for (number, (text, values)) in part.iter().enumerate() {
            let values = NODES.iter().zip(values);
            let values = values.filter_map(|(node, value)| Some((*node, (*value)?)));
            let mut nodes = Vec::new();
            for (node, value) in values {
                nodes.push(node);
                expected.insert(format!(
                    "<http://e.org/{}> <http://e.org/r{number}Is> \
                     \"{value}\"^^<http://www.w3.org/2001/XMLSchema#boolean> .",
                    &node[1..],
                ));
            }
            if !nodes.is_empty() {
                shapes += &rule(&nodes.join(" , "), &format!(":r{number}"), text);
            }
        }
        let output = run(&shapes, DATA, RUN);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{errors}");
        assert!(!errors.contains("was used"), "{errors}");
        let facts = String::from_utf8(output.stdout).unwrap();
        let found = facts.lines().filter(|line| line.contains("Is> \""));
        let found: BTreeSet<_> = found.map(str::to_owned).collect();
        let wrong: Vec<_> = expected.symmetric_difference(&found).take(10).collect();
        assert!(wrong.is_empty(), "{wrong:#?} of {part:#?}");
        known += expected.len();
    }
    assert!(known > 1_400, "{known}");
}
#[test]
fn an_error_ends_the_run_for_the_node_that_has_it() {
    let mut ends = 0;
    // There are many, so only some of them. The step meets every function and argument.
    let errors = uses().flat_map(|(text, values)| {
        let nodes = NODES.into_iter().zip(values);
        let nodes = nodes.filter(|(_, value)| value.is_none());
        nodes
            .map(|(node, _)| (text.clone(), node))
            .collect::<Vec<_>>()
    });
    for (text, node) in errors.step_by(11) {
        let output = run(&format!("{CALLED}{}", rule(node, ":r", &text)), DATA, RUN);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(1), "{node} {text}: {errors}");
        // `!` has no result because its argument has none.
        let text = text.trim_start_matches("[ sparql:logical-not ( ");
        let function = text.split([' ', ':']).nth(2).unwrap();
        let start = format!(
            "inference-engine: rule <http://e.org/r>: \
             <http://www.w3.org/ns/sparql#{function}> fails: "
        );
        assert!(errors.starts_with(&start), "{node} {text}: {errors}");
        let end = format!(", for <http://e.org/{}> in the default graph\n", &node[1..]);
        assert!(errors.ends_with(&end), "{node} {text}: {errors}");
        ends += 1;
    }
    assert!(ends > 50, "{ends}");
}
/// The function always gives one node, or the run ends. So no rule asks whether it has none.
#[test]
fn a_function_can_be_the_condition_of_a_rule() {
    let condition = "[ sparql:coalesce ( [ shnex:pathValues :flag ] false ) ]";
    let object = format!("[ shnex:if {condition} ; shnex:then 1 ; shnex:else 2 ]");
    let output = run(&rule(&NODES.join(" , "), ":r", &object), DATA, RUN);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    let number = |line: &str| {
        let (node, value) = line.split_once("> <http://e.org/rIs> \"")?;
        Some(format!(
            "{} {}",
            node.rsplit('/').next()?,
            value.split('"').next()?
        ))
    };
    let mut found: Vec<_> = facts.lines().filter_map(number).collect();
    found.sort();
    assert_eq!(found, ["many 2", "no 2", "none 2", "yes 1"], "{errors}");
}
/// The example of the draft: the full name, or else one that is made of two parts.
#[test]
fn a_shape_can_calculate_a_value_with_a_fallback() {
    let shapes = "
        :Shape sh:targetSubjectsOf :first ; sh:property [ sh:path :displayName ;
            sh:values [ sparql:coalesce (
                [ shnex:pathValues :fullName ]
                [ sparql:concat ( [ shnex:pathValues :first ] \" \" [ shnex:pathValues :last ] ) ]
                \"nobody\" ) ] ;
            sh:in ( \"Ann Lee\" ) ] .";
    let data = ":a :first \"A\" ; :fullName \"Ann Lee\" . :b :first \"Ann\" ; :last \"Lee\" .
        :c :first \"Cy\" ; :last \"Lee\" . :d :first \"Dee\" .
        :e :first \"E\" ; :fullName \"Ann Lee\" , \"Eve\" .";
    let found = check(shapes, data);
    assert_eq!(found, ["c Cy Lee", "d nobody", "e nobody"]);
}
#[test]
fn a_part_that_no_graph_needs_can_be_anything() {
    // The library cannot have this one as an argument.
    let other = "[ shnex:concat ( [ shnex:pathValues :flag ] [ shnex:pathValues :n ] ) ]";
    for text in [
        format!("[ sparql:coalesce ( true {other} ) ]"),
        format!("[ sparql:coalesce ( ( 1 2 ) true {other} ) ]"),
        format!("[ sparql:if ( true true {other} ) ]"),
        format!("[ sparql:if ( false {other} true ) ]"),
    ] {
        let output = run(&rule(":yes", ":r", &text), DATA, RUN);
        let facts = String::from_utf8(output.stdout).unwrap();
        assert!(facts.contains("/rIs> \"true\""), "{text}");
    }
    let output = run(
        &rule(
            ":yes",
            ":r",
            &format!("[ sparql:coalesce ( {other} true ) ]"),
        ),
        DATA,
        RUN,
    );
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("is not supported yet"), "{errors}");
}
#[test]
fn a_check_calculates_the_same() {
    for (text, values) in ARGUMENTS {
        let nodes = NODES.join(" , ");
        let shapes = format!(
            "{CALLED} :Shape sh:targetNode {nodes} ; sh:property [ sh:path :displayName ;
                sh:values [ sparql:coalesce ( {text} \"error\" ) ] ; sh:in () ] ."
        );
        let expected = NODES.iter().zip(values).map(|(node, value)| {
            let value = value.map_or_else(|| "error".to_owned(), |value| value.to_string());
            format!("{} {value}", &node[1..])
        });
        let mut found: BTreeSet<_> = check(&shapes, DATA).into_iter().collect();
        // Without the notes.
        found.retain(|line| !line.contains("http://www.w3.org/"));
        assert_eq!(found, expected.collect(), "{text}");
    }
}
#[test]
fn a_node_stays_as_it_is() {
    let data = ":iri :v :x . :blank :v _:b . _:b :name \"b\" . :text :v \"hi\"@en-GB .
        :malformed :v \"x\"^^xsd:integer .";
    let nodes = ":iri , :blank , :text , :malformed";
    let object = "[ sparql:coalesce ( [ shnex:pathValues :v ] \"other\" ) ]";
    let output = run(&rule(nodes, ":r", object), data, RUN);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    let of = |property: &str| {
        let property = format!("<http://e.org/{property}>");
        let facts = facts.lines().filter_map(|line| {
            let (subject, rest) = line.split_once(' ')?;
            let (predicate, object) = rest.split_once(' ')?;
            (predicate == property).then_some((subject, object))
        });
        facts.collect::<BTreeSet<_>>()
    };
    assert_eq!(of("v").len(), 4, "{facts}");
    assert_eq!(of("rIs"), of("v"));
}
