//! What the command does without options: everything about the input's own terms.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Output, Stdio},
};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

fn run(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .arg("--no-metadata")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_owned();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    // A command that refuses its input stops reading it.
    drop(writer.join().unwrap());
    output
}
fn succeed(args: &[&str], input: &str) -> (BTreeSet<String>, String) {
    let output = run(args, input);
    let messages = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{messages}");
    let text = String::from_utf8(output.stdout).unwrap();
    let quads: BTreeSet<_> = text.lines().map(str::to_owned).collect();
    assert_eq!(quads.len(), text.lines().count(), "no duplicates");
    (quads, messages)
}

/// Pseudo-random choices, the same in every run.
struct Choices(u64);
impl Choices {
    fn pick<'a>(&mut self, options: &'a [String]) -> &'a str {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        &options[usize::try_from(self.0 >> 33).unwrap() % options.len()]
    }
}

/// Many small graphs about a few names, vocabulary terms and datatypes.
fn graphs(count: usize) -> String {
    let iris = |base: &str, names: &str| -> Vec<String> {
        let names = names.split(' ');
        names.map(|name| format!("<{base}{name}>")).collect()
    };
    let names = iris("urn:", "a b c p q");
    let classes = [
        names.clone(),
        iris(RDFS, "Literal Class Datatype Resource Container"),
        iris(RDF, "Property List"),
        iris(
            XSD,
            "string byte integer unsignedByte nonPositiveInteger nonNegativeInteger date \
             dateTime token double",
        ),
    ]
    .concat();
    let vocabulary = [
        iris(RDF, "type type type _1 _7"),
        iris(
            RDFS,
            "subClassOf subClassOf subPropertyOf domain range member",
        ),
    ]
    .concat();
    let mut objects = [classes.clone(), vocabulary.clone()].concat();
    for (text, datatype) in [
        ("0", "integer"),
        ("7", "byte"),
        ("300", "byte"),
        ("abc", "integer"),
        ("2020-01-01", "date"),
        ("a", "token"),
        ("1", "double"),
    ] {
        objects.push(format!("\"{text}\"^^<{XSD}{datatype}>"));
    }
    objects.push("\"a\"@en".to_owned());
    objects.push("\"1\"^^<urn:own>".to_owned());
    objects.push(format!("<<( <urn:a> <urn:p> \"5\"^^<{XSD}short> )>>"));
    let subjects = [
        names.clone(),
        names.clone(),
        classes.clone(),
        vocabulary.clone(),
    ]
    .concat();
    let predicates = [vocabulary, iris("urn:", "p q")].concat();
    let mut choices = Choices(0x2545_f491_4f6c_dd1d);
    let mut quads = String::new();
    for graph in 0..count {
        for _ in 0..2 + graph % 5 {
            let subject = choices.pick(&subjects);
            let predicate = choices.pick(&predicates);
            let object = choices.pick(if predicate.contains("rdf-schema#") {
                &classes
            } else {
                &objects
            });
            quads += &format!("{subject} {predicate} {object} <urn:g{graph}> .\n");
        }
    }
    quads
}

/// The default output is the complete closure without what holds in every graph.
#[test]
fn the_default_leaves_out_only_what_holds_in_every_graph() {
    // The complete closure of a graph has this many triples whatever it says.
    let (axioms, _) = succeed(&["--include-axioms", "--emit", "inferred"], "");
    let axioms: BTreeSet<_> = axioms
        .iter()
        .map(|quad| quad.strip_suffix(" .").unwrap().to_owned())
        .collect();
    let input = graphs(60);
    let (all, all_messages) = succeed(&["--include-axioms"], &input);
    let (default, messages) = succeed(&[], &input);
    let asserted: BTreeSet<_> = input.lines().collect();
    let expected: BTreeSet<_> = all
        .into_iter()
        .filter(|quad| {
            let (triple, _) = quad.rsplit_once(" <urn:g").unwrap();
            // Every container property has the axioms of the first.
            let first = triple.replace(&format!("{RDF}_7>"), &format!("{RDF}_1>"));
            let axiom = axioms.contains(&first) && !(triple.contains("#_1>") && first != triple);
            asserted.contains(quad.as_str()) || !(axiom || triple.contains("_:"))
        })
        .collect();
    let extra: Vec<_> = default.difference(&expected).take(10).collect();
    // A graph that says something about every datatype gets it for those it names.
    let unnamed = |quad: &str| {
        let (triple, graph) = quad.rsplit_once(" <urn:g").unwrap();
        let subject = triple.split_once(' ').unwrap().0;
        let datatype = [
            XSD,
            &format!("{RDF}JSON"),
            &format!("{RDF}XML"),
            &format!("{RDF}HTML"),
            &format!("{RDF}PlainLiteral"),
        ]
        .iter()
        .any(|base| subject.starts_with(&format!("<{base}")));
        let graph = format!(" <urn:g{graph}");
        // All text is in this one, so a graph that has text but not the name does not get it.
        let plain = format!("<{RDF}PlainLiteral>");
        let (subject, datatype) = if triple.ends_with(&plain) {
            (plain.as_str(), true)
        } else {
            (subject, datatype)
        };
        datatype
            && !input
                .lines()
                .any(|line| line.ends_with(&graph) && line.contains(subject))
    };
    let missing: Vec<_> = expected
        .difference(&default)
        .filter(|quad| !unnamed(quad))
        .take(10)
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{missing:#?} {extra:#?}"
    );
    assert!(default.len() > 1500, "{}", default.len());
    let kinds = |messages: &str| -> Vec<String> {
        let lines = messages.lines().filter(|line| line.starts_with("  "));
        let kinds = lines.map(|line| line.trim().split_once(' ').unwrap().1.to_owned());
        kinds.collect()
    };
    assert_eq!(kinds(&messages), kinds(&all_messages));
    assert!(kinds(&messages).len() >= 4, "{messages}");
}

#[test]
fn an_empty_input_has_no_facts_of_its_own() {
    for format in ["nq", "nt", "ttl", "trig"] {
        let (facts, _) = succeed(&["--output-format", format], "");
        assert!(facts.is_empty(), "{format}");
    }
    let (complete, _) = succeed(&["--include-axioms"], "");
    assert!(complete.len() > 420, "{}", complete.len());
    assert!(complete.iter().any(|quad| quad.contains("_:")));
}

#[test]
fn an_asserted_axiom_stays() {
    let axiom = format!("<{RDFS}Class> <{RDF}type> <{RDFS}Class> .");
    let (facts, _) = succeed(&[], &format!("{axiom}\n"));
    assert_eq!(facts, BTreeSet::from([axiom]));
}

#[test]
fn every_datatype_is_recognized_unless_ignored() {
    let input =
        format!("<urn:a> <{RDF}type> <{XSD}byte> .\n<urn:a> <urn:p> \"x\"^^<{XSD}byte> .\n");
    let wider = format!("<urn:a> <{RDF}type> <{XSD}integer> .");
    let widest = format!("<urn:a> <{RDF}type> <{XSD}decimal> .");
    let has = |args: &[&str]| {
        let (facts, messages) = succeed(args, &input);
        [
            facts.contains(&wider),
            facts.contains(&widest),
            messages.contains("1 data quality findings"),
        ]
    };
    assert_eq!(has(&[]), [true, true, true]);
    assert_eq!(
        has(&["--ignore-datatype", "xsd:integer"]),
        [false, true, true]
    );
    let iri = format!("{XSD}byte");
    for ignored in ["xsd:byte", "all", iri.as_str()] {
        assert_eq!(
            has(&["--ignore-datatype", ignored]),
            [false; 3],
            "{ignored}"
        );
    }
    let both = [
        "--ignore-datatype",
        "xsd:integer",
        "--ignore-datatype",
        "xsd:decimal",
    ];
    assert_eq!(has(&both), [false, false, true]);
    assert!(!run(&["--strict"], &input).status.success());
    assert!(
        run(&["--strict", "--ignore-datatype", "xsd:byte"], &input)
            .status
            .success()
    );
}

#[test]
fn impossible_combinations_are_refused() {
    for (args, reason) in [
        (
            &["--ignore-datatype", "xsd:string"][..],
            "cannot be ignored",
        ),
        (
            &["--ignore-datatype", "xsd:nothing"],
            "unsupported datatype",
        ),
        (&["--datatype", "xsd:date"], "--datatype"),
        (
            &["--rules", "rdfs-core", "--include-axioms"],
            "requires --rules rdfs",
        ),
        (
            &["--rules", "rdfs-core", "--ignore-datatype", "all"],
            "requires --rules rdfs",
        ),
    ] {
        let output = run(args, "");
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(
            !output.status.success() && message.contains(reason),
            "{message}"
        );
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn a_large_term_is_accepted_and_limits_apply_only_when_asked() {
    let long = "x".repeat(3 << 20);
    let input = format!("<urn:a> <urn:p> \"{long}\" .\n");
    let (facts, _) = succeed(&[], &input);
    assert!(facts.contains(input.trim_end()));
    for limit in [
        "--max-term-bytes",
        "--max-input-bytes",
        "--max-document-bytes",
        "--max-output-bytes",
    ] {
        let output = run(&[limit, "1000000", "--buffer-output"], &input);
        assert!(!output.status.success(), "{limit}");
        assert!(output.stdout.is_empty());
    }
}
