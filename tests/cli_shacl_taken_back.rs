//! Runs with SHACL rules of which some facts are no result: expected and temporary ones.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
@prefix sparql: <http://www.w3.org/ns/sparql#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
const NAMES: &str = "[] a sh:ShapesGraph ; sh:declare
    [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] ,
    [ sh:prefix \"sh\" ; sh:namespace \"http://www.w3.org/ns/shacl#\" ] ,
    [ sh:prefix \"owl\" ; sh:namespace \"http://www.w3.org/2002/07/owl#\" ] ,
    [ sh:prefix \"rdf\" ; sh:namespace \"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" ] ,
    [ sh:prefix \"xsd\" ; sh:namespace \"http://www.w3.org/2001/XMLSchema#\" ] ,
    [ sh:prefix \"rdfs\" ; sh:namespace \"http://www.w3.org/2000/01/rdf-schema#\" ] . ";
/// `:area` is the product of `:width` and `:height`, or else 1.
const AREA: &str = ":Shape sh:targetClass :Rectangle ; sh:property [ sh:path :area ;
    sh:defaultValue 1 ; sh:values
    [ sparql:multiply ( [ shnex:pathValues :width ] [ shnex:pathValues :height ] ) ] ] . ";

struct Files(TempDir);
impl Files {
    /// The names of the files end with `.ttl`, but for `rules.trig`, which has a graph.
    fn new(data: &str, rules: &str) -> Self {
        let files = Self(tempfile::tempdir().unwrap());
        files.add("data.ttl", data);
        files.add("rules.ttl", &format!("{NAMES}{rules}"));
        files
    }
    fn add(&self, name: &str, text: &str) {
        std::fs::write(self.0.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    fn path(&self) -> &Path {
        self.0.path()
    }
    fn run(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(self.path())
            .args(args.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// The inferred statements in short, and the messages. The rules are among the inputs.
    fn all(&self, args: &str) -> (BTreeSet<String>, String) {
        let args = format!("data.ttl rules.ttl --emit inferred --no-metadata {args}");
        let output = self.run(&args);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{args}: {errors}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!errors.contains("no SHACL rule"), "{errors}");
        let short = |line: &str| {
            let mut line = line.strip_suffix(" .").unwrap().to_owned();
            for (long, short) in [
                ("http://e.org/", ""),
                ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf:"),
                ("http://www.w3.org/2000/01/rdf-schema#", "rdfs:"),
                ("http://www.w3.org/2002/07/owl#", "owl:"),
                ("http://www.w3.org/ns/shacl#", "sh:"),
                ("^^<http://www.w3.org/2001/XMLSchema#integer>", ""),
                ("^^<http://www.w3.org/2001/XMLSchema#boolean>", ""),
            ] {
                line = line.replace(long, short);
            }
            line.replace(['<', '>'], "")
        };
        (text.lines().map(short).collect(), errors)
    }
    /// The same, without statements about terms of RDF, RDFS, OWL and SHACL, but for marks of
    /// temporary facts.
    fn inferred(&self, args: &str) -> BTreeSet<String> {
        let (mut all, _) = self.all(args);
        all.retain(|line| {
            let mut words = line.split(' ');
            let known = ["rdf:", "rdfs:", "owl:", "sh:"];
            let is_other =
                |word: &str| word == "sh:tempTriple" || !known.iter().any(|p| word.starts_with(p));
            words.all(is_other)
        });
        all
    }
    /// Whether a run ends well, and its messages.
    fn end(&self) -> (bool, String) {
        let output = self.run("data.ttl rules.ttl --rules none");
        let errors = String::from_utf8(output.stderr).unwrap();
        (output.status.success(), errors)
    }
    /// The message of a run that ends without a result.
    #[track_caller]
    fn failure(&self) -> String {
        let (is_good, errors) = self.end();
        assert!(!is_good, "{errors}");
        errors
    }
    /// The message of a run that goes on without the rules.
    #[track_caller]
    fn refusal(&self) -> String {
        let (is_good, errors) = self.end();
        assert!(is_good && errors.contains("no SHACL rule"), "{errors}");
        errors
    }
}
fn rule(name: &str, rest: &str, query: &str) -> String {
    format!(":{name} a sh:SPARQLRule {rest} ; sh:construct \"CONSTRUCT {query}\" . ")
}
/// A rule that marks the match of its query as temporary.
fn temporary(name: &str, rest: &str, fact: &str, body: &str) -> String {
    let head = format!("{fact} . _:r rdf:reifies <<( {fact} )>> . _:r sh:tempTriple true");
    rule(name, rest, &format!("{{ {head} }} WHERE {{ {body} }}"))
}
fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|one| (*one).to_owned()).collect()
}
const EVERYWHERE: [&str; 5] = [
    "--rules none",
    "--rules none --workers 1 --max-memory 1",
    "--rules owl-equality",
    "--rules rdfs",
    "--rules owl2-rl",
];

#[test]
fn expected_values_are_there_only_for_the_rules_of_the_layer() {
    let data = ":small a :Rectangle ; :width 4 ; :height 5 . :none a :Rectangle .
        :large a :Rectangle ; :width 11 ; :height 10 . :own a :Rectangle ; :area 500 .
        :half a :Rectangle ; :width 2 .";
    let small = "{ $this :small true } WHERE { $this :area ?a FILTER(?a < 100) }";
    let rules = [
        AREA,
        ":Shape sh:rule :Small , :Later , :Copy . ",
        &rule("Small", "; sh:expectedPredicate :area", small),
        // Nothing expects the area in this layer, and only one was kept.
        &rule(
            "Later",
            "; sh:layer 2",
            "{ $this :saw ?a } WHERE { $this :area ?a }",
        ),
        // Only what the input states is in the base graph.
        &rule(
            "Base",
            "; sh:layer 2",
            "{ ?x :base ?a } WHERE { GRAPH <urn:graph:base> { ?x :area ?a } }",
        ),
        &rule(
            "Copy",
            "; sh:layer 1 ; sh:expectedPredicate :area",
            "{ $this :area ?a } WHERE { $this :area ?a . $this :height 5 }",
        ),
    ];
    let files = Files::new(data, &rules.concat());
    let expected = set(&[
        "half small \"true\"",
        "none small \"true\"",
        "small small \"true\"",
        "small area \"20\"",
        "small saw \"20\"",
        "own saw \"500\"",
        "own base \"500\"",
    ]);
    for options in EVERYWHERE {
        assert_eq!(files.inferred(options), expected, "{options}");
    }
    let (_, errors) = files.all("--rules none");
    assert!(errors.contains("inferred=7; emitted=7"), "{errors}");
}

#[test]
fn values_are_calculated_once_and_without_other_calculated_ones() {
    let rules = [
        ":A sh:targetClass :C ; sh:property [ sh:path :p ; sh:values :x ] .
         :B sh:targetClass :C ; sh:property [ sh:path :p ; sh:defaultValue :y ] .
         :D sh:targetClass :C ; sh:property
             [ sh:path :p ; sh:values :off ; sh:deactivated true ] .
         :E sh:targetClass :C ; sh:deactivated true ; sh:property
             [ sh:path :p ; sh:values :off ] . ",
        // The second one becomes true only after the values are there.
        ":F sh:targetClass :C ; sh:property [ sh:path :p ;
             sh:values [ shnex:pathValues :late ] ] . ",
        &rule(
            "R",
            "; sh:expectedPredicate :p",
            "{ ?a :saw ?b . ?a :late :z } WHERE { ?a :p ?b }",
        ),
    ];
    let files = Files::new(":a a :C . :b a :C ; :p :own .", &rules.concat());
    let expected = set(&[
        "a saw x",
        "a saw y",
        "a late z",
        "b saw x",
        "b saw own",
        "b late z",
    ]);
    for options in EVERYWHERE {
        assert_eq!(files.inferred(options), expected, "{options}");
    }
}

#[test]
fn shapes_inside_others_have_their_focus_nodes() {
    let rules = [
        ":S sh:targetClass :C ; sh:node :Other ;
             sh:property [ sh:path :child ; sh:or ( [ sh:minLength 0 ] [ sh:property
                 [ sh:path :p ; sh:defaultValue [ shnex:pathValues :name ] ] ] ) ] .
         :Other sh:not [ sh:property :Q ] .
         :Q sh:path :q ; sh:values 1 . ",
        &rule(
            "R",
            "; sh:expectedPredicate :p",
            "{ ?a :saw ?b } WHERE { ?a :p ?b }",
        ),
        &rule(
            "T",
            "; sh:expectedPredicate :q",
            "{ ?a :saw ?b } WHERE { ?a :q ?b }",
        ),
    ];
    let data = ":a a :C ; :child :b , \"text\" . :b :name \"B\" . :c :name \"C\" .";
    let files = Files::new(data, &rules.concat());
    let expected = set(&["a saw \"1\"", "b saw \"B\""]);
    assert_eq!(files.inferred("--rules none"), expected);
}

#[test]
fn temporary_facts_are_there_until_the_end() {
    let rules = [
        temporary("T", "", ":a :step ?b", ":a :p ?b"),
        rule(
            "U",
            "; sh:layer 3",
            "{ ?b :result ?a } WHERE { ?a :step ?b }",
        ),
        // Whatever is said about the reifier of a temporary fact goes with it.
        rule(
            "V",
            "; sh:layer 1",
            "{ ?r :note 1 . :a :other ?b } WHERE { ?r rdf:reifies <<( :a :step ?b )>> }",
        ),
        // A fact of the input is none, and neither are facts that somebody marks as not so.
        temporary("W", "; sh:layer 2", ":a :p ?b", ":a :p ?b").replace("_:r", ":w"),
        rule(
            "X",
            "",
            "{ :x :y :z . :x2 rdf:reifies <<( :x :y :z )>> . :x2 sh:tempTriple false } WHERE {}",
        ),
    ];
    let files = Files::new(":a :p :b .", &rules.concat());
    for options in EVERYWHERE {
        let found = files.inferred(options);
        let kept = [
            "b result a",
            "a other b",
            "x y z",
            "x2 sh:tempTriple \"false\"",
            "w sh:tempTriple \"true\"",
        ];
        let mut expected = set(&kept);
        expected.retain(|_| true);
        assert_eq!(found, expected, "{options}");
        let (all, errors) = files.all(options);
        assert!(!all.iter().any(|line| line.contains("step")), "{all:?}");
        assert!(
            errors.contains(&format!("inferred={}", all.len()))
                || options.contains("rdfs")
                || options.contains("owl2"),
            "{errors}"
        );
    }
}

#[test]
fn triple_rules_can_mark_facts_as_temporary() {
    let rules = ":S sh:targetSubjectsOf :p ; sh:rule
        [ a sh:TripleRule ; sh:predicate :step ; sh:object :b ] ,
        [ a sh:TripleRule ; sh:subject :r ; sh:predicate rdf:reifies ;
          sh:object <<( :a :step :b )>> ] ,
        [ a sh:TripleRule ; sh:subject :r ; sh:predicate sh:tempTriple ; sh:object true ] ,
        [ a sh:TripleRule ; sh:layer 1 ; sh:predicate :done ;
          sh:object [ shnex:pathValues :step ] ] .";
    let files = Files::new(":a :p 1 . :c :p 1 .", rules);
    let expected = set(&["a done b", "c done b", "c step b"]);
    for options in EVERYWHERE {
        assert_eq!(files.inferred(options), expected, "{options}");
    }
}

#[test]
fn a_predicate_that_only_the_data_has_can_mark_facts() {
    let head = "{ :a :step :b . :r rdf:reifies <<( :a :step :b )>> . :r ?mark true }";
    let rules = [
        rule("T", "", &format!("{head} WHERE {{ :a :mark ?mark }}")),
        rule("U", "", "{ :a :done ?b } WHERE { :a :step ?b }"),
    ]
    .concat();
    let files = Files::new(":a :mark sh:tempTriple .", &rules);
    assert_eq!(files.inferred("--rules none"), set(&["a done b"]));
    let files = Files::new(":a :mark :other .", &rules);
    let (all, _) = files.all("--rules none");
    assert_eq!(all.len(), 4, "{all:?}");
    // The rule can also calculate it, or find it in a triple term.
    let bound = "BIND(IRI('http://www.w3.org/ns/shacl#tempTriple') AS ?mark) FILTER(BOUND(?mark))";
    let opened =
        ":a :mark ?t FILTER(isTRIPLE(?t)) BIND(PREDICATE(?t) AS ?mark) FILTER(BOUND(?mark))";
    for body in [bound, opened, ":a :mark <<( ?s ?mark ?o )>>"] {
        let rules = rule("T", "", &format!("{head} WHERE {{ {body} }}"));
        let files = Files::new(":a :mark <<( :x sh:tempTriple :y )>> .", &rules);
        assert_eq!(files.inferred("--rules none"), set(&[]), "{body}");
    }
}

#[test]
fn named_rules_do_not_keep_what_followed_from_temporary_facts() {
    let data = ":a :p :b . :step rdfs:subPropertyOf :next ; rdfs:range :Found .
        :area rdfs:domain :Measured . :s a :Rectangle ; :width 2 ; :height 3 .";
    let rules = [
        AREA,
        &temporary("T", "", ":a :step ?b", ":a :p ?b"),
        // The rules see what the named rules conclude from a temporary fact.
        &rule("U", "", "{ ?b :result ?a } WHERE { ?a :next ?b }"),
        &rule(
            "V",
            "; sh:expectedPredicate :area",
            "{ ?a :measured true } WHERE { ?a a :Measured }",
        ),
    ]
    .concat();
    let files = Files::new(data, &rules);
    for options in [
        "--rules rdfs",
        "--rules owl2-rl",
        "--rules owl2-rl --max-memory 1",
    ] {
        let (all, _) = files.all(options);
        let found = |word: &str| all.iter().any(|line| line.contains(word));
        for word in ["b result a", "s measured \"true\""] {
            assert!(found(word), "{options}: {word}: {all:?}");
        }
        for word in [
            "b rdf:type Found",
            "a next b",
            "s rdf:type Measured",
            "s area",
        ] {
            assert!(!found(word), "{options}: {word}: {all:?}");
        }
    }
}

#[test]
fn contradictions_with_temporary_facts_are_no_findings() {
    let data = ":a :p :b . :a a :A . :A owl:disjointWith :B .";
    let mark = temporary("T", "", ":a a :B", ":a :p :b");
    let files = Files::new(data, &mark);
    let (_, errors) = files.all("--rules owl2-rl");
    assert!(!errors.contains("disjoint"), "{errors}");
    for (args, status) in [("--strict", 0), ("", 0)] {
        let args = format!("data.ttl --shapes rules.ttl --rules owl2-rl {args}");
        let output = files.run(&args);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(status), "{args}: {errors}");
    }
    // The same without the mark is one.
    let files = Files::new(data, &rule("T", "", "{ :a a :B } WHERE { :a :p :b }"));
    let output = files.run("data.ttl --shapes rules.ttl --rules owl2-rl --strict");
    assert_ne!(output.status.code(), Some(0));
}

#[test]
fn a_false_conclusion_is_a_finding_unless_it_is_temporary() {
    let data = ":a :p xsd:boolean .";
    let body = ":a :p ?l";
    let fact = "?l rdf:type xsd:integer";
    let plain = rule("T", "", &format!("{{ {fact} }} WHERE {{ {body} }}"));
    // A layer with expected facts, so this one also runs on a draft.
    let expects = rule(
        "U",
        "; sh:expectedPredicate :area",
        "{ ?a :r ?b } WHERE { ?a :area ?b }",
    );
    let expects = format!("{AREA}{expects}");
    for (rules, is_found) in [
        (plain.clone(), true),
        (format!("{plain}{expects}"), true),
        (temporary("T", "", fact, body), false),
    ] {
        let files = Files::new(data, &rules);
        let output = files.run("data.ttl rules.ttl --rules rdfs");
        let (errors, text) = (
            String::from_utf8(output.stderr).unwrap(),
            String::from_utf8(output.stdout).unwrap(),
        );
        assert_eq!(
            text.contains("DatatypeUsedAsValue"),
            is_found,
            "{rules}: {errors}"
        );
        assert!(!errors.contains("no SHACL rule"), "{errors}");
    }
}

#[test]
fn equal_terms_need_a_reason_that_stays() {
    let same = temporary("T", "", ":a owl:sameAs :b", ":a :p :b");
    let copy = rule("U", "", "{ ?x :q 1 } WHERE { ?x :p ?y }");
    let files = Files::new(":a :p :b .", &[same, copy].concat());
    let args = "data.ttl --shapes rules.ttl --rules owl2-rl";
    let output = files.run(args);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_ne!(output.status.code(), Some(0));
    assert!(errors.contains("make two terms equal"), "{errors}");
    // They are equal anyway here, and a fact with the other name is the same fact.
    let mark = temporary("T", "", ":a :step ?y", ":a :p ?y");
    let rest = rule("U", "", "{ ?x :q ?y } WHERE { ?x :step ?y }");
    let files = Files::new(":a :p :c ; owl:sameAs :b .", &[mark, rest].concat());
    let (all, _) = files.all("--rules owl2-rl");
    assert!(all.contains("a q c"), "{all:?}");
    assert!(!all.iter().any(|line| line.contains("step")), "{all:?}");
}

#[test]
fn a_function_that_fails_ends_the_run() {
    let of = |object: &str| {
        format!(
            ":S sh:targetSubjectsOf :p ; sh:rule [ a sh:TripleRule ; sh:predicate :q ;
            sh:object {object} ] ."
        )
    };
    let p = "[ shnex:pathValues :p ]";
    for (object, reason) in [
        (format!("[ sparql:plus ( {p} 1 ) ]"), "several"),
        (format!("[ sparql:ucase ( {p} ) ]"), "several"),
        (
            format!("[ sparql:abs [ shnex:if [ shnex:exists {p} ] ; shnex:then {p} ] ]"),
            "several",
        ),
        (
            "[ sparql:abs [ shnex:pathValues :text ] ]".to_owned(),
            "no result",
        ),
        ("[ sparql:divide ( 1 0 ) ]".to_owned(), "no result"),
    ] {
        let files = Files::new(":a :p 1 , 2 ; :text \"x\" .", &of(&object));
        let errors = files.failure();
        assert!(errors.contains(reason), "{object}: {errors}");
        assert!(errors.contains("<http://e.org/a>"), "{object}: {errors}");
        assert!(errors.contains("http://www.w3.org/ns/sparql#"), "{errors}");
    }
    // The same node in two ways is one node, but a list has it twice.
    let twice = "[ shnex:pathValues [ sh:alternativePath ( :p :r ) ] ]";
    let files = Files::new(":a :p 1 ; :r 1 .", &of(&format!("[ sparql:abs {twice} ]")));
    assert_eq!(files.inferred("--rules none"), set(&["a q \"1\""]));
    let list = format!("[ sparql:abs [ shnex:concat ( {p} [ shnex:pathValues :r ] ) ] ]");
    let files = Files::new(":a :p 1 ; :r 1 .", &of(&list));
    assert!(files.failure().contains("several"));
    // So has one that is written out, in the branch that is taken.
    let branch = |then: &str| {
        let condition = "[ shnex:exists [ shnex:pathValues :p ] ]";
        format!(
            "[ sparql:ucase ( [ shnex:if {condition} ; shnex:then {then} ; shnex:else \"y\" ] ) ]"
        )
    };
    let text = "[ shnex:pathValues :text ]";
    let twice = "( \"x\" \"x\" )";
    for then in [
        twice.to_owned(),
        format!("[ shnex:concat ( {text} {twice} ) ]"),
        format!("[ shnex:if [ shnex:exists {text} ] ; shnex:else {twice} ]"),
    ] {
        let files = Files::new(":a :p 1 .", &of(&branch(&then)));
        let errors = files.failure();
        assert!(errors.contains("several"), "{then}: {errors}");
    }
    let once = format!("[ shnex:distinct {twice} ]");
    let files = Files::new(":a :p 1 .", &of(&branch(&once)));
    assert_eq!(files.inferred("--rules none"), set(&["a q \"X\""]));
    // Here `:b` has no `:r`, and the other branch.
    let other = format!(
        "[ sparql:ucase ( [ shnex:if [ shnex:exists [ shnex:pathValues :r ] ] ;
            shnex:then {twice} ; shnex:else \"y\" ] ) ]"
    );
    let files = Files::new(":b :p 1 .", &of(&other));
    assert_eq!(files.inferred("--rules none"), set(&["b q \"Y\""]));
    // A branch that is not evaluated cannot fail.
    let safe = format!(
        "[ shnex:if [ sparql:isNumeric {p} ] ; shnex:then [ sparql:abs {p} ] ; shnex:else {p} ]"
    );
    let files = Files::new(":a :p -1 . :b :p \"x\" .", &of(&safe));
    let expected = set(&["a q \"1\"", "b q \"x\""]);
    assert_eq!(files.inferred("--rules none"), expected);
}

#[test]
fn a_check_sees_the_result_without_them() {
    let rules = [
        AREA,
        &rule(
            "Small",
            "; sh:expectedPredicate :area",
            "{ ?x :small true } WHERE { ?x :area ?a FILTER(?a < 100) }",
        ),
        &temporary("T", "", "?x :step 1", "?x a :Rectangle"),
    ]
    .concat();
    let checks = "<http://e.org/checks> a sh:ShapesGraph ; sh:entailment sh:RulesEntailment .
        :Check sh:targetClass :Rectangle ; sh:property [ sh:path :step ; sh:maxCount 0 ] ,
            [ sh:path :small ; sh:minCount 1 ] .";
    let files = Files::new(":s a :Rectangle .", &rules.replace(AREA, ""));
    files.add("checks.ttl", checks);
    let output = files.run("check data.ttl --shapes rules.ttl --shapes checks.ttl --rules none");
    let errors = String::from_utf8(output.stderr).unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains("step"), "{text} {errors}");
    assert!(
        text.contains("small") || errors.contains("small"),
        "{text} {errors}"
    );
}

#[test]
fn shapes_for_inferred_facts_see_what_stays() {
    // The rules are among the inputs, and so are the shapes that check them.
    let rules = [
        temporary("T", "", "?x :step 1", "?x a :Rectangle"),
        rule(
            "U",
            "; sh:layer 1",
            "{ ?x :small true } WHERE { ?x :step 1 }",
        ),
        ":Check sh:targetClass :Rectangle ; sh:property [ sh:path :step ; sh:maxCount 0 ] ,
            [ sh:path :small ; sh:maxCount 0 ] ."
            .to_owned(),
    ];
    let files = Files::new(":s a :Rectangle .", &rules.concat());
    for options in EVERYWHERE {
        let output = files.run(&format!(
            "data.ttl rules.ttl --shapes-on inferred --emit inferred --metadata-output report.ttl {options}"
        ));
        let errors = String::from_utf8(output.stderr).unwrap();
        let text = std::fs::read_to_string(files.path().join("report.ttl")).unwrap();
        let of = |path: &str| {
            text.matches(&format!("resultPath> <http://e.org/{path}>"))
                .count()
        };
        assert_eq!(
            [of("step"), of("small")],
            [0, 1],
            "{options}: {errors} {text}"
        );
    }
}

#[test]
fn what_is_not_supported_is_refused() {
    let expects = rule(
        "R",
        "; sh:expectedPredicate :p",
        "{ ?a :q ?b } WHERE { ?a :p ?b }",
    );
    for (shape, part) in [
        (
            ":S sh:targetNode :a ; sh:path :p ; sh:values [ sparql:rand () ] .",
            "rand",
        ),
        (
            ":S sh:targetNode :a ; sh:path :p ; sh:values [ sparql:abs ( 1 2 ) ] .",
            "arguments",
        ),
        (
            ":S sh:targetNode :a ; sh:path :p ; sh:values 1 , 2 .",
            "only one value",
        ),
        (":S sh:target [ ] ; sh:path :p ; sh:values 1 .", "sh:target"),
        (
            ":P sh:targetNode :a ; sh:path :c ; sh:values :b ; sh:property :S .
             :S sh:path :p ; sh:values 1 .",
            "sh:values",
        ),
        (
            ":S sh:path :p ; sh:values 1 . :P sh:property :S ; sh:node :P .",
            "itself",
        ),
        (
            ":P sh:memberShape :S . :S sh:path :p ; sh:values 1 .",
            "memberShape",
        ),
        (
            ":S sh:targetNode :a ; sh:path :p ; sh:values [ shnex:pathValues :p ] .",
            "cannot read <http://e.org/p> yet",
        ),
    ] {
        let files = Files::new(":a :c :b .", &[shape, &expects].concat());
        let errors = files.refusal();
        assert!(errors.contains(part), "{shape}: {errors}");
    }
    let literal = rule(
        "R",
        "; sh:expectedPredicate 1",
        "{ ?a :q ?b } WHERE { ?a :p ?b }",
    );
    let errors = Files::new("", &literal).refusal();
    assert!(
        errors.contains("sh:expectedPredicate needs an IRI"),
        "{errors}"
    );
    // The language of these rules has neither.
    let mark = temporary("R", "", ":a :step ?b", ":a :p ?b");
    for (rules, part) in [(&expects, "sh:expectedPredicate"), (&mark, "sh:tempTriple")] {
        let set = ":Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :R . ";
        let errors = Files::new("", &[set, rules].concat()).refusal();
        assert!(errors.contains(part), "{errors}");
    }
}
