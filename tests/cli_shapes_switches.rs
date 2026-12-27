//! Shapes that calculate their target nodes, and what is out of use for some focus nodes.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

const DATA: &str = ":a a :C ; :p 1 , 2 ; :off true . :b a :C ; :p 1 , 2 ; :off false .
    :c a :D ; :p 1 ; :off \"1\"^^<http://www.w3.org/2001/XMLSchema#boolean> .
    :x :has :a , :b . :S :for :b .";

fn cases(cases: &[(&str, &[&str])]) {
    for (shapes, expected) in cases {
        assert_eq!(check(shapes, DATA), *expected, "{shapes}");
    }
}
#[test]
fn expressions_give_target_nodes() {
    cases(&[
        (
            ":S sh:targetNode [ shnex:instancesOf :C ] ; sh:class :D .",
            &["a a", "b b"],
        ),
        // Together with the other targets, and each node once.
        (
            ":S sh:targetNode [ shnex:instancesOf :C ] , :a , :c ; sh:targetClass :C ; sh:class :E .",
            &["a a", "b b", "c c"],
        ),
        // The focus node is the shape.
        (
            ":S sh:targetNode [ shnex:pathValues :for ] ; sh:class :D .",
            &["b b"],
        ),
        (
            ":S sh:targetNode [ sh:select \"SELECT ?n { ?n <http://e.org/p> 2 }\" ] ; sh:class :D .",
            &["a a", "b b"],
        ),
        (
            ":S sh:targetNode [ sh:sparqlExpr \"STR($this)\" ] ; sh:nodeKind sh:IRI .",
            &["S S"],
        ),
        // The report has an `sh:Info` about a target that nothing states anything about.
        (
            ":S sh:targetNode _:n , :a ; sh:class :D .",
            &["S http://www.w3.org/ns/shacl#targetNode", "a a"],
        ),
    ]);
}
/// The nodes that are compared with each other are target nodes, too.
#[test]
fn calculated_target_nodes_are_compared() {
    let shape = |target| format!(":S sh:targetNode {target} ; sh:uniqueValuesFor :p .");
    let found = check(&shape("[ shnex:instancesOf :C ]"), DATA);
    assert_eq!(found.len(), 2);
    assert_eq!(found, check(&shape(":a , :b"), DATA));
}
#[test]
fn a_shape_without_a_name_can_calculate_its_targets() {
    let shapes = "[ a sh:NodeShape ; sh:targetNode [ shnex:instancesOf :C ] ; sh:class :D ] .";
    assert_eq!(check(shapes, DATA), ["a a", "b b"]);
}
#[test]
fn a_shape_can_be_out_of_use_for_some_nodes() {
    let off = "sh:deactivated [ shnex:pathValues :off ]";
    let all = "sh:targetNode :a , :b , :c";
    let own = |rest: &str| format!(":S {all} ; {off} ; {rest} .");
    let count = |rest: &str| check(&own(rest), DATA);
    assert_eq!(count("sh:class :E"), ["b b"]);
    assert_eq!(count("sh:path :p ; sh:maxCount 0"), ["b "]);
    // A node conforms to a shape that is out of use for it.
    let asked = |constraint: &str| {
        let inner = format!(":T sh:class :E ; {off} .");
        check(&format!(":S {all} ; {constraint} . {inner}"), DATA)
    };
    assert_eq!(asked("sh:node :T"), ["b b"]);
    assert_eq!(asked("sh:not :T"), ["a a", "c c"]);
    assert_eq!(asked("sh:or ( :T )"), ["b b"]);
    let below = format!(":S {all} ; sh:property [ sh:path :p ; sh:minCount 3 ; {off} ] .");
    assert_eq!(check(&below, DATA), ["b "]);
    // `:x` has two values, of which one conforms.
    let counted = format!(
        ":S sh:targetNode :x ; sh:path :has ; sh:qualifiedMinCount 2 ;
            sh:qualifiedValueShape [ sh:class :E ; {off} ] ."
    );
    assert_eq!(check(&counted, DATA), ["x "]);
}
#[test]
fn a_target_shape_can_be_out_of_use_for_some_nodes() {
    // Every node conforms to it if it is out of use, also one that has no value for the path.
    let shapes = ":S sh:targetWhere [ sh:path :none ; sh:minCount 1 ;
            sh:deactivated [ sh:sparqlExpr \"EXISTS { $this a <http://e.org/D> }\" ] ] ;
        sh:class :E .";
    assert_eq!(check(shapes, DATA), ["c c"]);
}
#[test]
fn a_constraint_can_be_out_of_use_for_some_nodes() {
    let off = "sh:deactivated [ shnex:pathValues :off ]";
    let all = "sh:targetNode :a , :b , :c";
    let with = |rest: &str| check(&format!(":S {all} ; {rest} ."), DATA);
    let marked = format!("{{| {off} |}}");
    // The other constraints of the shape stay.
    assert_eq!(
        with(&format!("sh:class :E {marked} ; sh:nodeKind sh:Literal")),
        ["a a", "b b", "b b", "c c"]
    );
    for constraint in [
        "sh:minCount 3",
        "sh:maxCount 0",
        "sh:hasValue 9",
        "sh:equals :off",
        "sh:lessThan :p",
    ] {
        let found = with(&format!("sh:path :p ; {constraint} {marked}"));
        assert!(!found.is_empty(), "{constraint}");
        let is_of_b = |result: &String| result.starts_with("b ");
        assert!(found.iter().all(is_of_b), "{constraint}: {found:?}");
    }
    assert_eq!(
        with(&format!(
            "sh:property [ sh:path :p ; sh:minCount 3 ] {marked}"
        )),
        ["b "]
    );
    assert_eq!(with(&format!("sh:node [ sh:class :E ] {marked}")), ["b b"]);
}
#[test]
fn a_query_can_be_out_of_use_for_some_nodes() {
    let all = "sh:targetNode :a , :b , :c";
    let query = "sh:select \"SELECT $this { $this a ?c }\"";
    let off = |path: &str| format!("sh:deactivated [ {path} ]");
    let by_data = off("shnex:pathValues :off");
    let by_class = off("sh:sparqlExpr \"EXISTS { $this a <http://e.org/C> }\"");
    let found = |shape: String| {
        let found = check(&format!(":S {all} ; {shape} ."), DATA);
        let nodes = found.iter().map(|result| result[..1].to_owned());
        nodes.collect::<Vec<_>>()
    };
    assert_eq!(found(format!("sh:sparql [ {query} ]")), ["a", "b", "c"]);
    assert_eq!(found(format!("sh:sparql [ {query} ; {by_data} ]")), ["b"]);
    assert_eq!(
        found(format!("sh:sparql [ {query} ] {{| {by_class} |}}")),
        ["c"]
    );
    // Either one is enough.
    let both = found(format!(
        "sh:sparql [ {query} ; {by_data} ] {{| {by_class} |}}"
    ));
    assert!(both.is_empty(), "{both:?}");
}
#[test]
fn only_true_or_false_says_what_is_out_of_use() {
    for (expression, node) in [
        // Two results, none, and something else.
        ("shnex:pathValues :p", ":a"),
        ("shnex:pathValues :none", ":a"),
        ("shnex:pathValues :p", ":c"),
    ] {
        let shapes =
            format!(":S sh:targetNode {node} ; sh:class :E ; sh:deactivated [ {expression} ] .");
        let output = run(&shapes, DATA, "check data.ttl --shapes shapes.ttl");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{errors}");
        assert!(
            errors.contains("true or false, and nothing else"),
            "{errors}"
        );
        let message = format!(
            "sh:deactivated fails for <http://e.org/{}>: the",
            &node[1..]
        );
        assert!(errors.contains(&message), "{errors}");
    }
    // Nobody asks for a node that does not meet the condition of the shape, or for a constraint
    // of a shape that is out of use.
    let shapes = ":S sh:targetNode :a , :c ; sh:condition [ sh:class :C ] ;
            sh:deactivated [ shnex:pathValues :off ] ;
            sh:class :E {| sh:deactivated [ shnex:pathValues :none ] |} .";
    assert!(check(shapes, DATA).is_empty());
}
#[test]
fn a_target_that_gives_nothing_is_reported() {
    let output = run(
        ":S sh:targetNode _:n ; sh:class :D .",
        DATA,
        "check data.ttl --shapes shapes.ttl",
    );
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert!(
        errors.contains("gives no target nodes for shape <http://e.org/S>"),
        "{errors}"
    );
}
#[test]
fn rules_still_refuse_target_expressions() {
    let rule = ":S sh:targetNode [ shnex:instancesOf :C ] ; sh:rule [ a sh:TripleRule ;
        sh:subject sh:this ; sh:predicate :is ; sh:object 1 ] .";
    let output = run(rule, DATA, "data.ttl shapes.ttl -o out.nq");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        errors.contains(
            "no SHACL rule of the input was used: shape <http://e.org/S>: sh:targetNode is not"
        ),
        "{errors}"
    );
}
#[test]
fn the_condition_of_a_rule_can_have_exceptions() {
    // The exception depends on what another rule infers.
    let shapes = ":S sh:targetClass :C ; sh:rule [ a sh:TripleRule ; sh:condition :T ;
            sh:subject sh:this ; sh:predicate :is ; sh:object 1 ] .
        :T a sh:NodeShape ; sh:class :E ;
            sh:deactivated [ shnex:exists [ shnex:pathValues :made ] ] .
        :R sh:targetNode :b ; sh:rule [ a sh:TripleRule ;
            sh:subject sh:this ; sh:predicate :made ; sh:object 1 ] .";
    let output = run(shapes, DATA, "data.ttl shapes.ttl");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("2 SHACL rules applied"), "{errors}");
    let text = String::from_utf8_lossy(&output.stdout);
    let is_of =
        |node: &str| text.contains(&format!("<http://e.org/{node}> <http://e.org/is> \"1\""));
    assert_eq!([is_of("a"), is_of("b"), is_of("c")], [false, true, false]);
}
/// Queries for `$this`: one becomes a rule, and the store evaluates the other one.
const QUERIES: [&str; 2] = [
    "{ $this :p ?n }",
    "{ $this :p ?n OPTIONAL { $this :none ?no } }",
];

#[test]
fn queries_of_rules_refuse_what_a_shape_calculates() {
    let targets = "sh:targetNode [ sh:select \"SELECT ?n { ?n a <http://e.org/C> }\" ]";
    let off = "sh:deactivated [ sh:sparqlExpr \"EXISTS { $this a <http://e.org/D> }\" ]";
    for query in QUERIES {
        let construct = format!("sh:construct \"CONSTRUCT {{ $this :is 1 }} {query}\"");
        for (shape, rule, refused) in [
            (targets, "", "sh:targetNode"),
            ("sh:targetNode _:n", "", "sh:targetNode"),
            (off, "", "sh:deactivated"),
            ("sh:targetClass :C", off, "sh:deactivated"),
        ] {
            let shapes = format!(
                ":G sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] .
                 :S {shape} ; sh:rule [ a sh:SPARQLRule ; sh:prefixes :G ; {construct} ; {rule} ] ."
            );
            let output = run(&shapes, DATA, "data.ttl shapes.ttl");
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(
                errors.contains("no SHACL rule of the input was used")
                    && errors.contains(&format!("{refused} is not")),
                "{shapes}: {errors}"
            );
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(!text.contains("<http://e.org/is>"), "{shapes}: {text}");
        }
    }
}
#[test]
fn a_condition_of_a_query_can_calculate() {
    // Only `:b` conforms, and only after another rule has run for it.
    let made = "EXISTS { $this <http://e.org/made> 1 }";
    for condition in [
        "sh:class :E ; sh:deactivated [ sh:sparqlExpr \"MADE\" ]",
        "sh:sparql [ sh:select \"SELECT $this { $this a ?c FILTER (!MADE) }\" ]",
        "sh:sparql [ sh:select \"SELECT $this { $this a ?c }\" ;
                sh:deactivated [ sh:sparqlExpr \"MADE\" ] ]",
        // The target nodes of the condition itself do not count.
        "sh:targetNode [ sh:select \"SELECT ?n { ?n <http://e.org/none> 1 }\" ] ;
                sh:sparql [ sh:select \"SELECT $this { $this a ?c FILTER (!MADE) }\" ]",
        "sh:property [ sh:path :size ; sh:minCount 1 ;
                sh:values [ sh:select \"SELECT ?n { $this <http://e.org/made> ?n }\" ] ]",
    ] {
        let condition = condition.replace("MADE", made);
        for query in QUERIES {
            let shapes = format!(
                ":G sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] .
                 :S sh:targetClass :C , :D ; sh:rule [ a sh:SPARQLRule ; sh:prefixes :G ;
                    sh:condition :T ; sh:construct \"CONSTRUCT {{ $this :is 1 }} {query}\" ] .
                 :T a sh:NodeShape ; {condition} .
                 :R sh:targetNode :b ; sh:rule [ a sh:TripleRule ; sh:order 1 ;
                    sh:subject sh:this ; sh:predicate :made ; sh:object 1 ] ."
            );
            let output = run(&shapes, DATA, "data.ttl shapes.ttl");
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(
                errors.contains("2 SHACL rules applied"),
                "{shapes}: {errors}"
            );
            let text = String::from_utf8_lossy(&output.stdout);
            let is_of = |node: &str| {
                text.contains(&format!("<http://e.org/{node}> <http://e.org/is> \"1\""))
            };
            let found = ["a", "b", "c"].map(is_of);
            assert_eq!(found, [false, true, false], "{shapes}: {errors}");
        }
    }
}
