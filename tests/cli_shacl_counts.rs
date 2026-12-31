//! `shnex:count` of lists in which a node can be more than once (SHACL 1.2 Node Expressions, 16
//! November 2026, "Count Expressions"): "computed as the length of N, which is 0 if N is empty."
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

/// `:a` has three nodes in two properties, of which one is in both. `:b` has one, and `:c` none.
/// `:b` leads to `:a` in two ways, and `:a` to itself in one.
const DATA: &str = ":a a :T ; :p :x , :y ; :q :y , :z ; :one :a .
    :b a :T ; :q :x ; :only 7 ; :one :a ; :two :a . :c a :T .
    :x :next :y . :y :next :x . :x :size 10 . ";
const P: &str = "[ shnex:pathValues :p ]";
const Q: &str = "[ shnex:pathValues :q ]";

/// The number of nodes for `:a`, `:b` and `:c`, which a check and a triple rule both give.
fn counts(functions: &str, list: &str) -> [usize; 3] {
    numbers(functions, &format!("[ shnex:count {list} ]"))
}
fn numbers(functions: &str, expression: &str) -> [usize; 3] {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :none ; sh:values {expression} ; sh:in () ] ."
    );
    let checked = check(&shapes, DATA);
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata --output-format nt";
    let output = run(&shapes, DATA, args);
    let errors = String::from_utf8_lossy(&output.stderr);
    let is_good = output.status.success() && !errors.contains("no SHACL rule");
    assert!(is_good, "{expression}: {errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    // `<http://e.org/a> <http://e.org/r> "3"^^…`
    let facts = facts.lines().map(|line| {
        let node = line.split(['/', '>']).nth(3).unwrap();
        format!("{node} {}", line.split('"').nth(1).unwrap())
    });
    let mut facts: Vec<_> = facts.collect();
    facts.sort();
    assert_eq!(facts, checked, "{expression}");
    let numbers: Vec<_> = checked
        .iter()
        .map(|one| one[2..].parse().unwrap())
        .collect();
    assert_eq!(checked.len(), 3, "{expression}: {checked:?}");
    numbers.try_into().unwrap()
}

#[test]
fn a_node_counts_as_often_as_it_is_in_the_list() {
    assert_eq!(
        counts("", &format!("[ shnex:concat ( {P} {Q} ) ]")),
        [4, 1, 0]
    );
    assert_eq!(
        counts("", &format!("[ shnex:concat ( {P} {P} 1 1 ) ]")),
        [6, 2, 2]
    );
    assert_eq!(
        counts(
            "",
            &format!("[ shnex:concat ( {P} [ shnex:concat ( {Q} 1 ) ] ) ]")
        ),
        [5, 2, 1]
    );
    // The list has these two numbers, whatever they are.
    let numbers = format!("[ shnex:concat ( [ shnex:count {P} ] [ shnex:count {Q} ] ) ]");
    assert_eq!(counts("", &numbers), [2, 2, 2]);
}
#[test]
fn a_set_has_each_node_once() {
    assert_eq!(
        counts(
            "",
            &format!("[ shnex:distinct [ shnex:concat ( {P} {Q} ) ] ]")
        ),
        [3, 1, 0]
    );
    assert_eq!(
        counts("", "[ shnex:distinct [ shnex:concat ( 1 2 1 ) ] ]"),
        [2, 2, 2]
    );
    let twice = format!("[ shnex:concat ( [ shnex:distinct {P} ] {Q} ) ]");
    assert_eq!(counts("", &twice), [4, 1, 0]);
}
/// Several ways can lead to one node.
#[test]
fn a_path_gives_a_node_once() {
    let path = |path: &str| counts("", &format!("[ shnex:pathValues {path} ]"));
    assert_eq!(path("[ sh:alternativePath ( :p :q ) ]"), [3, 1, 0]);
    assert_eq!(path("[ sh:zeroOrOnePath :p ]"), [3, 1, 1]);
    assert_eq!(
        path("( [ sh:alternativePath ( :p :q ) ] :next )"),
        [2, 1, 0]
    );
    assert_eq!(
        path("( [ sh:alternativePath ( :p :q ) ] [ sh:zeroOrMorePath :next ] )"),
        [3, 2, 0]
    );
    assert_eq!(
        path("[ sh:inversePath [ sh:alternativePath ( :p :q ) ] ]"),
        [0, 0, 0]
    );
}
/// The number is the same, however many ways there are to the start.
#[test]
fn a_start_that_is_found_twice_counts_once() {
    let count = |path: &str, start: &str| {
        counts(
            "",
            &format!("[ shnex:pathValues {path} ; shnex:focusNode {start} ]"),
        )
    };
    // Also `:x` and `:y` lead to each other.
    let several = "( :p [ sh:zeroOrMorePath :next ] )";
    let either = "[ shnex:pathValues [ sh:alternativePath ( :one :two ) ] ]";
    assert_eq!(count(":p", either), [2, 2, 0]);
    assert_eq!(count(several, either), [2, 2, 0]);
}
#[test]
fn each_branch_has_its_number() {
    let when = |then: &str, other: &str| {
        format!("[ shnex:if [ shnex:exists {P} ] ; shnex:then {then} ; shnex:else {other} ]")
    };
    assert_eq!(counts("", &when(Q, "( 1 2 3 )")), [2, 3, 3]);
    let list = format!("[ shnex:concat ( {} {Q} ) ]", when(P, "7"));
    assert_eq!(counts("", &list), [4, 2, 1]);
    let without = format!("[ shnex:if [ shnex:exists {P} ] ; shnex:then {P} ]");
    assert_eq!(counts("", &without), [2, 0, 0]);
}
#[test]
fn a_function_gives_one_node_or_none() {
    // Only `:b` has a value of `:only`, so the function gives a node for `:b` and no other one.
    let text = "[ sparql:str ( [ shnex:pathValues :only ] ) ]";
    assert_eq!(counts("", text), [0, 1, 0]);
    assert_eq!(
        counts("", &format!("[ shnex:concat ( {text} {P} ) ]")),
        [2, 1, 0]
    );
    let function = ":both a sh:NamedParameterExpressionFunction ;
        sh:parameter [ sh:path :one ; sh:keyParameter true ] , [ sh:path :other ] ;
        sh:bodyExpression [ shnex:concat ( [ shnex:arg :one ] [ shnex:arg :other ] ) ] . ";
    assert_eq!(
        counts(function, &format!("[ :one {P} ; :other {Q} ]")),
        [4, 1, 0]
    );
}
/// Such a path ends at its start as well, which counts once, also if no statement has it.
#[test]
fn a_path_without_a_step_counts_its_start_once() {
    let from = |start: &str| {
        let path = "[ sh:zeroOrMorePath :next ]";
        counts(
            "",
            &format!("[ shnex:pathValues {path} ; shnex:focusNode {start} ]"),
        )
    };
    // `:x` and `:y` lead to each other.
    assert_eq!(from(":x"), [2, 2, 2]);
    assert_eq!(from("[ sparql:iri ( \"http://e.org/x\" ) ]"), [2, 2, 2]);
    assert_eq!(from(":nowhere"), [1, 1, 1]);
    assert_eq!(
        from("[ sparql:iri ( \"http://e.org/nowhere\" ) ]"),
        [1, 1, 1]
    );
    assert_eq!(from("[ sparql:plus ( 40 2 ) ]"), [1, 1, 1]);
    // The graph has these two, so there are two ways to the same node.
    assert_eq!(from("[ sparql:plus ( 5 5 ) ]"), [1, 1, 1]);
    assert_eq!(from("[ sparql:iri ( \"http://e.org/a\" ) ]"), [1, 1, 1]);
    assert_eq!(from("[ shnex:pathValues :one ]"), [1, 1, 0]);
    let function = ":of a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ shnex:count [ shnex:pathValues [ sh:zeroOrMorePath :p ] ; shnex:focusNode
            [ shnex:arg 0 ] ] ] . ";
    let of = |argument: &str| numbers(function, &format!("[ :of ( {argument} ) ]"));
    assert_eq!(of("[ shnex:var \"focusNode\" ]"), [3, 1, 1]);
    assert_eq!(of("[ sparql:iri ( \"http://e.org/nowhere\" ) ]"), [1, 1, 1]);
    assert_eq!(of("42"), [1, 1, 1]);
}
/// The message says which case it is, as other ones can run.
#[test]
fn what_cannot_be_counted_is_named() {
    for (input, expected) in [
        (
            "[ shnex:count [ shnex:instancesOf ( :A :B ) ] ]",
            "count> is not supported yet for the instances of several classes together",
        ),
        (
            "[ shnex:count [ shnex:pathValues :p ; shnex:focusNode
                [ shnex:if [ shnex:exists [ shnex:pathValues :one ] ] ;
                    shnex:then [ shnex:pathValues :one ] ; shnex:else :b ] ] ]",
            "count> is not supported yet for nodes that depend on a count, a calculation",
        ),
    ] {
        let shapes = format!(
            ":S sh:targetClass :T ; sh:property
                [ sh:path :none ; sh:values {input} ; sh:in () ] ."
        );
        let output = run(&shapes, DATA, "check data.ttl --shapes shapes.ttl");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{input}: {errors}");
        assert!(errors.contains(expected), "{input}: {errors}");
        let shapes = format!(
            ":S sh:targetClass :T ; sh:rule
                [ a sh:TripleRule ; sh:predicate :r ; sh:object {input} ] ."
        );
        let output = run(&shapes, DATA, "data.ttl --shapes shapes.ttl");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{input}: {errors}");
        assert!(errors.contains(expected), "{input}: {errors}");
    }
}
