//! A path in a node expression that starts from the node of another expression (SHACL 1.2 Node
//! Expressions, 16 November 2026, "Path Values Expressions"). "If N has 0 members, then the
//! output nodes are the empty list. If N has more than 1 member, an evaluation failure is
//! reported."
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

/// `:a` knows one person, `:b` nobody, and `:c` a text.
const DATA: &str = ":a a :T ; :knows :x ; :also :x . :b a :T . :c a :T ; :knows \"text\" .
    :x :name \"Xi\" , \"Ksi\" ; :next :y . :y :name \"Ypsilon\" ; :next :x . ";
/// One more node that `:a` knows.
const SECOND: &str = ":a :knows :y . ";

/// The values of an expression, once as facts of a triple rule and once in a check.
fn values(functions: &str, expression: &str, data: &str) -> Vec<String> {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :none ; sh:values {expression} ; sh:in () ] ."
    );
    let checked = check(&shapes, data);
    let output = inferring(functions, expression, data);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{expression}: {errors}");
    assert!(!errors.contains("no SHACL rule"), "{expression}: {errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    let count = facts.lines().filter(|line| line.contains("e.org/r>"));
    assert_eq!(count.count(), checked.len(), "{expression}: {facts}");
    checked
}
fn inferring(functions: &str, expression: &str, data: &str) -> std::process::Output {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata --output-format nt";
    run(&shapes, data, args)
}
/// Both runs end with an error that names the property and the node.
fn fails(functions: &str, expression: &str, data: &str) {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :none ; sh:values {expression} ; sh:in () ] ."
    );
    let checked = run(&shapes, data, "check data.ttl --shapes shapes.ttl");
    assert_eq!(checked.status.code(), Some(2), "{expression}");
    for output in [checked, inferring(functions, expression, data)] {
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{expression}: {errors}");
        assert!(
            errors.contains("shacl-node-expr#focusNode>")
                && errors.contains("a path has to start from one node, and here are several")
                && errors.contains("<http://e.org/a>"),
            "{expression}: {errors}"
        );
    }
}
fn names(start: &str) -> String {
    format!("[ shnex:pathValues :name ; shnex:focusNode {start} ]")
}
const KNOWN: &str = "[ shnex:pathValues :knows ]";

#[test]
fn a_path_can_start_from_a_node_of_the_data() {
    assert_eq!(values("", &names(KNOWN), DATA), ["a Ksi", "a Xi"]);
    fails("", &names(KNOWN), &format!("{DATA}{SECOND}"));
}
/// It is one node, however many ways lead to it. In a list it counts twice.
#[test]
fn a_start_that_is_found_twice_is_one_node() {
    let both = "[ shnex:pathValues [ sh:alternativePath ( :knows :also ) ] ]";
    assert_eq!(values("", &names(both), DATA), ["a Ksi", "a Xi"]);
    let list = "[ shnex:concat ( [ shnex:pathValues :knows ] [ shnex:pathValues :also ] ) ]";
    fails("", &names(list), DATA);
    let distinct = format!("[ shnex:distinct {list} ]");
    assert_eq!(values("", &names(&distinct), DATA), ["a Ksi", "a Xi"]);
}
#[test]
fn starts_can_be_inside_of_each_other() {
    let next = format!("[ shnex:pathValues :next ; shnex:focusNode {KNOWN} ]");
    assert_eq!(values("", &names(&next), DATA), ["a Ypsilon"]);
    fails("", &names(&next), &format!("{DATA}:x :next :z . "));
    // The first path ends at several nodes. That is no start.
    let count = format!("[ shnex:count {} ]", names(KNOWN));
    assert_eq!(values("", &count, DATA), ["a 2", "b 0", "c 0"]);
}
#[test]
fn every_path_can_start_there() {
    let from = |path: &str| format!("[ shnex:pathValues {path} ; shnex:focusNode {KNOWN} ]");
    // A path without a step ends where it starts, also at a text.
    let any = from("[ sh:zeroOrMorePath :next ]");
    assert_eq!(values("", &any, DATA), ["a x", "a y", "c text"]);
    let one = from("[ sh:zeroOrOnePath :name ]");
    assert_eq!(values("", &one, DATA), ["a Ksi", "a Xi", "a x", "c text"]);
    let back = from("[ sh:inversePath :knows ]");
    assert_eq!(values("", &back, DATA), ["a a", "c c"]);
}
/// A path without a step ends at its start, whether or not the graph has such a node.
#[test]
fn a_path_can_start_from_what_is_calculated() {
    let from = |path: &str, start: &str| {
        let path = format!("[ shnex:pathValues {path} ; shnex:focusNode {start} ]");
        values("", &path, DATA)
    };
    let any = "[ sh:zeroOrMorePath :next ]";
    assert_eq!(from(any, "[ sparql:plus ( 1 1 ) ]"), ["a 2", "b 2", "c 2"]);
    let count = format!("[ shnex:count {KNOWN} ]");
    assert_eq!(from(any, &count), ["a 1", "b 0", "c 1"]);
    let text = format!("[ sparql:str ( {KNOWN} ) ]");
    assert_eq!(from("[ sh:zeroOrOnePath :name ]", &text), ["a x", "c text"]);
    // The target node is known before, also in a branch.
    let itself = "[ shnex:if [ shnex:exists [ shnex:pathValues :also ] ] ;
        shnex:then [ shnex:var \"focusNode\" ] ]";
    assert_eq!(from(any, itself), ["a a"]);
    let count = format!(
        "[ shnex:count [ shnex:pathValues {any} ; shnex:focusNode [ shnex:var \"focusNode\" ] ] ]"
    );
    assert_eq!(values("", &count, DATA), ["a 1", "b 1", "c 1"]);
    // An argument of a function is calculated in the same way.
    let function = ":of a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ shnex:pathValues [ sh:zeroOrMorePath :next ] ; shnex:focusNode [ shnex:arg 0 ] ] . ";
    let call = "[ :of ( [ sparql:plus ( 1 1 ) ] ) ]";
    assert_eq!(values(function, call, DATA), ["a 2", "b 2", "c 2"]);
    // The function gives a node of the graph here, and the path goes on.
    let node = format!("[ sparql:iri ( {text} ) ]");
    let text = "[ shnex:if [ shnex:exists [ shnex:pathValues :also ] ] ; shnex:then ".to_owned();
    let node = format!("{text}{node} ]");
    assert_eq!(from(any, &node), ["a x", "a y"]);
    assert_eq!(from(":name", &node), ["a Ksi", "a Xi"]);
}
/// The branch of an `if` that a node does not need cannot fail for it.
#[test]
fn a_start_can_be_in_a_branch() {
    let data = format!("{DATA}{SECOND}");
    let when = |then: &str, other: &str| {
        format!(
            "[ shnex:if [ shnex:exists [ shnex:pathValues :also ] ] ;
                shnex:then {then} ; shnex:else {other} ]"
        )
    };
    let safe = when("\"also\"", &names(KNOWN));
    assert_eq!(values("", &safe, &data), ["a also"]);
    fails("", &when(&names(KNOWN), "\"other\""), &data);
    let start = when("[ shnex:pathValues :also ]", KNOWN);
    assert_eq!(values("", &names(&start), &data), ["a Ksi", "a Xi"]);
}
#[test]
fn conditions_and_functions_can_have_such_paths() {
    let is_there = format!(
        "[ shnex:if [ shnex:exists {} ] ; shnex:then \"yes\" ; shnex:else \"no\" ]",
        names(KNOWN)
    );
    assert_eq!(values("", &is_there, DATA), ["a yes", "b no", "c no"]);
    fails("", &is_there, &format!("{DATA}{SECOND}"));
    let function = ":of a sh:NamedParameterExpressionFunction ;
        sh:parameter [ sh:path :start ; sh:keyParameter true ] ;
        sh:bodyExpression [ shnex:pathValues :name ; shnex:focusNode [ shnex:arg :start ] ] . ";
    let call = format!("[ :start {KNOWN} ]");
    assert_eq!(values(function, &call, DATA), ["a Ksi", "a Xi"]);
    fails(function, &call, &format!("{DATA}{SECOND}"));
}
/// An expression that always fails is no problem where nobody evaluates it.
#[test]
fn several_starts_only_fail_where_they_are_used() {
    let two = names("( :x :y )");
    let when = |property: &str| {
        format!(
            "[ shnex:if [ shnex:exists [ shnex:pathValues {property} ] ] ;
                shnex:then {two} ; shnex:else \"other\" ]"
        )
    };
    let others = ["a other", "b other", "c other"];
    assert_eq!(values("", &when(":nothing"), DATA), others);
    fails("", &when(":also"), DATA);
    // Without its argument, a function is not called.
    let function = ":of a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ shnex:pathValues :name ; shnex:focusNode
            [ shnex:concat ( [ shnex:var \"focusNode\" ] [ shnex:arg 0 ] ) ] ] . ";
    let call = |argument: &str| format!("[ :of ( {argument} ) ]");
    assert!(values(function, &call("[ shnex:pathValues :nothing ]"), DATA).is_empty());
    fails(function, &call(KNOWN), DATA);
}
/// Two expressions that a random test found. Nothing in them fails, as the parts that would are
/// not evaluated.
#[test]
fn calls_and_branches_can_be_nested() {
    let functions = ":start a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ shnex:pathValues [ sh:zeroOrMorePath :q ] ; shnex:focusNode
                [ shnex:concat ( [ shnex:var \"focusNode\" ] [ shnex:arg 1 ] ) ] ] .
        :same a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ sparql:sameTerm ( [ shnex:var \"focusNode\" ] [ shnex:arg 0 ] ) ] .
        :all a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ :start ( [ :same ( [ shnex:arg 2 ] ) ]
                [ :start ( [ shnex:arg 0 ] [ shnex:arg 2 ] ) ] ) ] . ";
    let call = "[ :all ( [ shnex:var \"focusNode\" ]
        [ shnex:pathValues :q ; shnex:focusNode [ :same ( [ shnex:pathValues :n ] ) ] ]
        [ :same ( [ sparql:less-than ( 1 1 ) ] ) ] ) ]";
    let data = ":a a :T ; :p 0 , 3 ; :q :a . :b a :T ; :p :a , 3 ; :q 2 . :c a :T . ";
    assert!(values(functions, call, data).is_empty());

    let functions = ":Then a sh:NamedParameterExpressionFunction ;
        sh:parameter [ sh:path :if ; sh:keyParameter true ] , [ sh:path :then ; sh:optional true ] ;
        sh:bodyExpression [ shnex:if [ shnex:exists [ shnex:arg :if ] ] ;
            shnex:then [ shnex:arg :then ] ] . ";
    let call = "[ :if [ shnex:pathValues [ sh:inversePath :p ] ;
            shnex:focusNode [ shnex:pathValues :q ] ] ;
        :then [ sparql:less-than ( [ shnex:pathValues :n ] [ shnex:concat ( 2 3 ) ] ) ] ]";
    let data = ":a a :T ; :n 0 ; :p 2 ; :q :b . :b a :T ; :n 2 ; :p 1 ; :q :b .
        :c a :T ; :n 3 ; :p :c , 0 ; :q :a . ";
    assert!(values(functions, call, data).is_empty());
}
