//! SHACL rules in steps. Each step has only its own constants and checks only what it asks about,
//! but a term is the same one in all of them.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    fs,
    process::{Command, Stdio},
};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
:G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] ,
    [ sh:prefix \"xsd\" ; sh:namespace \"http://www.w3.org/2001/XMLSchema#\" ] .
";
const HAS_P: &str = "[ sh:property [ sh:path :p ; sh:minCount 1 ] ]";

/// A rule for the subjects of `:p`. Its condition gives it a step of its own.
fn step(order: usize, condition: &str, query: &str) -> String {
    format!(
        ":R{order} sh:targetSubjectsOf :p ; sh:rule [ a sh:SPARQLRule ; sh:order {order} ;
            sh:condition {condition} ; sh:construct \"\"\"CONSTRUCT {query}\"\"\" ] .\n"
    )
}
/// All lines of the output, which are the same whatever the workers and the memory.
fn lines(data: &str, rules: &str, options: &str) -> BTreeSet<String> {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("data.ttl", data), ("rules.ttl", rules)] {
        fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    let run = |more: &str| {
        let args = format!(
            "data.ttl --shapes rules.ttl --rules none --no-provenance --no-distribution
                --emit inferred {options} {more}"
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
        // Each run gives its results new names, and says when it was.
        let lines = text.lines().filter(|line| !line.contains("#dateTime"));
        let known = |word: &str| !word.starts_with("<urn:uuid:");
        let lines = lines.map(|line| {
            let words: Vec<_> = line.split(' ').filter(|word| known(word)).collect();
            words.join(" ")
        });
        lines.collect::<BTreeSet<_>>()
    };
    let all = run("--workers 1");
    for more in [
        "--workers 8",
        "--workers 1 --max-memory 1",
        "--workers 8 --max-memory 1",
    ] {
        assert_eq!(all, run(more), "{more}\n{rules}");
    }
    all
}
/// What the rules conclude, in short.
fn inferred(data: &str, rules: &str) -> BTreeSet<String> {
    let lines = lines(data, rules, "--no-metadata").into_iter();
    let short = |line: String| {
        let line = line.replace("<http://e.org/", ":").replace('>', "");
        line.trim_end_matches(" .").to_owned()
    };
    lines.map(short).collect()
}
fn set(all: &[&str]) -> BTreeSet<String> {
    all.iter().map(|one| (*one).to_owned()).collect()
}

#[test]
fn a_constant_is_the_same_term_in_every_step() {
    let data = ":a :p :b ; :in 01 , \"x\"@en , <<( :a :p 1 )>> .";
    // What one step concludes with a constant or calculates, a later one reads with a constant
    // that no other step has.
    let rules = [
        "{ $this :made 1 , \"y\"@en , <<( :a :q 2 )>> } { $this :p ?y }",
        "{ $this :made ?text , ?name , ?triple , ?sum } { $this :p ?y
            BIND(CONCAT(\"a\", \"b\") AS ?text) BIND(IRI(\"http://e.org/late\") AS ?name)
            BIND(TRIPLE($this, :p, :late) AS ?triple) BIND(1 + 1 AS ?sum) }",
        "{ $this :hit 1 } { $this :made 1 }",
        "{ $this :hit 2 } { $this :made \"y\"@en }",
        "{ $this :hit 3 } { $this :made <<( :a :q 2 )>> }",
        "{ $this :hit 4 } { $this :made \"ab\" }",
        "{ $this :hit 5 } { $this :made :late }",
        "{ $this :hit 6 } { $this :made <<( :a :p :late )>> }",
        "{ $this :hit 7 } { $this :made 2 }",
        "{ $this :hit 8 } { $this :in \"01\"^^xsd:integer }",
        "{ $this :hit 9 } { $this :in \"x\"@en }",
        "{ $this :hit 10 } { $this :in <<( :a :p 1 )>> }",
        // Other terms, though the numbers are equal.
        "{ $this :wrong 1 } { $this :in 1 }",
        "{ $this :wrong 2 } { $this :made \"01\"^^xsd:integer }",
        "{ $this :wrong 3 } { $this :made \"y\" }",
        "{ $this :equal 1 } { $this :in ?n FILTER(?n = 1) }",
    ];
    let rules = rules.iter().enumerate();
    let rules: String = rules.map(|(at, query)| step(at, HAS_P, query)).collect();
    let found = inferred(data, &rules);
    let hits: BTreeSet<_> = found
        .iter()
        .filter(|line| !line.contains(":made"))
        .cloned()
        .collect();
    let number = |n: usize| format!("\"{n}\"^^<http://www.w3.org/2001/XMLSchema#integer");
    let mut expected: BTreeSet<_> = (1..=10).map(|n| format!(":a :hit {}", number(n))).collect();
    expected.insert(format!(":a :equal {}", number(1)));
    assert_eq!(hits, expected);
    assert_eq!(found.len() - hits.len(), 7);
}

#[test]
fn a_layer_reads_constants_of_the_layers_before_it() {
    let layer = |number: usize, query: &str| {
        format!(
            ":L{number} a sh:SPARQLRule ; sh:layer {number} ;
                sh:construct \"\"\"CONSTRUCT {query}\"\"\" .\n"
        )
    };
    let rules = [
        layer(
            1,
            "{ ?x :q 1 ; :r ?made } { ?x :p ?y BIND(CONCAT(\"a\", \"b\") AS ?made) }",
        ),
        layer(2, "{ ?x :s :only } { ?x :q 1 ; :r \"ab\" }"),
        layer(
            3,
            "{ ?x :none ?y } { ?x :p ?y FILTER NOT EXISTS { ?x :s :only } }",
        ),
    ];
    assert_eq!(
        inferred(":a :p :b .", &rules.concat()),
        set(&[
            ":a :q \"1\"^^<http://www.w3.org/2001/XMLSchema#integer",
            ":a :r \"ab\"",
            ":a :s :only"
        ])
    );
}

#[test]
fn conditions_see_nodes_that_earlier_steps_have_made() {
    // `:new` gets its class, and so its first check, from a rule.
    let shapes = ":Late sh:targetClass :Made ; sh:rule [ a sh:SPARQLRule ; sh:order 2 ;
            sh:condition [ sh:node :Good ] ;
            sh:construct \"CONSTRUCT { $this :late 1 } { $this a :Made }\" ] .
        :Good sh:property [ sh:path :ok ; sh:hasValue true ; sh:node :Inner ] .
        :Inner sh:datatype xsd:boolean .
        :Off sh:targetClass :Made ; sh:rule [ a sh:SPARQLRule ; sh:order 3 ;
            sh:condition [ sh:deactivated true ; sh:property [ sh:path :none ; sh:minCount 1 ] ] ;
            sh:construct \"CONSTRUCT { $this :off 1 } { $this a :Made }\" ] .
        :Implicit a rdfs:Class , sh:NodeShape ; sh:rule [ a sh:SPARQLRule ; sh:order 4 ;
            sh:condition [ sh:property [ sh:path :late ; sh:minCount 1 ] ] ;
            sh:construct \"CONSTRUCT { $this :implicit 1 } { $this a :Implicit }\" ] .
        :Gone sh:deactivated true ; sh:targetClass :Made ; sh:rule [ a sh:SPARQLRule ;
            sh:order 6 ; sh:construct \"CONSTRUCT { $this :gone 1 } { $this a :Made }\" ] .\n";
    let first = step(
        1,
        HAS_P,
        "{ ?y a :Made , :Implicit ; :ok true . $this a :Made } { $this :p ?y }",
    );
    let found = inferred(":a :p :new .", &format!("{shapes}{first}"));
    let has = |line: &str| {
        let number = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer";
        found.contains(&format!("{line} {number}"))
    };
    for line in [":new :late", ":new :off", ":a :off", ":new :implicit"] {
        assert!(has(line), "{line}: {found:?}");
    }
    for line in [":a :late", ":a :implicit", ":new :gone", ":a :gone"] {
        assert!(!has(line), "{line}: {found:?}");
    }
}

#[test]
fn a_report_shows_the_constants_of_a_step() {
    let rules = [
        step(1, HAS_P, "{ $this :level 1 } { $this :p ?y }"),
        step(2, HAS_P, "{ $this :level 7 } { $this :level 1 }"),
        ":V sh:targetSubjectsOf :p ; sh:property [ sh:path :level ; sh:maxInclusive 5 ;
            sh:message \"The level is at most 5\" ] ; sh:not [ sh:property [ sh:path :level ;
            sh:hasValue 7 ] ] .
          :W sh:targetWhere [ sh:property [ sh:path :level ; sh:hasValue 7 ] ] ;
            sh:property [ sh:path :none ; sh:minCount 1 ; sh:message \"Found by a rule\" ] .\n"
            .to_owned(),
    ];
    let text: Vec<_> = lines(":a :p :b .", &rules.concat(), "--shapes-on inferred")
        .into_iter()
        .filter(|line| line.contains("shacl#value>") || line.contains("resultMessage"))
        .collect();
    let text = text.join("\n");
    assert!(
        text.contains("\"7\"^^<http://www.w3.org/2001/XMLSchema#integer>"),
        "{text}"
    );
    assert!(text.contains("The level is at most 5"), "{text}");
    assert!(text.contains("Found by a rule"), "{text}");
}
