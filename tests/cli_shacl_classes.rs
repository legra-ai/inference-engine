//! Classes in the conditions of SHACL rules. A step looks up only those that its conditions lead
//! to, and one that is missed would leave facts out.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    fs,
    process::{Command, Stdio},
};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
:G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] ,
    [ sh:prefix \"owl\" ; sh:namespace \"http://www.w3.org/2002/07/owl#\" ] ,
    [ sh:prefix \"rdfs\" ; sh:namespace \"http://www.w3.org/2000/01/rdf-schema#\" ] .
";

/// The new facts with `:hit`, in short.
fn hits(data: &str, rules: &str, profile: &str) -> BTreeSet<String> {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("data.ttl", data), ("rules.ttl", rules)] {
        fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    let run = |more: &str| {
        let args = format!(
            "data.ttl --shapes rules.ttl --rules {profile} --no-metadata --emit inferred {more}"
        );
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(folder.path())
            .args(args.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{more}: {message}\n{rules}");
        let text = String::from_utf8(output.stdout).unwrap();
        let is_hit = |line: &&str| line.split(' ').nth(1) == Some("<http://e.org/hit>");
        let hits = text.lines().filter(is_hit);
        let short = |line: &str| line.replace("<http://e.org/", ":").replace(['>', '.'], "");
        hits.map(|line| short(line).trim().to_owned())
            .collect::<BTreeSet<_>>()
    };
    let all = run("--workers 1");
    assert_eq!(all, run("--workers 8 --max-memory 1"), "{rules}");
    all
}
/// A rule for the subjects of `:p` with a step of its own, and one hit if the condition holds.
fn step(order: usize, condition: &str) -> String {
    format!(
        ":R{order} sh:targetSubjectsOf :p ; sh:rule [ a sh:SPARQLRule ; sh:order {order} ;
            sh:condition [ {condition} ] ;
            sh:construct \"CONSTRUCT {{ $this :hit :h{order} }} {{ $this :p ?y }}\" ] .\n"
    )
}
/// Whether each condition holds for `:good` and not for `:bad`. In a condition and in what comes
/// with it, `:Own` is a class that no other condition has.
fn tell_apart(cases: &[(&str, &str)]) {
    let mut data = String::from(
        ":good :p :v ; :list ( :v ) ; :key 1 . :bad :p :w ; :list ( :w ) ; :key 2 . :twin :key 2 .",
    );
    let mut rules = String::new();
    let mut expected = BTreeSet::new();
    for (number, (condition, more)) in cases.iter().enumerate() {
        let class = |text: &str| text.replace(":Own", &format!(":Own{number}"));
        let (statements, shapes) = more.split_once('|').unwrap_or((more, ""));
        data += &format!(":Sub{number} rdfs:subClassOf :Own{number} . {} ", {
            class(&statements.replace(":Sub", &format!(":Sub{number}")))
        });
        rules += &class(shapes);
        rules += &step(number, &class(condition));
        expected.insert(format!(":good :hit :h{number}"));
    }
    assert_eq!(hits(&data, &rules, "none"), expected);
}

#[test]
fn a_condition_finds_its_classes_in_all_shapes_that_it_refers_to() {
    tell_apart(&[
        ("sh:class :Own", ":good a :Sub ."),
        ("sh:property [ sh:path :p ; sh:class :Own ]", ":v a :Sub ."),
        ("sh:node [ sh:class :Own ]", ":good a :Sub ."),
        (
            "sh:node [ sh:property [ sh:path :p ; sh:node [ sh:class :Own ] ] ]",
            ":v a :Sub .",
        ),
        ("sh:not [ sh:class :Own ]", ":bad a :Sub ."),
        (
            "sh:and ( [ sh:nodeKind sh:IRI ] [ sh:class :Own ] )",
            ":good a :Sub .",
        ),
        (
            "sh:or ( [ sh:class :None ] [ sh:class :Own ] )",
            ":good a :Sub .",
        ),
        (
            "sh:xone ( [ sh:class :None ] [ sh:class :Own ] )",
            ":good a :Sub .",
        ),
        (
            "sh:property [ sh:path :p ; sh:qualifiedValueShape [ sh:class :Own ] ;
                sh:qualifiedMinCount 1 ]",
            ":v a :Sub .",
        ),
        (
            "sh:property [ sh:path :p ; sh:qualifiedValueShape [ sh:class :Own ] ;
                sh:qualifiedMaxCount 0 ]",
            ":w a :Sub .",
        ),
        // Both values are in the first class, and one of them is in that of the sibling.
        (
            "sh:property [ sh:path :p ; sh:qualifiedValueShape [ sh:class :First ] ;
                sh:qualifiedValueShapesDisjoint true ; sh:qualifiedMinCount 1 ] ,
              [ sh:path :p ; sh:qualifiedValueShape [ sh:class :Own ] ; sh:qualifiedMinCount 0 ]",
            ":v a :First . :w a :First , :Sub .",
        ),
        // The sibling is in a shape that the condition doesn't refer to.
        (
            "sh:property :Own_P",
            ":v a :First . :w a :First , :Sub .|:Own_P sh:path :p ; sh:qualifiedMinCount 1 ;
                sh:qualifiedValueShape [ sh:class :First ] ; sh:qualifiedValueShapesDisjoint true .
             :Own_Parent a sh:NodeShape ; sh:property :Own_P ,
                [ sh:path :p ; sh:qualifiedValueShape [ sh:class :Own ] ; sh:qualifiedMinCount 0 ] .\n",
        ),
        (
            "sh:property [ sh:path :p ; sh:someValue [ sh:class :Own ] ]",
            ":v a :Sub .",
        ),
        (
            "sh:property [ sh:path :list ; sh:memberShape [ sh:class :Own ] ]",
            ":v a :Sub .",
        ),
        (
            "sh:property [ sh:path :p ; sh:reifierShape [ sh:class :Own ] ;
                sh:reificationRequired true ]",
            ":good :p :v ~ :r1 . :r1 a :Sub . :bad :p :w ~ :r2 .",
        ),
        (
            "sh:property [ sh:path :type ; sh:rootClass :Own ; sh:minCount 1 ]",
            ":good :type :Sub . :bad :type :None .",
        ),
        // Only for nodes of the class.
        (
            "sh:node [ sh:condition [ sh:class :Own ] ;
                sh:property [ sh:path :none ; sh:minCount 1 ] ]",
            ":bad a :Sub .",
        ),
    ]);
}
#[test]
fn a_condition_finds_the_classes_of_the_targets_that_nodes_are_compared_with() {
    let unique = "sh:uniqueValuesFor ( :key )";
    let named = |target: &str| format!(":twin a :Sub .|:Own_U {target} ; {unique} .\n");
    tell_apart(&[
        ("sh:node :Own_U", &named("sh:targetClass :Own")),
        ("sh:node :Own_U", &named("sh:targetWhere [ sh:class :Own ]")),
        (
            "sh:node :Own",
            &format!(":twin a :Sub .|:Own a rdfs:Class , sh:NodeShape ; {unique} .\n"),
        ),
    ]);
}
/// An expression can give any shape, so the other classes count too.
#[test]
fn a_condition_finds_the_classes_of_shapes_that_an_expression_gives() {
    tell_apart(&[
        (
            "sh:nodeByExpression [ shnex:pathValues :shape ]",
            ":good a :Sub . :good :shape :Own_N . :bad :shape :Own_N .|:Own_N a sh:NodeShape ; sh:class :Own .\n",
        ),
        (
            "sh:property [ sh:path :none ; sh:values [ shnex:pathValues :p ] ; sh:class :Own ]",
            ":v a :Sub .",
        ),
    ]);
}

/// A rule can say at any time that a class is below another one, or give a node a class.
#[test]
fn classes_change_while_the_rules_run() {
    let by_class = |order: usize| {
        format!(
            ":T{order} sh:targetClass :Top ; sh:rule [ a sh:SPARQLRule ; sh:order {order} ;
                sh:construct \"CONSTRUCT {{ $this :hit :target{order} }} {{ $this :q ?y }}\" ] .\n"
        )
    };
    let made = |order: usize, facts: &str| {
        format!(
            ":M{order} sh:targetNode :start ; sh:rule [ a sh:SPARQLRule ; sh:order {order} ;
                sh:condition [ sh:nodeKind sh:IRI ] ;
                sh:construct \"CONSTRUCT {{ {facts} }} {{ $this :q ?y }}\" ] .\n"
        )
    };
    let data = ":start :q 1 . :a :p 1 ; :q 1 ; a :A . :b :p 1 ; :q 1 ; a :B . :c :p 1 ; :q 1 .
        :d :p 1 ; :q 1 .";
    // The last three run after everything else has changed, and only once more if they have to.
    let rules = [
        by_class(1),
        step(2, "sh:class :Top"),
        made(3, ":A rdfs:subClassOf :Top"),
        by_class(4),
        step(5, "sh:class :Top"),
        made(6, ":B rdfs:subClassOf :A . :c a :B"),
        by_class(7),
        step(8, "sh:class :Top"),
    ];
    let found = hits(data, &rules.concat(), "none");
    let mut expected = BTreeSet::new();
    for node in ["a", "b", "c"] {
        for hit in ["target1", "target4", "target7", "h2", "h5", "h8"] {
            expected.insert(format!(":{node} :hit :{hit}"));
        }
    }
    assert_eq!(found, expected);
}
/// Two classes become equal, and only the shapes graph says that one of them has a subclass. With
/// conditions, the rules run one after the other.
#[test]
fn a_class_gets_the_subclasses_of_a_class_that_became_equal() {
    let rule = |order: usize, target: &str, facts: &str| {
        format!(
            ":R{order} {target} ; sh:rule [ a sh:SPARQLRule ; sh:order {order} ;
                sh:condition [ sh:nodeKind sh:IRI ] ;
                sh:construct \"CONSTRUCT {{ {facts} }} {{ $this :p ?y }}\" ] .\n"
        )
    };
    let rules = [
        ":Sub rdfs:subClassOf :Other .\n".to_owned(),
        rule(1, "sh:targetClass :Unrelated", "$this :hit :h1"),
        rule(2, "sh:targetNode :start", ":Old owl:sameAs :Other"),
        rule(3, "sh:targetClass :Old", "$this :hit :h3"),
    ];
    let found = hits(
        ":start :p 1 . :x a :Sub ; :p 1 .",
        &rules.concat(),
        "owl2-rl",
    );
    assert_eq!(found, BTreeSet::from([":x :hit :h3".to_owned()]));
}
