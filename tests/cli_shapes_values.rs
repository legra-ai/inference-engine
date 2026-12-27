//! Shapes that calculate values with `sh:values` and `sh:defaultValue`, for checking data.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Output, Stdio},
};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
@prefix sparql: <http://www.w3.org/ns/sparql#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";
const SHACL: &str = "<http://www.w3.org/ns/shacl#";

fn run(shapes: &str, data: &str, args: &str) -> Output {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("shapes.ttl", shapes), ("data.ttl", data)] {
        write(folder.path(), name, text);
    }
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder.path())
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn write(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), format!("{PREFIXES}{text}")).unwrap();
}
/// The results as `focus value`, sorted, from the N-Quads of a run.
fn results(output: &Output) -> Vec<String> {
    let errors = String::from_utf8_lossy(&output.stderr);
    let is_good = matches!(output.status.code(), Some(0 | 1));
    assert!(is_good && !errors.contains("was used"), "{errors}");
    let text = String::from_utf8_lossy(&output.stdout);
    // The focus node and the value of each result.
    let mut found: BTreeMap<&str, [String; 2]> = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, ' ');
        let (subject, predicate) = (parts.next().unwrap(), parts.next().unwrap());
        let object = parts.next().unwrap().trim_end_matches(" .");
        let object = object.split(" <urn:").next().unwrap();
        let short = object.replace("http://e.org/", "");
        let place = match predicate.strip_prefix(SHACL) {
            Some("focusNode>") => 0,
            Some("value>") => 1,
            _ => continue,
        };
        found.entry(subject).or_default()[place] = short
            .split("^^")
            .next()
            .unwrap()
            .trim_matches(['<', '>', '"'])
            .to_owned();
    }
    let mut all: Vec<_> = found.into_values().map(|pair| pair.join(" ")).collect();
    all.sort();
    all
}
/// Both ways to give shapes have to find the same.
fn check(shapes: &str, data: &str) -> Vec<String> {
    let apart = results(&run(shapes, data, "check data.ttl --shapes shapes.ttl"));
    let together = results(&run(shapes, data, "check data.ttl shapes.ttl"));
    assert_eq!(apart, together, "{shapes}");
    apart
}

#[test]
fn calculated_values_count_with_those_of_the_data() {
    let data = ":a :p 1 , 2 . :b :q 7 , 8 . :c :p 7 . :R a :Dog . :Pup rdfs:subClassOf :Dog .
        :a :name \"A\" . :x a :Pup .";
    let nodes = "sh:targetNode :a , :b , :c ; sh:path :p ;";
    let cases: [(&str, &[&str]); 20] = [
        // Both are values, and a value of both is one.
        ("sh:values 3 ; sh:maxCount 1", &["a ", "c "]),
        ("sh:values 1 ; sh:maxCount 1", &["a ", "c "]),
        ("sh:values 7 ; sh:maxCount 1", &["a "]),
        ("sh:values 1 ; sh:in ( 1 2 7 )", &[]),
        ("sh:values 3 ; sh:in ( 1 2 7 )", &["a 3", "b 3", "c 3"]),
        (
            "sh:values ( 1 3 4 ) ; sh:maxInclusive 3",
            &["a 4", "b 4", "c 4", "c 7"],
        ),
        // No statement has these terms.
        ("sh:values :new ; sh:hasValue :new", &[]),
        ("sh:values :new ; sh:in ( 1 2 7 :new )", &[]),
        // Only a node without a value gets the default.
        ("sh:defaultValue 3 ; sh:in ( 1 2 7 )", &["b 3"]),
        ("sh:defaultValue 3 ; sh:minCount 1", &[]),
        (
            "sh:values 1 ; sh:defaultValue 3 ; sh:maxInclusive 2",
            &["c 7"],
        ),
        // They depend on the focus node.
        (
            "sh:values [ shnex:pathValues :q ] ; sh:maxInclusive 7",
            &["b 8"],
        ),
        (
            "sh:values [ shnex:pathValues :q ] ; sh:defaultValue 9 ; sh:maxInclusive 7",
            &["b 8"],
        ),
        (
            "sh:values [ sparql:strlen ( [ shnex:pathValues :name ] ) ] ; sh:hasValue 1",
            &["b ", "c "],
        ),
        (
            "sh:values [ shnex:if [ shnex:exists [ shnex:pathValues :q ] ] ;
                shnex:then :yes ; shnex:else :no ] ; sh:in ( 1 2 7 :yes )",
            &["a no", "c no"],
        ),
        // How many there are, which can be none.
        (
            "sh:values [ shnex:count [ shnex:pathValues :q ] ] ; sh:in ( 1 7 )",
            &["a 0", "a 2", "b 2", "c 0"],
        ),
        (
            "sh:values [ shnex:count [ shnex:instancesOf :Dog ] ] ; sh:maxExclusive 2",
            &["a 2", "b 2", "c 2", "c 7"],
        ),
        (
            "sh:values [ shnex:count [ shnex:instancesOf :Cat ] ] ; sh:maxInclusive 2",
            &["c 7"],
        ),
        // A node is on its own path, also one without a statement.
        (
            "sh:values [ shnex:pathValues [ sh:zeroOrMorePath :none ] ] ; sh:maxCount 1",
            &["a ", "c "],
        ),
        (
            "sh:values [ shnex:instancesOf :Dog ] ; sh:nodeKind sh:Literal",
            &["a R", "a x", "b R", "b x", "c R", "c x"],
        ),
    ];
    for (shape, expected) in cases {
        let found = check(&format!(":S {nodes} {shape} ."), data);
        assert_eq!(found, expected, "{shape}");
    }
}
/// `sh:values` with a path has to give what the same `sh:path` gives, also for a node in no
/// statement.
#[test]
fn a_path_gives_the_same_in_an_expression() {
    let paths = [
        ":p",
        "[ sh:zeroOrMorePath :p ]",
        "[ sh:oneOrMorePath :p ]",
        "[ sh:zeroOrOnePath :p ]",
        "[ sh:inversePath [ sh:zeroOrMorePath :p ] ]",
        "[ sh:inversePath [ sh:zeroOrOnePath :p ] ]",
        "( [ sh:zeroOrMorePath :p ] [ sh:zeroOrMorePath :q ] )",
        "( [ sh:zeroOrMorePath :p ] [ sh:zeroOrOnePath :q ] )",
        "( [ sh:zeroOrOnePath :p ] [ sh:zeroOrMorePath :q ] [ sh:zeroOrMorePath :p ] )",
        "( [ sh:zeroOrMorePath :p ] :q [ sh:zeroOrMorePath :p ] )",
        "[ sh:inversePath ( [ sh:zeroOrMorePath :p ] [ sh:zeroOrMorePath :q ] ) ]",
        "[ sh:alternativePath ( [ sh:zeroOrMorePath :p ] :q ) ]",
        "[ sh:zeroOrMorePath [ sh:zeroOrMorePath :p ] ]",
        "[ sh:oneOrMorePath [ sh:zeroOrMorePath :p ] ]",
        "[ sh:oneOrMorePath ( [ sh:zeroOrMorePath :p ] [ sh:zeroOrOnePath :q ] ) ]",
    ];
    let data = ":a :p :b . :b :p :c ; :q :d . :d :p :a ; :q :a .";
    let nodes = "sh:targetNode :a , :b , :lonely ; sh:in ( )";
    for path in paths {
        let expected = check(&format!(":S {nodes} ; sh:path {path} ."), data);
        let values = |rest: &str| {
            format!(":S {nodes} ; sh:path :v ; sh:values [ shnex:pathValues {path} {rest} ] .")
        };
        assert_eq!(check(&values(""), data), expected, "{path}");
        // From another node, which is the same for each focus node.
        let alone = format!(":S sh:targetNode :other ; sh:in ( ) ; sh:path {path} .");
        let alone = check(&alone, data).len();
        let found = check(&values("; shnex:focusNode :other"), data);
        assert_eq!(found.len(), 3 * alone, "{path} from another node");
    }
}
/// A query, or an expression of one, in place of a node expression.
#[test]
fn queries_calculate_values() {
    let data = ":a :p 1 ; :q 2 , 3 . :b :q 4 . :c :p 7 .";
    let nodes = "sh:targetNode :a , :b , :c ; sh:path :p ;";
    let of_q = "sh:select \"SELECT ?q { $this <http://e.org/q> ?q }\"";
    let cases: [(String, &[&str]); 8] = [
        (
            format!("sh:values [ {of_q} ] ; sh:in ( 1 2 7 )"),
            &["a 3", "b 4"],
        ),
        (
            format!(
                "sh:values [ {} ] ; sh:in ( 0 1 7 )",
                of_q.replace("SELECT ?q", "SELECT (SUM(?q) AS ?s)")
            ),
            &["a 5", "b 4"],
        ),
        (
            format!("sh:defaultValue [ {of_q} ] ; sh:in ( 1 7 )"),
            &["b 4"],
        ),
        (
            "sh:values [ sh:sparqlExpr \"STRLEN(STR($this))\" ] ; sh:in ( 1 7 )".into(),
            &["a 14", "b 14", "c 14"],
        ),
        (
            "sh:values [ sh:sparqlExpr \"EXISTS { $this <http://e.org/q> ?q }\" ] ;
                sh:in ( 1 7 false )"
                .into(),
            &["a true", "b true"],
        ),
        // An error is no value, and no failure.
        (
            "sh:values [ sh:sparqlExpr \"1 / 0\" ] ; sh:minCount 1".into(),
            &["b "],
        ),
        (
            "sh:values [ sh:sparqlExpr \"ex:x\" ; sh:prefixes :own ] ; sh:in ( 1 7 )".into(),
            &["a x", "b x", "c x"],
        ),
        // They read the data, and not what shapes calculate.
        (
            "sh:values [ sh:sparqlExpr \"EXISTS { $this <http://e.org/p> 9 }\" ] ; sh:in ( 1 7 )
                . :T sh:targetNode :a ; sh:path :p ; sh:values 9"
                .into(),
            &["a false", "b false", "c false"],
        ),
    ];
    let prefixes = ":own sh:declare [ sh:prefix \"ex\" ;
        sh:namespace \"http://e.org/\"^^<http://www.w3.org/2001/XMLSchema#anyURI> ] .";
    for (shape, expected) in cases {
        let found = check(&format!(":S {nodes} {shape} . {prefixes}"), data);
        assert_eq!(found, expected, "{shape}");
    }
}
#[test]
fn shapes_inside_others_calculate_too() {
    let data = ":a a :C ; :has :b . :b :p 1 . :c a :C ; :has :d .";
    let shape = |inner: &str| {
        format!(
            ":S sh:targetClass :C ; {inner} . :V sh:path :p ; sh:defaultValue 5 ; sh:maxInclusive 2 ."
        )
    };
    // It reports, and it decides.
    let reports = shape("sh:property [ sh:path :has ; sh:property :V ]");
    assert_eq!(check(&reports, data), ["d 5"]);
    let decides = shape("sh:property [ sh:path :has ; sh:node [ sh:property :V ] ]");
    assert_eq!(check(&decides, data), ["c d"]);
}
#[test]
fn an_expression_that_fails_ends_the_check() {
    let data = ":a :q 1 , 2 . :b :q 1 .";
    let double = "sh:values [ sparql:plus ( [ shnex:pathValues :q ] 1 ) ]";
    for (target, code) in [(":b", 0), (":a", 2)] {
        let shape = format!(":S sh:targetNode {target} ; sh:path :p ; {double} .");
        for args in [
            "check data.ttl --shapes shapes.ttl",
            "check data.ttl shapes.ttl",
        ] {
            let output = run(&shape, data, args);
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(code), "{errors}");
            if code == 2 {
                assert!(
                    errors.contains("sh:values fails for <http://e.org/a>"),
                    "{errors}"
                );
                assert!(errors.contains("here are several"), "{errors}");
            }
        }
    }
    // A default that nobody needs does not fail.
    let shape = ":S sh:targetNode :a ; sh:path :q ;
        sh:defaultValue [ sparql:plus ( \"a\" 1 ) ] .";
    assert_eq!(check(shape, data), [""; 0]);
    // Nor does one for a node that the shape is not used for.
    let shape = ":S sh:targetNode :a ; sh:targetNode :b ; sh:path :p ; sh:minCount 1 ;
        sh:condition [ sh:path :q ; sh:maxCount 1 ] ; ";
    assert_eq!(check(&format!("{shape} {double} ."), data), [""; 0]);
}
#[test]
fn what_cannot_be_calculated_yet_is_refused() {
    let part = "[ sparql:str ( [ shnex:pathValues :q ] ) ] ";
    let large = format!(
        "sh:path :p ; sh:values [ sparql:concat ( {} ) ]",
        part.repeat(14)
    );
    let cases = [
        // It is one expression, and not a way to write more of a query.
        (
            "sh:path :p ; sh:values [ sh:sparqlExpr \"1 AS ?a) (2\" ]",
            "the end of the expression",
        ),
        (
            "sh:path :p ; sh:values [ sh:select \"SELECT ?a ?b { ?a ?b 1 }\" ]",
            "names one variable",
        ),
        (
            "sh:path :p ; sh:values [ sh:select \"ASK { ?a ?b 1 }\" ]",
            "names one variable",
        ),
        (
            "sh:path :p ; sh:values [ sh:sparqlExpr \"1\" ; shnex:distinct :x ]",
            "distinct",
        ),
        (
            "sh:path :p ; sh:values [ shnex:distinct [ sh:sparqlExpr \"1\" ] ]",
            "sh:sparqlExpr is not supported yet",
        ),
        // An expression has no lines.
        (large.as_str(), "sh:values: more than"),
        (
            "sh:path [ sh:inversePath :p ] ; sh:values 1",
            "single property",
        ),
        ("sh:values 1", "single property"),
        // Another shape calculates what this one reads.
        (
            "sh:path :p ; sh:values [ shnex:pathValues :r ] .
             :T sh:targetNode :a ; sh:path :r ; sh:values 1",
            "not supported yet",
        ),
    ];
    for (shape, reason) in cases {
        let shape = format!(":S sh:targetNode :a ; {shape} .");
        let output = run(&shape, ":a :q 1 .", "check data.ttl --shapes shapes.ttl");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{shape}: {errors}");
        assert!(errors.contains(reason), "{shape}: {errors}");
    }
}
