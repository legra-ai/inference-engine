//! Functions that a shapes graph makes of node expressions, with `sh:bodyExpression`.
#![cfg(feature = "cli")]
mod checked;
use checked::{PREFIXES, run};
use std::fmt::Write;

const LIST: &str = "a sh:ListParameterExpressionFunction ; sh:bodyExpression";
const NAMED: &str = "a sh:NamedParameterExpressionFunction ; sh:bodyExpression";
const CHECK: &str = "check data.ttl --shapes shapes.ttl";

/// The results without the notes, which have a term of the standard as their value.
fn check(shapes: &str, data: &str) -> Vec<String> {
    let mut found = checked::check(shapes, data);
    found.retain(|line| !line.contains("http://www.w3.org/"));
    found
}
/// The values that a rule gives the property `:r`, each after its node.
fn inferred(functions: &str, expression: &str, data: &str) -> Vec<String> {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
    let output = run(&shapes, data, args);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && !errors.contains("no SHACL rule"),
        "{errors}"
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let values = text
        .lines()
        .filter_map(|line| line.split_once(" <http://e.org/r> "));
    let mut values: Vec<_> = values
        .map(|(node, value)| {
            let node = node
                .trim_start_matches("<http://e.org/")
                .trim_end_matches('>');
            format!("{node} {}", value.split('"').nth(1).unwrap())
        })
        .collect();
    values.sort();
    values
}
/// A property `:r` that has to have one of these values, so that the results say which it has.
fn valued(functions: &str, expression: &str) -> String {
    format!(
        "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :r ; sh:values {expression} ; sh:in () ] ."
    )
}
/// The calculated values, each after its node.
fn values(functions: &str, expression: &str, data: &str) -> Vec<String> {
    check(&valued(functions, expression), data)
}
/// What the command says when it cannot check the data.
fn failure(shapes: &str, data: &str) -> String {
    let output = run(shapes, data, CHECK);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_ne!(output.status.code(), Some(0), "{errors}");
    assert_ne!(output.status.code(), Some(1), "{errors}");
    errors
}
/// All that a report says about shapes that can be used.
fn report(shapes: &str, data: &str) -> String {
    let output = run(shapes, data, CHECK);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(matches!(output.status.code(), Some(0 | 1)), "{errors}");
    format!("{}{errors}", String::from_utf8(output.stdout).unwrap())
}
fn parameter(function: &str, path: &str) -> String {
    format!(":{function} sh:parameter [ sh:path :{path} ; sh:keyParameter true ] . ")
}

const PEOPLE: &str = ":a a :T ; :first \"Ada\" ; :last \"King\" ; :p 1 , 2 ; :knows :b .
    :b a :T ; :first \"Bob\" . ";

#[test]
fn a_list_function_is_its_body_with_the_arguments() {
    let spaced = format!(
        ":spaced {LIST} [ sparql:concat ( [ shnex:arg 0 ] \" \" [ shnex:arg 1 ] ) ] ;
        sh:parameter [ a sh:Parameter ; sh:path shnex:arg0 ; sh:datatype xsd:string ] . "
    );
    let call = "[ :spaced ( [ shnex:pathValues :first ] [ shnex:pathValues :last ] ) ]";
    // `:b` has no last name, and so no result.
    assert_eq!(values(&spaced, call, PEOPLE), ["a Ada King"]);
    let constants = "[ :spaced ( \"x\" \"y\" ) ]";
    assert_eq!(values(&spaced, constants, PEOPLE), ["a x y", "b x y"]);
}
#[test]
fn one_node_is_one_argument_and_an_empty_list_is_none() {
    let upper = format!(":upper {LIST} [ sparql:ucase ( [ shnex:arg 0 ] ) ] . ");
    let one = "[ :upper [ shnex:pathValues :first ] ]";
    assert_eq!(values(&upper, one, PEOPLE), ["a ADA", "b BOB"]);
    let fixed = format!(":fixed {LIST} \"x\" . ");
    assert_eq!(values(&fixed, "[ :fixed () ]", PEOPLE), ["a x", "b x"]);
    // An argument that is not there gives nothing.
    assert!(values(&upper, "[ :upper () ]", PEOPLE).is_empty());
}
#[test]
fn an_argument_counts_if_the_body_leaves_it_out() {
    let fixed = format!(":fixed {LIST} \"x\" . ");
    let call = "[ :fixed ( [ shnex:pathValues :last ] ) ]";
    assert_eq!(values(&fixed, call, PEOPLE), ["a x"]);
    let several = valued(&fixed, "[ :fixed ( [ shnex:pathValues :p ] ) ]");
    let errors = failure(&several, PEOPLE);
    assert!(errors.contains("http://e.org/fixed"), "{errors}");
    assert!(errors.contains("several"), "{errors}");
    // So does one of the others that has none.
    let both = "[ :fixed ( [ shnex:pathValues :none ] [ shnex:pathValues :p ] ) ]";
    assert!(failure(&valued(&fixed, both), PEOPLE).contains("several"));
    // The same node twice is not one node.
    let twice = "[ :fixed ( [ shnex:concat ( \"x\" [ shnex:concat ( \"x\" ) ] ) ] ) ]";
    assert!(failure(&valued(&fixed, twice), PEOPLE).contains("several"));
}
#[test]
fn an_argument_is_calculated_once() {
    let twice = format!(":twice {LIST} [ sparql:equals ( [ shnex:arg 0 ] [ shnex:arg 0 ] ) ] . ");
    let random = "[ :twice ( [ sparql:struuid () ] ) ]";
    assert_eq!(inferred(&twice, random, PEOPLE), ["a true", "b true"]);
    let own = "[ sparql:equals ( [ sparql:struuid () ] [ sparql:struuid () ] ) ]";
    assert_eq!(inferred("", own, PEOPLE), ["a false", "b false"]);
}
#[test]
fn each_call_makes_nodes_of_its_own() {
    let made = format!(":made {LIST} [ sparql:struuid () ] . ");
    let same = "[ sparql:equals ( [ :made () ] [ :made () ] ) ]";
    assert_eq!(inferred(&made, same, PEOPLE), ["a false", "b false"]);
    // Also inside a function that handles errors.
    let inside = format!(":made {LIST} [ sparql:coalesce ( [ sparql:struuid () ] ) ] . ");
    assert_eq!(inferred(&inside, same, PEOPLE), ["a false", "b false"]);
    // Two nodes with the same argument.
    let constant = inferred(&made, "[ :made ( 1 ) ]", PEOPLE);
    let ids: Vec<_> = constant.iter().map(|line| &line[2..]).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}
#[test]
fn a_list_function_has_one_result_at_most() {
    let all = format!(":all {LIST} [ shnex:pathValues :p ] . ");
    let errors = failure(&valued(&all, "[ :all () ]"), PEOPLE);
    assert!(errors.contains("http://e.org/all"), "{errors}");
    assert!(errors.contains("several"), "{errors}");
    let fixed = format!(":fixed {LIST} ( \"x\" \"x\" ) . ");
    assert!(failure(&valued(&fixed, "[ :fixed () ]"), PEOPLE).contains("several"));
    // Not in a branch that is not taken.
    let safe = "[ shnex:if [ shnex:exists [ shnex:pathValues :none ] ] ;
        shnex:then [ :all () ] ; shnex:else \"y\" ]";
    assert_eq!(values(&all, safe, PEOPLE), ["a y", "b y"]);
}
#[test]
fn a_body_can_go_on_from_an_argument() {
    let name =
        format!(":name {LIST} [ shnex:pathValues :first ; shnex:focusNode [ shnex:arg 0 ] ] . ");
    let call = "[ :name ( [ shnex:pathValues :knows ] ) ]";
    assert_eq!(values(&name, call, PEOPLE), ["a Bob"]);
    assert_eq!(
        values(&name, "[ :name ( :a ) ]", PEOPLE),
        ["a Ada", "b Ada"]
    );
    // The start is a new term, and the body has it twice.
    let both = format!(
        ":both {LIST} [ sparql:concat ( [ sparql:str ( [ shnex:arg 0 ] ) ] \" \"
            [ shnex:pathValues :first ; shnex:focusNode [ shnex:arg 0 ] ] ) ] . "
    );
    let made = "[ :both ( [ sparql:iri ( \"http://e.org/b\" ) ] ) ]";
    let expected = ["a b Bob", "b b Bob"];
    assert_eq!(values(&both, made, PEOPLE), expected);
}
/// The node between two paths is in use elsewhere, too.
#[test]
fn a_path_in_the_body_does_not_swallow_the_argument() {
    let data = ":a a :T ; :up :b . :b :over :c . ";
    let far = format!(
        ":far {LIST} [ sparql:concat (
            [ sparql:str ( [ shnex:arg 0 ] ) ] \" \" [ sparql:str (
            [ shnex:pathValues [ sh:oneOrMorePath :over ] ; shnex:focusNode [ shnex:arg 0 ] ]
        ) ] ) ] . "
    );
    let call = "[ :far ( [ shnex:pathValues [ sh:oneOrMorePath :up ] ] ) ]";
    assert_eq!(values(&far, call, data), ["a b c"]);
    // A path of no steps leads from any argument to itself.
    let here = format!(
        ":here {LIST} [ shnex:exists [ shnex:pathValues [ sh:zeroOrMorePath :over ] ;
            shnex:focusNode [ shnex:arg 0 ] ] ] . "
    );
    let new = "[ :here ( [ sparql:iri ( \"http://e.org/nowhere\" ) ] ) ]";
    assert_eq!(values(&here, new, data), ["a true"]);
}
#[test]
fn a_body_can_count_and_decide() {
    let data = ":a a :T ; :class :C . :b a :T ; :class :D . :x a :C . :y a :C . ";
    let known = ":C a rdfs:Class . ";
    let count = format!(
        ":count {LIST} [ shnex:count [ shnex:pathValues [ sh:inversePath rdf:type ] ;
            shnex:focusNode [ shnex:arg 0 ] ] ] . "
    );
    let call = "[ :count ( [ shnex:pathValues :class ] ) ]";
    assert_eq!(values(&count, call, data), ["a 2", "b 0"]);
    assert_eq!(values(&count, "[ :count ( :C ) ]", data), ["a 2", "b 2"]);
    let instances =
        format!("{known} :all {LIST} [ shnex:count [ shnex:instancesOf [ shnex:arg 0 ] ] ] . ");
    assert_eq!(values(&instances, "[ :all ( :C ) ]", data), ["a 2", "b 2"]);
    let choose = format!(
        ":choose {LIST} [ shnex:if [ shnex:arg 0 ] ; shnex:then \"yes\" ; shnex:else \"no\" ] . "
    );
    let isc = "[ :choose ( [ sparql:equals ( [ shnex:pathValues :class ] :C ) ] ) ]";
    assert_eq!(values(&choose, isc, data), ["a yes", "b no"]);
    assert_eq!(
        values(&choose, "[ :choose ( true ) ]", data),
        ["a yes", "b yes"]
    );
    // The result of a function can be a condition.
    let is = format!(":is {LIST} [ sparql:equals ( [ shnex:arg 0 ] :C ) ] . ");
    let by = "[ shnex:if [ :is ( [ shnex:pathValues :class ] ) ] ;
        shnex:then \"yes\" ; shnex:else \"no\" ]";
    assert_eq!(values(&is, by, data), ["a yes", "b no"]);
}
#[test]
fn a_named_function_gets_expressions() {
    let data = ":a a :T ; :p 1 , 2 ; :q 3 . :b a :T . ";
    let size = format!(
        ":Size {NAMED} [ shnex:count [ shnex:arg :size ] ] . {}",
        parameter("Size", "size")
    );
    let call = "[ :size [ shnex:pathValues :p ] ]";
    assert_eq!(values(&size, call, data), ["a 2", "b 0"]);
    // Another parameter is optional, and gives nothing if it is missing.
    let both = format!(
        ":Both {NAMED} [ shnex:concat ( [ shnex:arg :one ] [ shnex:arg :other ] ) ] ;
            sh:parameter [ sh:path :other ] . {}",
        parameter("Both", "one")
    );
    let call = "[ :one [ shnex:pathValues :p ] ; :other [ shnex:pathValues :q ] ]";
    assert_eq!(values(&both, call, data), ["a 1", "a 2", "a 3"]);
    let call = "[ :one ( 5 6 ) ]";
    assert_eq!(values(&both, call, data), ["a 5", "a 6", "b 5", "b 6"]);
}
#[test]
fn variables_of_the_caller_end_at_a_named_function() {
    let same = format!(
        ":Is {NAMED} [ shnex:exists [ shnex:arg :is ] ] . {}",
        parameter("Is", "is")
    );
    let by_name =
        format!("{same} :S sh:targetNode 1 ; sh:expression [ :is [ shnex:var \"value\" ] ] .");
    assert_eq!(check(&by_name, ""), ["1 1"]);
    let text = report(&by_name, "");
    assert!(
        text.contains("value") && text.contains("gives nothing"),
        "{text}"
    );
    // A list function has the value, but its body does not have the variable.
    let is_one = format!(":isOne {LIST} [ sparql:equals ( [ shnex:arg 0 ] 1 ) ] . ");
    let shape = ":S sh:targetNode 1 , 2 ; sh:expression [ :isOne ( [ shnex:var \"value\" ] ) ] .";
    assert_eq!(check(&format!("{is_one}{shape}"), ""), ["2 2"]);
    let own = format!(":own {LIST} [ shnex:exists [ shnex:var \"value\" ] ] . ");
    let shape = ":S sh:targetNode 1 ; sh:expression [ :own () ] .";
    assert_eq!(check(&format!("{own}{shape}"), ""), ["1 1"]);
    // The focus node is that of the caller.
    let focus = format!(":first {LIST} [ shnex:pathValues :first ] . ");
    let call = "[ sparql:ucase ( [ :first () ] ) ]";
    // `:first` is a property here, and also a function.
    assert_eq!(values(&focus, call, PEOPLE), ["a ADA", "b BOB"]);
}
#[test]
fn functions_can_call_others() {
    let list = format!(
        ":inc {LIST} [ sparql:plus ( [ shnex:arg 0 ] 1 ) ] .
        :inc2 {LIST} [ :inc ( [ :inc ( [ shnex:arg 0 ] ) ] ) ] . "
    );
    let data = ":a a :T ; :p 1 . ";
    let call = "[ :inc2 ( [ :inc ( [ shnex:pathValues :p ] ) ] ) ]";
    assert_eq!(values(&list, call, data), ["a 4"]);
    let named = format!(
        "{list} :Next {NAMED} [ :inc ( [ shnex:arg :next ] ) ] . {}",
        parameter("Next", "next")
    );
    let call = "[ :next [ :next [ shnex:pathValues :p ] ] ]";
    assert_eq!(values(&named, call, data), ["a 3"]);
    // An argument of a list function is no expression, and a named one does not see it.
    let lost = format!("{named} :lost {LIST} [ :next [ shnex:arg 0 ] ] . ");
    let shapes = valued(&lost, "[ :lost ( 1 ) ]");
    assert!(check(&shapes, data).is_empty());
    assert!(report(&shapes, data).contains("gives nothing"));
}
#[test]
fn a_function_that_leads_back_to_itself_is_refused() {
    let circle = format!(
        ":one {LIST} [ :two ( [ shnex:arg 0 ] ) ] .
        :two {LIST} [ :Three ( [ shnex:arg 0 ] ) ] .
        :Three {LIST} [ :one ( [ shnex:arg 0 ] ) ] . "
    );
    let errors = failure(&valued(&circle, "[ :two ( 1 ) ]"), PEOPLE);
    for name in ["one", "two", "Three"] {
        assert!(
            errors.contains(&format!("<http://e.org/{name}>")),
            "{errors}"
        );
    }
    let named = format!(
        ":Loop {NAMED} [ :loop [ shnex:arg :loop ] ] . {}",
        parameter("Loop", "loop")
    );
    let errors = failure(&valued(&named, "[ :loop 1 ]"), PEOPLE);
    assert!(errors.contains("http://e.org/Loop"), "{errors}");
    // Nothing calls it, so it only gives a note.
    let text = report(&valued(&circle, "1"), PEOPLE);
    assert!(text.contains("http://e.org/one"), "{text}");
}
/// A long chain is an error and never a full stack, in either order of the declarations.
#[test]
fn chains_have_an_end() {
    let chain = |length: usize, is_turned: bool| {
        let mut all: Vec<_> = (0..length)
            .map(|n| format!(":f{n} {LIST} [ :f{} ( [ shnex:arg 0 ] ) ] . ", n + 1))
            .collect();
        all.push(format!(":f{length} {LIST} [ shnex:arg 0 ] . "));
        if is_turned {
            all.reverse();
        }
        valued(&all.concat(), "[ :f0 ( 7 ) ]")
    };
    for is_turned in [false, true] {
        assert_eq!(check(&chain(20, is_turned), PEOPLE), ["a 7", "b 7"]);
        let errors = failure(&chain(3000, is_turned), PEOPLE);
        assert!(errors.contains("nested deeper"), "{errors}");
    }
    // Each one calls the next one twice, so there are 2 to the power of 40 calls.
    for (kind, call) in [(LIST, "[ :g0 ( 1 ) ]"), (NAMED, "[ :k0 1 ]")] {
        let mut all = String::new();
        for n in 0..40 {
            let next = n + 1;
            let body = match kind {
                LIST => format!("[ :g{next} ( [ :g{next} ( [ shnex:arg 0 ] ) ] ) ]"),
                _ => format!("[ :k{next} [ :k{next} 5 ] ]"),
            };
            write!(
                all,
                ":g{n} {kind} {body} . {}",
                parameter(&format!("g{n}"), &format!("k{n}"))
            )
            .unwrap();
        }
        let last = parameter("g40", "k40");
        write!(all, ":g40 {kind} 1 . {last}").unwrap();
        let errors = failure(&valued(&all, call), PEOPLE);
        assert!(errors.contains("larger"), "{errors}");
    }
}
#[test]
fn a_function_has_to_be_well_formed_if_something_calls_it() {
    let key = "sh:parameter [ sh:path :k ; sh:keyParameter true ]";
    let cases = [
        (format!(":f {LIST} 1 , 2 ."), "[ :f () ]", "only one value"),
        (
            format!(":f {LIST} [ shnex:arg \"0\" ] ."),
            "[ :f () ]",
            "xsd:integer",
        ),
        (
            format!(":f {LIST} 1 ; sh:parameter [ sh:name \"x\" ] ."),
            "[ :f () ]",
            "path",
        ),
        (
            format!(":f {LIST} 1 ; sh:parameter [ sh:path ( :a :b ) ] ."),
            "[ :f () ]",
            "IRI",
        ),
        (
            format!(":f {NAMED} 1 ; {key} , [ sh:path :o ; sh:optional 5 ] ."),
            "[ :k 1 ]",
            "boolean",
        ),
        (
            format!(":f {NAMED} 1 ; {key} , [ sh:path :o ; sh:optional true , false ] ."),
            "[ :k 1 ]",
            "only one value",
        ),
        (
            format!(":f {NAMED} 1 ; {key} ."),
            "[ :k 1 , 2 ]",
            "only one value",
        ),
        (
            format!(":f {NAMED} 1 ; {key} ."),
            "[ :k 1 ; shnex:then 2 ]",
            "no part",
        ),
        (
            format!(":f {LIST} 1 ."),
            "[ :f () ; shnex:then 2 ]",
            "no part",
        ),
        (
            format!(":f {LIST} [ sh:select \"SELECT ?x {{ }}\" ] ."),
            "[ :f () ]",
            "not supported",
        ),
    ];
    for (function, call, expected) in cases {
        let errors = failure(&valued(&function, call), PEOPLE);
        assert!(errors.contains(expected), "{function} {call}: {errors}");
        if expected == "not supported" {
            assert!(errors.contains("function <http://e.org/f>"), "{errors}");
        }
    }
    // Nothing calls these.
    for function in [
        format!(":f {LIST} [ sh:select \"SELECT ?x {{ }}\" ] ."),
        format!(":f {LIST} 1 , 2 ."),
        format!(":f {NAMED} 1 ; sh:parameter [ sh:path :k ] ."),
        ":f sh:bodyExpression 1 .".to_owned(),
        "shnex:count a sh:NamedParameterExpressionFunction ; sh:bodyExpression 1 .".to_owned(),
        format!("sparql:abs {LIST} 1 ."),
    ] {
        let text = report(&valued(&function, "\"x\""), PEOPLE);
        assert!(
            text.contains("sh:bodyExpression") || text.contains("shacl#bodyExpression"),
            "{text}"
        );
        assert!(text.contains("function"), "{text}");
    }
    // The vocabularies declare functions without a body. That is documentation.
    let text = report(
        &valued(":doc a sh:ListParameterExpressionFunction .", "\"x\""),
        PEOPLE,
    );
    assert!(!text.contains("http://e.org/doc"), "{text}");
}
#[test]
fn functions_of_the_standard_keep_their_meaning() {
    let own = format!("sparql:ucase {LIST} \"other\" . ");
    let call = "[ sparql:ucase ( [ shnex:pathValues :first ] ) ]";
    assert_eq!(values(&own, call, PEOPLE), ["a ADA", "b BOB"]);
    let key = format!(
        ":F {NAMED} 1 ; sh:parameter [ sh:path shnex:count ; sh:keyParameter true ] ,
        [ sh:path :k ; sh:keyParameter true ] . "
    );
    let errors = failure(&valued(&key, "[ :k 1 ]"), PEOPLE);
    assert!(errors.contains("http://e.org/F"), "{errors}");
}
#[test]
fn two_functions_cannot_have_the_same_key() {
    let one = format!(":F {NAMED} 1 . {}", parameter("F", "k"));
    let other = format!(":G {NAMED} 2 . {}", parameter("G", "k"));
    let first = failure(&valued(&format!("{one}{other}"), "[ :k 1 ]"), PEOPLE);
    for name in ["F", "G", "k"] {
        assert!(first.contains(&format!("<http://e.org/{name}>")), "{first}");
    }
    // Whichever comes first.
    let turned = failure(&valued(&format!("{other}{one}"), "[ :k 1 ]"), PEOPLE);
    assert_eq!(first, turned);
}
#[test]
fn rules_can_call_functions() {
    let area = format!(
        ":area {LIST} [ sparql:multiply ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] .
        :S sh:targetClass :T ; sh:rule [ a sh:TripleRule ; sh:predicate :size ;
            sh:object [ :area ( [ shnex:pathValues :w ] [ shnex:pathValues :h ] ) ] ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
    let output = run(&area, ":a a :T ; :w 3 ; :h 4 . :b a :T ; :w 3 .", args);
    let text = String::from_utf8(output.stdout).unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        text.contains("<http://e.org/a> <http://e.org/size> \"12\""),
        "{text}{errors}"
    );
    assert_eq!(text.matches("/size>").count(), 1, "{text}");
    let output = run(&area, ":a a :T ; :w 3 , 5 ; :h 4 .", args);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && errors.contains("http://e.org/area"),
        "{errors}"
    );
    // One that makes nodes.
    let made = format!(
        ":made {LIST} [ sparql:bnode () ] .
        :S sh:targetClass :T ; sh:rule [ a sh:TripleRule ; sh:predicate :part ;
            sh:object [ :made () ] ] ."
    );
    let output = run(&made, ":a a :T . :b a :T .", args);
    let text = String::from_utf8(output.stdout).unwrap();
    let nodes: std::collections::BTreeSet<_> = text
        .lines()
        .filter(|line| line.contains("/part>"))
        .filter_map(|line| line.split(' ').nth(2))
        .collect();
    assert_eq!(nodes.len(), 2, "{text}");
}
/// A call gives the same as its body with the arguments written out.
#[test]
fn a_call_is_the_same_as_the_expression_written_out() {
    let mut data = String::new();
    let mut state = 7_u64;
    let mut next = |below: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % below
    };
    for node in 0..300 {
        write!(data, ":n{node} a :T . ").unwrap();
        for property in ["p", "q"] {
            if next(3) > 0 {
                write!(data, ":n{node} :{property} {} . ", next(9)).unwrap();
            }
        }
        write!(data, ":n{node} :to :n{} . ", next(300)).unwrap();
    }
    let functions = format!(
        ":f {LIST} [ shnex:if [ sparql:less-than ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] ;
            shnex:then [ sparql:plus ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] ;
            shnex:else [ sparql:multiply ( [ shnex:arg 1 ] [ shnex:arg 1 ] ) ] ] .
        :far {LIST} [ shnex:pathValues :p ; shnex:focusNode [ shnex:arg 0 ] ] . "
    );
    let [p, q] = ["p", "q"].map(|name| format!("[ shnex:pathValues :{name} ]"));
    let written = format!(
        "[ shnex:if [ shnex:exists {p} ] ; shnex:then [ shnex:if [ shnex:exists {q} ] ;
            shnex:then [ shnex:if [ sparql:less-than ( {p} {q} ) ] ;
                shnex:then [ sparql:plus ( {p} {q} ) ] ;
                shnex:else [ sparql:multiply ( {q} {q} ) ] ] ] ]"
    );
    let called = values(&functions, &format!("[ :f ( {p} {q} ) ]"), &data);
    assert!(called.len() > 80, "{}", called.len());
    assert_eq!(called, values("", &written, &data));
    let called = values(&functions, "[ :far ( [ shnex:pathValues :to ] ) ]", &data);
    assert!(called.len() > 100, "{}", called.len());
    assert_eq!(called, values("", "[ shnex:pathValues ( :to :p ) ]", &data));
}
/// The property of a call can also be one of the data.
#[test]
fn data_with_the_property_of_a_function_is_no_call() {
    let upper = format!(":first {LIST} [ sparql:ucase ( [ shnex:arg 0 ] ) ] . ");
    let shapes = valued(&upper, "[ :first ( [ shnex:pathValues :first ] ) ]");
    let mut data = PEOPLE.to_owned();
    for node in 0..2_000 {
        write!(data, "[] :first \"{node}\" . [ :first [] ] :to :a . ").unwrap();
    }
    assert_eq!(check(&shapes, &data), ["a ADA", "b BOB"]);
}
#[test]
fn shapes_and_functions_can_be_in_named_graphs() {
    let folder = tempfile::tempdir().unwrap();
    let functions = format!(
        ":inc {LIST} [ sparql:plus ( [ shnex:arg 0 ] 1 ) ] .
        :Next {NAMED} [ :inc ( [ shnex:arg :next ] ) ] . {}",
        parameter("Next", "next")
    );
    let shape = valued(
        "",
        "[ :next [ :inc ( [ :next [ shnex:pathValues :p ] ] ) ] ]",
    );
    let text =
        format!("{PREFIXES} :a a :T ; :p 1 . :functions {{ {functions} }} :shapes {{ {shape} }}");
    std::fs::write(folder.path().join("all.trig"), text).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder.path())
        .args(["check", "all.trig"])
        .output()
        .unwrap();
    assert_eq!(checked::results(&output), ["a 4"]);
}
/// Without an expression nothing can call a function, and nobody has to hear about it.
#[test]
fn functions_that_nothing_can_call_give_no_note() {
    let broken = format!(":f {LIST} 1 , 2 ; sh:parameter [ sh:path :x ] . ");
    let shape = ":S sh:targetClass :T ; sh:nodeKind sh:IRI . ";
    let text = report(&format!("{broken}{shape}"), PEOPLE);
    assert!(!text.contains("bodyExpression"), "{text}");
    // A shape with a body is likely to be a mistake, and is told once.
    for shape in [
        ":S sh:targetClass :T ; sh:nodeKind sh:IRI ; sh:bodyExpression 1 .",
        ":S sh:targetClass :T ; sh:property [ sh:path :r ; sh:values 1 ] ; sh:bodyExpression 1 .",
    ] {
        let output = run(shape, PEOPLE, CHECK);
        let text = String::from_utf8(output.stdout).unwrap();
        let notes = text
            .matches("bodyExpression> has no effect for shape")
            .count();
        assert_eq!(notes, 1, "{text}");
    }
}
/// The nodes of one call have its argument in common, and each has a negation of its own.
#[test]
fn a_call_with_several_nodes_can_be_negated() {
    let data = ":a a :T ; :p 1 ; :n 5 . :b a :T ; :n 6 . ";
    let both = format!(
        ":f {LIST} [ shnex:if [ shnex:exists [ shnex:pathValues :none ] ] ; shnex:then 0 ;
            shnex:else [ shnex:distinct [ shnex:concat ( [ shnex:arg 0 ] [ shnex:arg 0 ] ) ] ] ] .
        :g {LIST} [ shnex:pathValues [ sh:alternativePath ( :x :y ) ] ;
            shnex:focusNode [ shnex:arg 0 ] ] .
        :same {LIST} [ shnex:arg 0 ] . "
    );
    let linked = format!("{data} :a :to :c . :b :to :d . :c :x 1 . ");
    let condition =
        |call: &str| format!("[ shnex:if {call} ; shnex:then \"yes\" ; shnex:else \"no\" ]");
    for call in [
        "[ :g ( [ shnex:pathValues :to ] ) ]",
        "[ :same ( [ :g ( [ shnex:pathValues :to ] ) ] ) ]",
        "[ :g ( [ :same ( [ shnex:pathValues :to ] ) ] ) ]",
    ] {
        let exists = condition(&format!("[ shnex:exists {call} ]"));
        assert_eq!(
            inferred(&both, &exists, &linked),
            ["a yes", "b no"],
            "{call}"
        );
        let less = condition(&format!("[ sparql:less-than ( {call} 2 ) ]"));
        assert_eq!(inferred(&both, &less, &linked), ["a yes", "b no"], "{call}");
        assert_eq!(values(&both, &exists, &linked), ["a yes", "b no"], "{call}");
    }
    // Without a function of the shapes graph, an argument can be in several choices, too.
    let ways = "[ shnex:pathValues [ sh:alternativePath ( :p :none ) ] ]";
    let less = condition(&format!(
        "[ sparql:less-than ( {ways} [ shnex:pathValues [ sh:alternativePath ( :n :none ) ] ] ) ]"
    ));
    assert_eq!(inferred("", &less, data), ["a yes", "b no"]);
}
#[test]
fn a_default_value_can_wait_for_a_call_with_several_nodes() {
    let functions = format!(
        ":g {LIST} [ shnex:pathValues [ sh:alternativePath ( :x :y ) ] ;
            shnex:focusNode [ shnex:arg 0 ] ] . "
    );
    let data = ":a a :T ; :to :c . :c :y \"own\" . :b a :T . ";
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:property [ sh:path :r ;
            sh:values [ :g ( [ shnex:pathValues :to ] ) ] ; sh:defaultValue \"none\" ] ;
            sh:rule [ a sh:SPARQLRule ; sh:expectedPredicate :r ; sh:construct
                \"CONSTRUCT {{ $this <http://e.org/copy> ?r }} WHERE {{ $this <http://e.org/r> ?r }}\" ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
    let output = run(&shapes, data, args);
    let text = String::from_utf8(output.stdout).unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    assert!(
        text.contains("e.org/a> <http://e.org/copy> \"own\""),
        "{text}{errors}"
    );
    assert!(
        text.contains("e.org/b> <http://e.org/copy> \"none\""),
        "{text}"
    );
    assert_eq!(text.matches("e.org/copy>").count(), 2, "{text}");
}
/// Such a rule can be one that never ends, as if the expression of the function stood in it.
#[test]
fn a_function_that_makes_terms_can_keep_a_rule_going() {
    for (body, is_told) in [
        ("[ sparql:multiply ( [ shnex:arg 0 ] 2 ) ]", true),
        ("[ shnex:arg 0 ]", false),
    ] {
        let shapes = format!(
            ":next {LIST} {body} . :S sh:targetClass :T ; sh:rule [ a sh:TripleRule ;
                sh:predicate :r ; sh:object [ :next ( [ shnex:pathValues :r ] ) ] ] ."
        );
        let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
        let output = run(&shapes, ":a a :T ; :r 1 .", args);
        let errors = String::from_utf8(output.stderr).unwrap();
        // With a second value the function has two nodes for one argument, which ends the run.
        assert_eq!(output.status.success(), !is_told, "{errors}");
        assert_eq!(errors.contains("the run may not end"), is_told, "{errors}");
    }
}
#[test]
fn the_parts_of_a_count_can_be_in_one_rule_with_its_absence() {
    let number = format!(
        ":number {LIST} [ sparql:plus ( [ shnex:arg 0 ]
            [ shnex:count [ shnex:pathValues :q ] ] ) ] . "
    );
    let expression = "[ :number ( [ :number ( [ :number ( 1 ) ] ) ] ) ]";
    let data = ":a a :T ; :q 5 , 6 . :b a :T .";
    assert_eq!(inferred(&number, expression, data), ["a 7", "b 1"]);
    // The same call twice.
    let twice = "[ sparql:plus ( [ :number ( 1 ) ] [ :number ( 1 ) ] ) ]";
    assert_eq!(inferred(&number, twice, data), ["a 6", "b 2"]);
}
/// A call of `:same` around another one, and so on.
fn nested(depth: usize, argument: &str) -> String {
    let (start, end) = ("[ :same ( ".repeat(depth), " ) ]".repeat(depth));
    format!("{start}{argument}{end}")
}
/// The data decides which branch is used, and both give the argument.
fn same() -> String {
    let argument = "[ shnex:arg 0 ]";
    format!(
        ":same {LIST} [ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
            shnex:then {argument} ; shnex:else {argument} ] ."
    )
}
#[test]
fn calls_in_calls_do_not_multiply_the_rules() {
    let data = ":a a :T ; :q \"x\" ; :p 1 , 2 . :b a :T ; :q \"y\" . :c a :T .";
    let expression = nested(30, "[ shnex:pathValues :q ]");
    let expected = ["a x", "b y"];
    assert_eq!(inferred(&same(), &expression, data), expected);
    // Twice in one rule, and in a branch.
    let both = format!("[ sparql:concat ( {expression} {expression} ) ]");
    assert_eq!(inferred(&same(), &both, data), ["a xx", "b yy"]);
    let branch = format!(
        "[ shnex:if [ shnex:exists [ shnex:pathValues :q ] ] ;
            shnex:then {expression} ; shnex:else \"other\" ]"
    );
    assert_eq!(inferred(&same(), &branch, data), ["a x", "b y", "c other"]);
    let values: Vec<_> = values(&same(), &both, data);
    assert_eq!(values.len(), 2, "{values:?}");
}
#[test]
fn a_failure_deep_inside_calls_is_found() {
    let expression = nested(30, "[ shnex:pathValues :q ]");
    let shapes = format!(
        "{} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] .",
        same()
    );
    let output = run(
        &shapes,
        ":a a :T ; :q 1 . :b a :T ; :q 1 , 2 .",
        "data.ttl shapes.ttl --rules none --emit inferred --no-metadata",
    );
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let wanted = "<http://e.org/same> fails: an argument of a function has to be one node, \
                  and here are several, for <http://e.org/b> in the default graph";
    assert!(errors.contains(wanted), "{errors}");
}
/// The second use has a condition of its own, and fails for another node.
#[test]
fn a_failure_is_found_under_the_condition_of_each_use() {
    let name = format!(":name {LIST} [ sparql:str ( [ shnex:pathValues :q ] ) ] . ");
    let expression = "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
        shnex:then [ :name () ] ; shnex:else [ :name () ] ]";
    let good = ":a a :T ; :p 1 ; :q 5 . :b a :T ; :q 6 .";
    assert_eq!(inferred(&name, expression, good), ["a 5", "b 6"]);
    let shapes = format!(
        "{name} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
    for (data, node) in [
        (":a a :T ; :p 1 ; :q 5 , 6 . :b a :T ; :q 6 .", "a"),
        (":a a :T ; :p 1 ; :q 5 . :b a :T ; :q 6 , 7 .", "b"),
    ] {
        let output = run(&shapes, data, args);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(1), "{errors}");
        let wanted = format!("here are several, for <http://e.org/{node}> in the default graph");
        assert!(errors.contains(&wanted), "{errors}");
        let failed = failure(&valued(&name, expression), data);
        assert!(
            failed.contains(&format!("for <http://e.org/{node}>")),
            "{failed}"
        );
    }
}
#[test]
fn functions_with_the_same_arguments_have_results_of_their_own() {
    let functions = format!(
        ":name {LIST} [ sparql:str ( [ shnex:arg 0 ] ) ] .
         :size {LIST} [ sparql:strlen ( [ sparql:str ( [ shnex:arg 0 ] ) ] ) ] . "
    );
    let both = "[ sparql:concat ( [ :name ( 123 ) ] [ sparql:str ( [ :size ( 123 ) ] ) ] ) ]";
    let data = ":a a :T ; :q 5 . :b a :T ; :q 66 .";
    assert_eq!(inferred(&functions, both, data), ["a 1233", "b 1233"]);
    let nested = "[ :name ( [ :size ( [ shnex:pathValues :q ] ) ] ) ]";
    assert_eq!(inferred(&functions, nested, data), ["a 1", "b 2"]);
}
