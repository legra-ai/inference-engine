//! `shnex:sum`, `shnex:min` and `shnex:max` (SHACL 1.2 Node Expressions, 16 November 2026, 4.4.2 to
//! 4.4.4).
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};
use std::{collections::BTreeSet, process::Output};

/// `:a` has three numbers in two properties, of which one is in both. `:b` has one, and `:c` none.
const DATA: &str = ":a a :T ; :p 1 , 2.5 ; :q 2.5 , 4 ; :to :x , :y . :b a :T ; :q 7 ; :to :x .
    :c a :T . :x :n 10 . :y :n 10 , 20 . ";
const P: &str = "[ shnex:pathValues :p ]";
const Q: &str = "[ shnex:pathValues :q ]";

fn inferring(functions: &str, expression: &str, data: &str) -> Output {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata --output-format nt";
    run(&shapes, data, args)
}
fn checking(functions: &str, expression: &str) -> String {
    format!(
        "{functions} :S sh:targetClass :T ; sh:property
            [ sh:path :none ; sh:values {expression} ; sh:in () ] ."
    )
}
/// The values for each node, which a check and a triple rule both give.
fn values_of(functions: &str, expression: &str, data: &str) -> String {
    let checked = check(&checking(functions, expression), data);
    let facts = inferred(functions, expression, data);
    assert_eq!(facts, checked, "{expression}");
    facts.join(", ")
}
/// Those of a triple rule.
fn inferred(functions: &str, expression: &str, data: &str) -> Vec<String> {
    let output = inferring(functions, expression, data);
    let errors = String::from_utf8_lossy(&output.stderr);
    let is_good = output.status.success() && !errors.contains("no SHACL rule");
    assert!(is_good, "{expression}: {errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    let facts = facts.lines().map(|line| {
        let mut terms = line.trim_end_matches(" .").splitn(3, ' ');
        let node = terms.next().unwrap().replace("http://e.org/", "");
        let value = terms.nth(1).unwrap();
        let value = value.replace("http://e.org/", "");
        let value = value.split("^^").next().unwrap();
        format!(
            "{} {}",
            node.trim_matches(['<', '>']),
            value.trim_matches(['<', '>', '"'])
        )
    });
    let mut facts: Vec<_> = facts.collect();
    facts.sort();
    facts
}
fn values(expression: &str) -> String {
    values_of("", expression, DATA)
}
fn list(parts: &str) -> String {
    format!("[ shnex:concat ( {parts} ) ]")
}
/// Both runs end with an error that names the sum and the node.
fn fails(expression: &str, data: &str, node: &str) {
    let checked = run(
        &checking("", expression),
        data,
        "check data.ttl --shapes shapes.ttl",
    );
    assert_eq!(checked.status.code(), Some(2), "{expression}");
    for output in [checked, inferring("", expression, data)] {
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{expression}: {errors}");
        let expected = ["shacl-node-expr#sum>", "a sum can only have numbers", node];
        let has_all = expected.iter().all(|part| errors.contains(part));
        assert!(has_all, "{expression}: {errors}");
    }
}

/// "The sum of all nodes from N, which is 0 (an xsd:integer) if N is empty."
#[test]
fn a_sum_adds_the_whole_list() {
    assert_eq!(values(&format!("[ shnex:sum {P} ]")), "a 3.5, b 0, c 0");
    let both = list(&format!("{P} {Q}"));
    assert_eq!(values(&format!("[ shnex:sum {both} ]")), "a 10, b 7, c 0");
    let set = format!("[ shnex:distinct {both} ]");
    assert_eq!(values(&format!("[ shnex:sum {set} ]")), "a 7.5, b 7, c 0");
    assert_eq!(values("[ shnex:sum ( 1 1 1 ) ]"), "a 3, b 3, c 3");
    assert_eq!(
        values("[ shnex:sum ( 4 5.1 3 ) ]"),
        "a 12.1, b 12.1, c 12.1"
    );
    assert_eq!(values("[ shnex:sum [ shnex:concat () ] ]"), "a 0, b 0, c 0");
    let more = list(&format!("1 {Q} 1 {Q}"));
    assert_eq!(values(&format!("[ shnex:sum {more} ]")), "a 15, b 16, c 2");
}
/// "If N is empty, then the output nodes of the min expression are the empty list."
#[test]
fn the_smallest_and_the_largest_are_there_if_any_is() {
    let of = |function: &str, input: &str| values(&format!("[ shnex:{function} {input} ]"));
    assert_eq!(of("min", P), "a 1");
    assert_eq!(of("max", P), "a 2.5");
    let both = list(&format!("{P} {Q}"));
    assert_eq!(of("min", &both), "a 1, b 7");
    assert_eq!(of("max", &both), "a 4, b 7");
    assert_eq!(of("max", &list(&format!("{Q} 5"))), "a 5, b 7, c 5");
    assert_eq!(of("min", "( 3 1.5 2 )"), "a 1.5, b 1.5, c 1.5");
    assert_eq!(of("min", "( \"b\" \"a\" )"), "a a, b a, c a");
    let dates = "( \"2024-01-01\"^^xsd:date \"2023-12-31\"^^xsd:date )";
    assert_eq!(of("min", dates), "a 2023-12-31, b 2023-12-31, c 2023-12-31");
    assert_eq!(of("min", "[ shnex:concat () ]"), "");
    // This is no list, but the IRI `rdf:nil`.
    let nil = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
    assert_eq!(of("max", "()"), format!("a {nil}, b {nil}, c {nil}"));
    // An IRI is before a literal.
    assert_eq!(of("min", "( 1 :i )"), "a i, b i, c i");
    assert_eq!(of("max", "( 1 :i )"), "a 1, b 1, c 1");
    // Neither reads the focus node.
    assert_eq!(of("max", "[ shnex:instancesOf :T ]"), "a c, b c, c c");
    assert_eq!(of("max", "[ shnex:instancesOf :None ]"), "");
}
/// A path has each number once, whatever nodes have it.
#[test]
fn a_path_gives_a_number_once() {
    let far = "[ shnex:pathValues ( :to :n ) ]";
    assert_eq!(values(&format!("[ shnex:sum {far} ]")), "a 30, b 10, c 0");
}
#[test]
fn parts_can_be_calculated() {
    let sums = format!("[ shnex:sum {P} ] [ shnex:sum {Q} ]");
    assert_eq!(
        values(&format!("[ shnex:max {} ]", list(&sums))),
        "a 6.5, b 7, c 0"
    );
    let twice = format!(
        "[ shnex:sum {} ]",
        list(&format!("{P} [ shnex:count {Q} ]"))
    );
    assert_eq!(values(&twice), "a 5.5, b 1, c 0");
    let average = format!("[ sparql:divide ( [ shnex:sum {P} ] [ shnex:max ( 1 2 ) ] ) ]");
    assert_eq!(values(&average), "a 1.75, b 0, c 0");
}
#[test]
fn a_condition_can_ask_for_the_smallest() {
    let when = |test: &str| format!("[ shnex:if {test} ; shnex:then \"yes\" ; shnex:else \"no\" ]");
    let exists = when(&format!("[ shnex:exists [ shnex:min {P} ] ]"));
    assert_eq!(values(&exists), "a yes, b no, c no");
    let more = format!("[ sparql:greater-than ( [ shnex:sum {Q} ] 6.7 ) ]");
    assert_eq!(values(&when(&more)), "a no, b yes, c no");
    let of_branch = format!(
        "[ shnex:sum [ shnex:if [ shnex:exists {P} ] ; shnex:then {P} ; shnex:else {Q} ] ]"
    );
    assert_eq!(values(&of_branch), "a 3.5, b 7, c 0");
    // One branch asks for something absent, so it can be calculated later than the other.
    let constants = format!("[ shnex:if [ shnex:exists {P} ] ; shnex:then 3 ; shnex:else 1 ]");
    assert_eq!(
        values(&format!("[ shnex:min {constants} ]")),
        "a 3, b 1, c 1"
    );
    let nested = format!("[ shnex:sum [ shnex:sum [ shnex:min {P} ] ] ]");
    assert_eq!(values(&nested), "a 1, b 0, c 0");
}
#[test]
fn a_function_can_have_them() {
    let functions = ":spread a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ sparql:subtract ( [ shnex:arg 0 ] [ shnex:arg 1 ] ) ] .
        :far a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ shnex:sum [ shnex:pathValues :n ; shnex:focusNode [ shnex:arg 0 ] ] ] . ";
    let spread = format!("[ :spread ( [ shnex:max {P} ] [ shnex:min {P} ] ) ]");
    assert_eq!(values_of(functions, &spread, DATA), "a 1.5");
    let far = "[ :far ( [ shnex:max [ shnex:pathValues :to ] ] ) ]";
    assert_eq!(values_of(functions, far, DATA), "a 30, b 10");
}
#[test]
fn a_path_can_start_from_what_is_calculated() {
    let from = |start: &str| {
        format!(
            "[ shnex:max [ shnex:pathValues [ sh:zeroOrMorePath :n ] ; shnex:focusNode {start} ] ]"
        )
    };
    assert_eq!(values(&from("[ sparql:plus ( 1 1 ) ]")), "a 2, b 2, c 2");
    let smallest = format!("[ shnex:min {P} ]");
    assert_eq!(values(&from(&smallest)), "a 1");
    // The graph has a 10 too. The path ends there in two ways, and the sum has it once.
    let sum = from("[ sparql:plus ( 5 5 ) ]").replace("shnex:max", "shnex:sum");
    assert_eq!(values(&sum), "a 10, b 10, c 10");
    // No statement has to have an argument.
    let function = format!(
        ":of a sh:ListParameterExpressionFunction ; sh:bodyExpression {} .
        :all a sh:ListParameterExpressionFunction ; sh:bodyExpression
            [ shnex:sum [ shnex:concat ( [ shnex:pathValues [ sh:zeroOrOnePath :none ] ;
                shnex:focusNode [ shnex:arg 0 ] ] {P} [ shnex:arg 0 ] ) ] ] . ",
        from("[ shnex:arg 0 ]")
    );
    let of = |call: &str| values_of(&function, call, DATA);
    assert_eq!(of("[ :of ( [ sparql:plus ( 1 1 ) ] ) ]"), "a 2, b 2, c 2");
    assert_eq!(of("[ :of ( 7 ) ]"), "a 7, b 7, c 7");
    assert_eq!(of("[ :of ( :x ) ]"), "a 10, b 10, c 10");
    assert_eq!(of(&format!("[ :of ( {smallest} ) ]")), "a 1");
    assert_eq!(
        of("[ :all ( [ sparql:plus ( 1 1 ) ] ) ]"),
        "a 7.5, b 4, c 4"
    );
}
/// "If the SPARQL aggregate produces an error, for example because a member of N is not numeric,
/// then the sum expression produces an evaluation failure instead."
#[test]
fn a_sum_of_something_else_ends_the_run() {
    let data = format!("{DATA} :b :p \"two\" . ");
    fails(&format!("[ shnex:sum {P} ]"), &data, "<http://e.org/b>");
    fails(
        &format!("[ shnex:sum {} ]", list(&format!("1 {P}"))),
        &data,
        "<http://e.org/b>",
    );
    fails("[ shnex:sum ( 1 \"two\" ) ]", DATA, "<http://e.org/");
    fails(
        "[ shnex:sum [ shnex:pathValues :to ] ]",
        DATA,
        "<http://e.org/",
    );
    // The order has a place for each term.
    let smallest = values_of("", &format!("[ shnex:max {P} ]"), &data);
    assert_eq!(smallest, "a 2.5, b two");
}
/// Neither a rule nor a check can have it, with a message that says why.
fn refused(functions: &str, expression: &str, property: &str, reason: &str) {
    let check = "check data.ttl --shapes shapes.ttl";
    let checked = run(&checking(functions, expression), DATA, check);
    assert_eq!(checked.status.code(), Some(2), "{expression}");
    for output in [checked, inferring(functions, expression, DATA)] {
        let errors = String::from_utf8_lossy(&output.stderr);
        let expected = format!("shacl-node-expr#{property}> is not supported yet {reason}");
        assert!(errors.contains(&expected), "{expression}: {errors}");
    }
}
/// Each focus node has a new term of its own, and the result of one for each case is one term.
#[test]
fn new_terms_can_be_inside() {
    // A check cannot have a `struuid`.
    let length = "[ sparql:strlen ( [ sparql:struuid () ] ) ]";
    let sum = |input: &str| inferred("", &format!("[ shnex:sum {input} ]"), DATA);
    assert_eq!(sum(length), ["a 36", "b 36", "c 36"]);
    let more = list(&format!("{length} {P} {length}"));
    assert_eq!(sum(&more), ["a 75.5", "b 72", "c 72"]);
    for function in ["min", "max"] {
        let node = format!("[ shnex:{function} [ sparql:bnode () ] ]");
        let is_blank = format!("[ sparql:isBlank ( {node} ) ]");
        assert_eq!(values(&is_blank), "a true, b true, c true");
        // The path has to end where it starts, and not in a second new term.
        let path = format!(
            "[ sparql:isBlank ( [ shnex:pathValues [ sh:zeroOrMorePath :n ] ;
                shnex:focusNode {node} ] ) ]"
        );
        assert_eq!(values(&path), "a true, b true, c true");
        let output = inferring("", &node, DATA);
        let facts = String::from_utf8(output.stdout).unwrap();
        let nodes: BTreeSet<_> = facts.lines().map(|line| line.rsplit(' ').nth(1)).collect();
        assert_eq!(nodes.len(), 3, "{facts}");
        // Each rule with this value would have another term.
        let several = format!(
            "[ shnex:{function} {} ]",
            list(&format!("{P} [ sparql:bnode () ]"))
        );
        refused("", &several, function, "for several nodes with a new term");
    }
    // An argument is made before, so in a rule it is the same term in the list. A query of a check
    // would make another one inside.
    let function = ":first a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ sparql:sameTerm ( [ shnex:arg 0 ] [ shnex:min [ shnex:concat ( [ shnex:arg 0 ] 1 ) ] ] ) ] . ";
    let call = "[ :first ( [ sparql:bnode () ] ) ]";
    let output = inferring(function, call, DATA);
    let facts = String::from_utf8(output.stdout).unwrap();
    assert_eq!(facts.matches("\"true\"").count(), 3, "{facts}");
    let output = run(
        &checking(function, call),
        DATA,
        "check data.ttl --shapes shapes.ttl",
    );
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(
        errors.contains("for several nodes with a new term"),
        "{errors}"
    );
    let either = "[ shnex:sum [ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
        shnex:then [ sparql:bnode () ] ] ]";
    refused("", either, "sum", "for several nodes with a new term");
    fails("[ shnex:sum [ sparql:bnode () ] ]", DATA, "<http://e.org/");
}
/// `coalesce` and the others go on after an error, and an empty list is one for them.
#[test]
fn functions_that_handle_errors_can_have_them() {
    let or_zero = |value: &str| format!("[ sparql:coalesce ( {value} 0 ) ]");
    assert_eq!(
        values(&or_zero(&format!("[ shnex:min {P} ]"))),
        "a 1, b 0, c 0"
    );
    let both = format!("[ shnex:max {} ]", list(&format!("{P} {Q}")));
    assert_eq!(values(&or_zero(&both)), "a 4, b 7, c 0");
    let known = format!("[ shnex:max {} ]", list(&format!("{Q} 5")));
    assert_eq!(values(&or_zero(&known)), "a 5, b 7, c 5");
    assert_eq!(
        values(&or_zero("[ shnex:min [ shnex:concat () ] ]")),
        "a 0, b 0, c 0"
    );
    let one = "[ shnex:min [ sparql:plus ( \"x\" 1 ) ] ]";
    assert_eq!(values(&or_zero(one)), "a 0, b 0, c 0");
    let far = "[ shnex:max [ shnex:pathValues ( :to :n ) ] ]";
    let either = format!("[ sparql:logical-or ( [ sparql:greater-than ( {far} 15 ) ] true ) ]");
    assert_eq!(values(&either), "a true, b true, c true");
    // The data decides whether a sum fails, and that is no value of its own.
    let reason = "in an argument of coalesce, if, && or ||, if a part of it fails for some";
    for call in [
        or_zero(&format!("[ shnex:sum {P} ]")),
        format!("[ sparql:if ( true [ shnex:sum {P} ] 1 ) ]"),
        format!("[ sparql:logical-and ( [ shnex:sum {P} ] false ) ]"),
        format!("[ sparql:logical-or ( [ shnex:sum {P} ] true ) ]"),
    ] {
        refused("", &call, "sum", reason);
    }
    // A sum in the branch without a use does not fail.
    let data = format!("{DATA} :b :p \"two\" . ");
    let unused = format!(
        "[ shnex:if [ shnex:exists [ shnex:pathValues ( :to [ sh:inversePath :to ] :p ) ] ] ;
            shnex:then 1 ; shnex:else [ shnex:sum {P} ] ]"
    );
    assert_eq!(values_of("", &unused, &data), "a 1, b 1, c 0");
}
/// Whether there is a smallest node is known from the nodes.
#[test]
fn an_empty_list_can_be_asked_for() {
    let both = format!("[ shnex:max {} ]", list(&format!("{P} {Q}")));
    let shapes = format!(
        ":S sh:targetClass :T ; sh:property [ sh:path :best ; sh:values {both} ; sh:defaultValue 0 ] ;
            sh:rule [ a sh:SPARQLRule ; sh:expectedPredicate :best ; sh:construct
                \"CONSTRUCT {{ $this <http://e.org/r> ?r }} WHERE {{ $this <http://e.org/best> ?r }}\" ] ."
    );
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata --output-format nt";
    let output = run(&shapes, DATA, args);
    let facts = String::from_utf8(output.stdout).unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    for (node, value) in [("a", "4"), ("b", "7"), ("c", "0")] {
        let fact = format!("<http://e.org/{node}> <http://e.org/r> \"{value}\"");
        assert_eq!(facts.matches(&fact).count(), 1, "{facts}{errors}");
    }
    assert_eq!(facts.matches("/r> ").count(), 3, "{facts}");
    // The condition has no node for `:c`, so it is not true.
    let more = format!("[ sparql:greater-than ( {both} 5 ) ]");
    let when = format!("[ shnex:if {more} ; shnex:then \"yes\" ; shnex:else \"no\" ]");
    assert_eq!(values(&when), "a no, b yes, c no");
    let number = format!(
        "[ shnex:count [ shnex:min {} ] ]",
        list(&format!("{P} {Q}"))
    );
    assert_eq!(values(&number), "a 1, b 1, c 0");
}
/// The same call is evaluated once, also with one of them inside.
#[test]
fn equal_calls_have_one_value() {
    let function = ":total a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ shnex:sum [ shnex:concat ( [ shnex:pathValues :n ; shnex:focusNode [ shnex:arg 0 ] ] 1 ) ] ] . ";
    let far = "[ shnex:max [ shnex:pathValues :to ] ]";
    let total = format!("[ :total ( {far} ) ]");
    let twice = format!("[ sparql:plus ( {total} {total} ) ]");
    assert_eq!(values_of(function, &twice, DATA), "a 62, b 22");
    let same = format!("[ sparql:equals ( {total} [ :total ( :y ) ] ) ]");
    assert_eq!(values_of(function, &same, DATA), "a true, b false");
}
/// A sum of what is calculated before, from which a path of the other part starts.
#[test]
fn what_a_sum_reads_can_be_calculated() {
    let start =
        "[ sparql:iri ( [ sparql:concat ( \"http://e.org/\" [ shnex:pathValues :name ] ) ] ) ]";
    let data = format!("{DATA} :a :name \"y\" . :b :name \"x\" . :c :name \"none\" . ");
    let ends = format!("[ shnex:pathValues :n ; shnex:focusNode {start} ]");
    let all = list(&format!("{ends} {P} {Q}"));
    for (function, expected) in [
        ("sum", "a 40, b 17, c 0"),
        ("min", "a 1, b 7"),
        ("max", "a 20, b 10"),
    ] {
        let found = values_of("", &format!("[ shnex:{function} {all} ]"), &data);
        assert_eq!(found, expected, "{function}");
    }
}
/// A rule can read its own sums. What it concluded in a round before stays, as with a query.
#[test]
fn a_sum_can_go_along_a_tree() {
    let data = ":a :below :b , :c . :b :below :d . :a :n 1 . :b :n 2 . :c :n 4 . :d :n 8 .
        :a a :T . :b a :T . :c a :T . :d a :T . ";
    let total = "[ shnex:sum [ shnex:concat ( [ shnex:pathValues :n ] [ shnex:pathValues ( :below :r ) ] ) ] ]";
    let found = ["a 1", "a 17", "a 7", "b 10", "b 2", "c 4", "d 8"];
    assert_eq!(inferred("", total, data), found);
    let query = ":S sh:targetClass :T ; sh:rule [ a sh:SPARQLRule ; sh:construct
        \"\"\"CONSTRUCT { $this <http://e.org/r> ?t } WHERE { SELECT $this (SUM(?n) AS ?t) {
            { $this <http://e.org/n> ?n } UNION
            { SELECT DISTINCT $this ?n { $this <http://e.org/below>/<http://e.org/r> ?n } }
        } GROUP BY $this }\"\"\" ] .";
    let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata --output-format nt";
    let [of_query, of_expression] = [run(query, data, args), inferring("", total, data)]
        .map(|output| String::from_utf8(output.stdout).unwrap());
    let lines = |text: &str| text.lines().map(str::to_owned).collect::<BTreeSet<_>>();
    assert_eq!(lines(&of_query), lines(&of_expression));
    let errors = |expression: &str| {
        let output = inferring("", expression, data);
        String::from_utf8(output.stderr).unwrap()
    };
    let warning = "can give itself new values again and again";
    assert!(errors(total).contains(warning));
    // The largest one is never a new value.
    assert!(!errors(&total.replace("shnex:sum", "shnex:max")).contains(warning));
}
/// `:p` comes from two rules, one after the other. A later layer has all of its values. In the same
/// one a sum can come too early, as a count does.
#[test]
fn a_sum_of_a_later_layer_has_all_conclusions() {
    let data = ":a a :T ; :p2 1 , 2 ; :q 5 . :b a :T ; :p1 4 . :c a :T . ";
    let shapes = |layer: &str| {
        format!(
            ":S sh:targetClass :T ; sh:rule :Sum , :Next , :First .
            :Sum a sh:TripleRule ; {layer} sh:predicate :r ; sh:object
                [ shnex:sum [ shnex:concat ( {P} {Q} [ shnex:max {P} ] ) ] ] .
            :Next a sh:TripleRule ; sh:predicate :p ; sh:object [ shnex:pathValues :p1 ] .
            :First a sh:TripleRule ; sh:predicate :p1 ; sh:object [ shnex:pathValues :p2 ] ."
        )
    };
    for (shapes, expected) in [
        (shapes("sh:layer 1 ;"), "a 10, b 8, c 0"),
        (shapes(""), "a 10, a 5, b 0, b 8, c 0"),
    ] {
        for workers in [1, 8] {
            let args = "data.ttl shapes.ttl --rules none --emit inferred --no-metadata";
            let args = format!("{args} --output-format nt --workers {workers}");
            let output = run(&shapes, data, &args);
            let errors = String::from_utf8_lossy(&output.stderr);
            let text = String::from_utf8(output.stdout).unwrap();
            let sums = text
                .lines()
                .filter_map(|line| line.split_once("> <http://e.org/r> \""));
            let sums: BTreeSet<_> = sums
                .map(|(node, sum)| {
                    let node = node.rsplit('/').next().unwrap();
                    format!("{node} {}", sum.split('"').next().unwrap())
                })
                .collect();
            let sums = Vec::from_iter(sums).join(", ");
            assert_eq!(sums, expected, "{shapes} {errors}");
        }
    }
}
/// The nodes of one group come from two properties here. Named rules give one of them, an
/// earlier rule gives another, and a later rule reads the result through a named rule.
#[test]
fn conclusions_of_other_rules_are_in_the_groups() {
    let data = ":exact rdfs:subPropertyOf :p . :rough rdfs:subPropertyOf :q .
        :least rdfs:subPropertyOf :bound . :most rdfs:subPropertyOf :bound .
        :a a :T ; :exact 5 ; :rough 3 ; :p 4 . :b a :T ; :rough 8 . :c a :T . :d a :Sub ; :exact 6 .
        :Sub rdfs:subClassOf :T . ";
    let both = list(&format!("{P} {Q}"));
    let bounds = "[ shnex:pathValues :bound ]";
    let rule = |order: u8, property: &str, value: &str| {
        format!(
            "sh:rule [ a sh:TripleRule ; sh:order {order} ; sh:predicate :{property} ;
                sh:object {value} ] ; "
        )
    };
    let shapes = [
        rule(
            0,
            "rough",
            &format!("[ sparql:plus ( [ shnex:max {P} ] 10 ) ]"),
        ),
        rule(1, "least", &format!("[ shnex:min {both} ]")),
        rule(1, "most", &format!("[ shnex:max {both} ]")),
        rule(2, "total", &format!("[ shnex:sum {bounds} ]")),
    ];
    let shapes = format!(":S sh:targetClass :T ; {} .", shapes.concat());
    let mut all = Vec::new();
    for rules in ["", "--rules rdfs"] {
        for more in [
            "",
            "--workers 1",
            "--workers 8",
            "--workers 2 --max-memory 1",
        ] {
            let args = "data.ttl shapes.ttl --emit inferred --no-metadata --output-format nt";
            let output = run(&shapes, data, &format!("{args} {rules} {more}"));
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{rules} {more}: {errors}");
            let text = String::from_utf8(output.stdout).unwrap();
            let text = text.replace("http://e.org/", "");
            let mut found: Vec<_> = text
                .lines()
                .filter(|line| {
                    ["least", "most", "total"]
                        .iter()
                        .any(|p| line.contains(&format!("> <{p}> \"")))
                })
                .map(|line| {
                    line.split("^^")
                        .next()
                        .unwrap()
                        .replace(['<', '>', '"'], "")
                })
                .collect();
            found.sort();
            all.push((format!("{rules} {more}"), found.join(", ")));
        }
    }
    let expected = "a least 3, a most 15, a total 18, b least 8, b most 8, b total 8, \
        c total 0, d least 6, d most 16, d total 22";
    for (options, found) in all {
        assert_eq!(found, expected, "{options}");
    }
}
