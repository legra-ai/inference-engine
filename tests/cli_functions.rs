//! Functions of SPARQL in every place that has expressions.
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
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
:G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] .
";
const DATA: &str = ":a :p \"abc\" . :b :p \"abc\" .";
const MD5: &str = "\"900150983cd24fb0d6963f7d28e17f72\"";

struct Files(TempDir);
impl Files {
    fn new(data: &str, rules: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, text: String| {
            std::fs::write(folder.path().join(name), text).unwrap();
        };
        write("data.ttl", format!("{PREFIXES}{data}"));
        write("rules.ttl", format!("{PREFIXES}{rules}"));
        write("rules.srl", format!("PREFIX : <http://e.org/> {rules}"));
        Self(folder)
    }
    fn run(&self, args: &str) -> Output {
        Self::command(self.0.path(), args)
    }
    fn command(folder: &Path, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(folder)
            .args(args.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// The inferred facts with these properties, as subject, property and object.
    fn inferred(&self, args: &str, properties: &[&str]) -> BTreeSet<[String; 3]> {
        let output = self.run(&format!("data.ttl {args} --emit inferred --no-metadata"));
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{args}: {errors}");
        let text = String::from_utf8(output.stdout).unwrap();
        let mut facts = BTreeSet::new();
        for line in text.lines() {
            let line = line.replace("http://e.org/", ":");
            let mut parts = line.strip_suffix(" .").unwrap().splitn(3, ' ');
            let fact = [(); 3].map(|()| parts.next().unwrap().replace(['<', '>'], ""));
            if properties.contains(&fact[1].as_str()) {
                facts.insert(fact);
            }
        }
        facts
    }
}
fn shape(body: &str) -> String {
    format!(":S sh:targetNode :a , :b ; sh:rule [ a sh:SPARQLRule ; sh:construct \"{body}\" ] .")
}
/// Rules that become rules, and one that is evaluated.
const PATTERNS: [&str; 2] = ["$this :p ?x", "$this :p ?x OPTIONAL { $this :none ?y }"];

#[test]
fn queries_of_rules_have_hashes() {
    for pattern in PATTERNS {
        let query = format!("CONSTRUCT {{ $this :h ?h }} {{ {pattern} BIND(MD5(?x) AS ?h) }}");
        let files = Files::new(DATA, &shape(&query));
        let found = files.inferred("--shapes rules.ttl", &[":h"]);
        let hash = |subject: &str| [subject, ":h", MD5].map(str::to_owned);
        assert_eq!(found, [hash(":a"), hash(":b")].into(), "{pattern}");
    }
}
/// One time, wherever a rule asks for it.
#[test]
fn now_is_the_same_everywhere_in_a_run() {
    let mut rules = String::from(":S sh:targetNode :a , :b .");
    for (number, pattern) in PATTERNS.iter().enumerate() {
        rules += &format!(
            ":S sh:rule [ a sh:SPARQLRule ; sh:order {number} ; sh:construct \
             \"CONSTRUCT {{ $this :n{number} ?n }} {{ {pattern} BIND(NOW() AS ?n) }}\" ] . "
        );
    }
    rules += ":S sh:rule [ a sh:TripleRule ; sh:subject sh:this ; sh:predicate :n2 ;
        sh:object [ sparql:now () ] ] .";
    let files = Files::new(DATA, &rules);
    let found = files.inferred("--shapes rules.ttl", &[":n0", ":n1", ":n2"]);
    assert_eq!(found.len(), 6, "{found:?}");
    let times: BTreeSet<_> = found.iter().map(|[_, _, time]| time).collect();
    assert_eq!(times.len(), 1, "{times:?}");
    assert!(times.iter().all(|time| time.ends_with("#dateTime")));

    let rules = "RULE { ?x :n ?n } WHERE { ?x :p ?v SET(?n := NOW()) }
        RULE { ?x :m ?n } WHERE { ?x :n ?v FILTER(?v = NOW()) SET(?n := NOW()) }";
    let files = Files::new(DATA, rules);
    let found = files.inferred("--rules rules.srl", &[":n", ":m"]);
    assert_eq!(found.len(), 4, "{found:?}");
    let times: BTreeSet<_> = found.iter().map(|[_, _, time]| time).collect();
    assert_eq!(times.len(), 1, "{times:?}");
}
#[test]
fn a_text_has_a_blank_node_for_each_solution() {
    let is_one_each = |found: &BTreeSet<[String; 3]>, context: &str| {
        assert_eq!(found.len(), 4, "{context}: {found:?}");
        let nodes: BTreeSet<_> = found.iter().map(|[from, _, to]| (from, to)).collect();
        assert_eq!(nodes.len(), 2, "{context}: {nodes:?}");
        let nodes: BTreeSet<_> = nodes.iter().map(|(_, to)| to).collect();
        assert_eq!(nodes.len(), 2, "{context}: {nodes:?}");
        assert!(nodes.iter().all(|node| node.starts_with("_:")));
    };
    for pattern in PATTERNS {
        let query = format!(
            "CONSTRUCT {{ $this :m ?m ; :n ?n }} \
             {{ {pattern} BIND(BNODE(?x) AS ?m) BIND(BNODE('abc') AS ?n) }}"
        );
        let files = Files::new(DATA, &shape(&query));
        for args in ["", " --workers 1 --max-memory 1"] {
            let args = format!("--shapes rules.ttl{args}");
            is_one_each(&files.inferred(&args, &[":m", ":n"]), pattern);
        }
    }
    let rules = "RULE { ?x :m ?m ; :n ?n } WHERE { ?x :p ?v SET(?m := BNODE(?v))
        SET(?n := BNODE('abc')) }";
    let files = Files::new(DATA, rules);
    is_one_each(&files.inferred("--rules rules.srl", &[":m", ":n"]), "SRL");
}
/// SPARQL 1.2, 17.4.2.2.
#[test]
fn values_can_be_the_same_where_equality_is_false() {
    let data = ":a :p 1 .";
    let nan = |datatype: &str| format!("\"NaN\"^^xsd:{datatype}");
    let [double, float] = ["double", "float"].map(nan);
    let holds = |one: &str, other: &str| {
        let rules = format!(
            ":S sh:targetNode :a ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
             sh:predicate :is ; sh:object [ sparql:sameValue ( {one} {other} ) ] ] ."
        );
        let files = Files::new(data, &rules);
        let output = files.run("data.ttl --shapes rules.ttl --emit inferred --no-metadata");
        let text = String::from_utf8(output.stdout).unwrap();
        match output.status.code() {
            Some(0) if text.contains("\"true\"") => "true",
            Some(0) if text.contains("\"false\"") => "false",
            Some(0) => panic!("{one} {other}: {text}"),
            _ => {
                let errors = String::from_utf8_lossy(&output.stderr);
                assert!(errors.contains("no result"), "{one} {other}: {errors}");
                "error"
            }
        }
    };
    let triple = |object: &str| format!("<<( :s :p {object} )>>");
    let unknown = |text: &str| format!("\"{text}\"^^:roman");
    for (one, other, expected) in [
        (double.clone(), double.clone(), "true"),
        (double.clone(), float.clone(), "true"),
        (float.clone(), double.clone(), "true"),
        (float.clone(), float.clone(), "true"),
        ("1e10".to_owned(), double.clone(), "false"),
        (double.clone(), ":a".to_owned(), "false"),
        ("1".to_owned(), "1.0".to_owned(), "true"),
        ("1".to_owned(), "2".to_owned(), "false"),
        (":a".to_owned(), ":a".to_owned(), "true"),
        (triple("123"), triple("123.0"), "true"),
        (triple(&double), triple(&float), "true"),
        (triple(&double), triple("1"), "false"),
        (triple("1"), "1".to_owned(), "false"),
        // The same term, whatever it means.
        (unknown("iiii"), unknown("iiii"), "true"),
        (unknown("iiii"), unknown("iv"), "error"),
        (triple(&unknown("iiii")), triple(&unknown("iv")), "error"),
        ("\"x\"^^xsd:integer".to_owned(), "1".to_owned(), "error"),
        ("\"x\"^^xsd:integer".to_owned(), ":a".to_owned(), "false"),
    ] {
        assert_eq!(holds(&one, &other), expected, "{one} {other}");
    }
}
#[test]
fn what_stays_refused_is_not_supported() {
    let query = |call: &str| {
        let text = "CONSTRUCT { $this :q ?y } { $this :p ?x BIND(CALL AS ?y) }";
        shape(&text.replace("CALL", call))
    };
    let rule = |call: &str| format!("RULE {{ ?x :q ?y }} WHERE {{ ?x :p ?v SET(?y := {call}) }}");
    for (args, rules, text) in [
        (
            "--shapes rules.ttl",
            query("RAND()"),
            "RAND is not supported",
        ),
        (
            "--shapes rules.ttl",
            query("sameValue(?x, 1)"),
            "sameValue is not supported in expressions; use = instead",
        ),
        (
            "--rules rules.srl",
            rule("MD5(?v)"),
            "MD5 is not supported in rules of SPARQL RL",
        ),
        (
            "--rules rules.srl",
            rule("RAND()"),
            "RAND is not supported in rules of SPARQL RL",
        ),
    ] {
        let files = Files::new(DATA, &rules);
        let output = files.run(&format!("data.ttl {args}"));
        let errors = String::from_utf8_lossy(&output.stderr);
        // As a rule file with any other error, and as shapes with one.
        let status = if args.starts_with("--rules") { 1 } else { 2 };
        assert_eq!(output.status.code(), Some(status), "{rules}: {errors}");
        assert!(errors.contains(text), "{rules}: {errors}");
    }
}
/// The hashes are those that `openssl dgst` gives for the text `abc`.
#[test]
fn node_expressions_have_the_same_functions() {
    let rule = |expression: &str| {
        format!(
            ":S sh:targetNode :a , :b ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
             sh:predicate :r ; sh:object {expression} ] ."
        )
    };
    for (name, first, last) in [
        ("md5", "90015098", "28e17f72"),
        ("sha1", "a9993e36", "9cd0d89d"),
        ("sha256", "ba7816bf", "f20015ad"),
        ("sha384", "cb00753f", "58baeca134c825a7"),
        ("sha512", "ddaf35a1", "a54ca49f"),
    ] {
        let rules = rule(&format!("[ sparql:{name} ( [ shnex:pathValues :p ] ) ]"));
        let found = Files::new(DATA, &rules).inferred("--shapes rules.ttl", &[":r"]);
        assert_eq!(found.len(), 2, "{name}");
        for [_, _, hash] in found {
            let hash = hash.trim_matches('"');
            assert!(
                hash.starts_with(first) && hash.ends_with(last),
                "{name}: {hash}"
            );
        }
    }
    // A text gives a node for each target node.
    let rules = rule("[ sparql:bnode ( [ shnex:pathValues :p ] ) ]");
    let found = Files::new(DATA, &rules).inferred("--shapes rules.ttl", &[":r"]);
    let nodes: BTreeSet<_> = found.iter().map(|[_, _, node]| node).collect();
    assert!(nodes.len() == 2 && nodes.iter().all(|node| node.starts_with("_:")));
}
#[test]
fn queries_of_shapes_have_the_same_functions() {
    let data = format!("{DATA} :c :p \"other\" .");
    let shapes = format!(
        ":S sh:targetSubjectsOf :p ; sh:sparql [ sh:select \"\"\"SELECT $this {{
             $this :p ?x BIND (NOW() AS ?now) BIND (BNODE(?x) AS ?one) BIND (BNODE(?x) AS ?other)
             FILTER (MD5(?x) != {MD5} && ?now = NOW() && ?one = ?other) }}\"\"\" ] ."
    );
    let files = Files::new(&data, &shapes);
    let output = files.run("check data.ttl --shapes rules.ttl");
    let text = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let named = |node: &str| text.contains(&format!("http://e.org/{node}>"));
    assert!(named("c") && !named("a") && !named("b"), "{text}");
}
