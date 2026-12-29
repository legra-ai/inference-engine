//! Constraints that are node expressions: `sh:expression`.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

const DATA: &str = ":a :p 1 , 5 ; :iban \"DE12\" ; :country :de ; :ok true .
    :b :p 7 ; :iban \"DE98\" ; :country :ee ; :ok true , false .
    :c :ok \"1\"^^<http://www.w3.org/2001/XMLSchema#boolean> ; :also true .
    :d :ok true ; :also true .
    :de :code \"de\" . :ee :code \"ee\" .";
const ALL: &str = "sh:targetNode :a , :b , :c , :d";

fn cases(cases: &[(&str, &[&str])]) {
    for (constraint, expected) in cases {
        let shapes = format!(":S {ALL} ; {constraint} .");
        assert_eq!(check(&shapes, DATA), *expected, "{constraint}");
    }
}
/// The example of the draft.
#[test]
fn an_expression_sees_the_focus_node_and_the_value() {
    cases(&[(
        "sh:property [ sh:path :iban ; sh:expression [ sparql:strstarts (
            [ shnex:var \"value\" ]
            [ sparql:ucase ( [ shnex:pathValues ( :country :code ) ] ) ] ) ] ]",
        &["b DE98"],
    )]);
}
#[test]
fn it_is_evaluated_once_for_each_value() {
    cases(&[
        (
            "sh:property [ sh:path :p ;
                sh:expression [ sparql:less-than ( [ shnex:var \"value\" ] 5 ) ] ]",
            &["a 5", "b 7"],
        ),
        // The value of a node shape is the node itself.
        (
            "sh:expression [ shnex:exists [ shnex:pathValues :p ;
                shnex:focusNode [ shnex:var \"value\" ] ] ]",
            &["c c", "d d"],
        ),
        // A path without a step leads from the value to itself.
        (
            "sh:property [ sh:path :p ; sh:expression [ shnex:exists [
                shnex:pathValues [ sh:zeroOrMorePath :next ] ;
                shnex:focusNode [ shnex:var \"value\" ] ] ] ]",
            &[],
        ),
    ]);
}
#[test]
fn only_a_single_true_will_do() {
    let ok = "[ shnex:pathValues :ok ]";
    let also = "[ shnex:pathValues :also ]";
    let of = |expression: &str| {
        let shapes = format!(":S {ALL} ; sh:expression {expression} .");
        check(&shapes, DATA)
    };
    // `:b` has `false` as well.
    assert_eq!(of(ok), ["b b"]);
    // `:d` has two of them now, and `:c` has two spellings.
    let both = format!("[ shnex:concat ( {ok} {also} ) ]");
    assert_eq!(of(&both), ["b b", "c c", "d d"]);
    // Here `:d` has one.
    let distinct = format!("[ shnex:distinct {both} ]");
    assert!(!of(&distinct).contains(&"d d".to_owned()));
    // Two ways lead to the same node, which the path gives once.
    let ways = "[ shnex:pathValues [ sh:alternativePath ( :ok :also ) ] ]";
    assert!(!of(ways).contains(&"d d".to_owned()));
    let everybody = ["a a", "b b", "c c", "d d"];
    assert_eq!(of("true"), Vec::<String>::new());
    assert_eq!(of("false"), everybody);
    assert_eq!(of("( true true )"), everybody);
    let branch = |then: &str| {
        format!("[ shnex:if [ shnex:exists {also} ] ; shnex:then {then} ; shnex:else true ]")
    };
    assert_eq!(of(&branch("( true true )")), ["c c", "d d"]);
    assert_eq!(of(&branch("true")), Vec::<String>::new());
}
#[test]
fn a_count_can_start_with_the_value() {
    let count = |path: &str| {
        format!(
            ":S sh:targetNode :a , :b ; sh:property [ sh:path :country ; sh:expression [
                sparql:equals ( [ shnex:count [ shnex:pathValues {path} ;
                    shnex:focusNode [ shnex:var \"value\" ] ] ] 1 ) ] ] ."
        )
    };
    assert_eq!(check(&count(":code"), DATA), Vec::<String>::new());
    assert_eq!(check(&count(":none"), DATA), ["a de", "b ee"]);
    // No statement has the value as its subject, and the path can be empty.
    let shapes = ":S sh:targetNode :a ; sh:property [ sh:path :iban ; sh:expression [
        sparql:equals ( [ shnex:count [ shnex:pathValues [ sh:zeroOrMorePath :next ] ;
            shnex:focusNode [ shnex:var \"value\" ] ] ] 1 ) ] ] .";
    assert_eq!(check(shapes, DATA), Vec::<String>::new());
}
#[test]
fn a_query_can_be_the_expression() {
    cases(&[
        (
            "sh:property [ sh:path :p ; sh:expression [ sh:sparqlExpr \"$value < 5\" ] ]",
            &["a 5", "b 7"],
        ),
        (
            "sh:property [ sh:path :p ; sh:expression [ sh:sparqlExpr
                \"EXISTS { $this <http://e.org/p> ?o FILTER (?o > $value) }\" ] ]",
            &["a 5", "b 7"],
        ),
        // Each solution is a node of the list, so two of them are too many.
        (
            "sh:expression [ sh:select \"SELECT (true AS ?r) { $this <http://e.org/p> ?o }\" ]",
            &["a a", "c c", "d d"],
        ),
        // An error gives no node.
        (
            "sh:property [ sh:path :p ; sh:expression [ sh:sparqlExpr \"1 / 0 = $value\" ] ]",
            &["a 1", "a 5", "b 7"],
        ),
    ]);
}
#[test]
fn it_works_in_nested_shapes() {
    let ok = "sh:expression [ shnex:pathValues :ok ]";
    cases(&[
        (&format!("sh:not [ {ok} ]"), &["a a", "c c", "d d"]),
        (&format!("sh:node [ {ok} ]"), &["b b"]),
        (
            &format!("sh:or ( [ {ok} ] [ sh:path :p ; sh:minCount 1 ] )"),
            &[],
        ),
    ]);
}
#[test]
fn values_that_a_shape_calculates_are_checked() {
    let shapes = ":S sh:targetNode :a ; sh:property [ sh:path :len ; sh:values ( 3 9 ) ;
        sh:expression [ sparql:less-than ( [ shnex:var \"value\" ] 5 ) ] ] .";
    assert_eq!(check(shapes, DATA), ["a 9"]);
}
#[test]
fn a_statement_about_it_counts() {
    let shapes = |about: &str| format!(":S {ALL} ; sh:expression false {{| {about} |}} .");
    let args = "check data.ttl --shapes shapes.ttl";
    let output = run(
        &shapes("sh:message \"No {?value}\" ; sh:severity sh:Warning"),
        DATA,
        args,
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text.matches("\"No {?value}\"").count(), 4, "{text}");
    assert_eq!(text.matches("ExpressionConstraintComponent>").count(), 4);
    assert_eq!(text.matches("shacl#sourceConstraint> \"false\"").count(), 4);
    assert_eq!(
        check(&shapes("sh:deactivated true"), DATA),
        Vec::<String>::new()
    );
    let some = "sh:deactivated [ shnex:exists [ shnex:pathValues :p ] ]";
    assert_eq!(check(&shapes(some), DATA), ["c c", "d d"]);
}
#[test]
fn a_failure_leaves_no_report() {
    // `:a` has two values, so the function fails.
    let shapes = ":S sh:targetNode :a ; sh:expression [
        sparql:less-than ( [ shnex:pathValues :p ] 5 ) ] .";
    let output = run(shapes, DATA, "check data.ttl --shapes shapes.ttl");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(
        errors.contains("sh:expression") && errors.contains("/a>"),
        "{errors}"
    );
}
/// Only a constraint has a value node.
#[test]
fn other_expressions_have_no_value_node() {
    let shapes = ":S sh:targetNode :a ; sh:property :P . :P sh:path :len ;
        sh:values [ shnex:var \"value\" ] ; sh:maxCount 0 .";
    // This is only the note that the variable gives nothing.
    assert_eq!(check(shapes, DATA), ["P http://www.w3.org/ns/shacl#values"]);
}
/// It gives nothing, as SHACL says, but is more likely to be a mistake.
#[test]
fn a_variable_without_a_value_is_mentioned() {
    let text = |expression: &str| {
        let shapes = format!(
            ":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:expression {expression} ] ."
        );
        let output = run(&shapes, DATA, "check data.ttl --shapes shapes.ttl");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let note = "no variable has this name here";
    assert!(text("[ shnex:exists [ shnex:var \"valeu\" ] ]").contains(note));
    let known = "[ shnex:concat ( [ shnex:var \"value\" ] [ shnex:var \"focusNode\" ] ) ]";
    assert!(!text(known).contains(note));
}
