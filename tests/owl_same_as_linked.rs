//! The default form of the output: the input as it is, and all facts for one term.
#![cfg(feature = "cli")]
mod naive;
mod owl_support;
mod same_as_support;
use same_as_support::{
    EXPANDED, Names, OPTIONS, Statements, all_rules, blocks, classes, close, command, equalities,
    found, shuffled, spellings::Spellings,
};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const RULES: [&str; 2] = ["--rules", "rdfs-core,owl-relational,owl-equality"];
const COMPACT: [&str; 2] = ["--same-as", "compact"];
const PLAIN: [&str; 2] = ["--rules", "rdfs,owl-relational"];

fn lines(output: &Output) -> BTreeSet<String> {
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let mut lines = BTreeSet::new();
    for line in text.lines() {
        assert!(lines.insert(line.to_owned()), "{line} is written twice");
    }
    lines
}

/// The form is the input together with the compact form, and so says what the expanded
/// form says. It does not depend on the order of the input, workers or memory.
#[test]
fn the_linked_output_is_the_input_and_the_compact_output() {
    let directory = tempfile::tempdir().unwrap();
    let program = all_rules(&blocks());
    let names_equality = |text: &str| {
        let names = ["#sameAs", "#differentFrom", "FunctionalProperty"];
        names.iter().any(|name| text.contains(name))
    };
    let (mut agreed, mut contradictions) = (0, 0);
    for seed in 800..824 {
        let graph = equalities(seed);
        let text = graph.text();
        if !names_equality(&text) {
            continue;
        }
        let input = directory.path().join("input.nt");
        std::fs::write(&input, &text).unwrap();
        let mut names = Names::default();
        let asserted = graph.facts(&mut names);
        let linked = command(&input, &RULES);
        let errors = String::from_utf8_lossy(&linked.stderr).into_owned();
        assert!(linked.status.success(), "{errors}");
        let facts = found(&linked.stdout, &mut names);
        let explicit = command(&input, &[&RULES[..], &["--same-as", "linked"]].concat());
        assert_eq!(found(&explicit.stdout, &mut names), facts);

        let compact = command(&input, &[&RULES[..], &COMPACT].concat());
        let compact = found(&compact.stdout, &mut names);
        // The compact output has each fact of the input with its own spelling, also under
        // another name. That is inferred here, and so has one spelling.
        let expanded = command(&input, &EXPANDED);
        let expanded = found(&expanded.stdout, &mut names);
        let spellings = Spellings::of_expanded(&names, &expanded);
        let expected: BTreeSet<_> = compact.union(&asserted).copied().collect();
        assert!(facts.is_subset(&expected) && asserted.is_subset(&facts));
        assert_eq!(
            spellings.respell(&facts),
            spellings.respell(&expected),
            "seed {seed}"
        );
        assert!(facts.len() <= compact.len() + asserted.len());

        for (emit, expected) in [
            ("asserted", asserted.clone()),
            ("inferred", facts.difference(&asserted).copied().collect()),
        ] {
            let output = command(&input, &[&RULES[..], &["--emit", emit]].concat());
            assert_eq!(found(&output.stdout, &mut names), expected, "seed {seed}");
        }
        if errors.contains("data quality findings") {
            // Which equalities are made then follows the order of the input.
            contradictions += 1;
            continue;
        }
        let mut closed = close(&program, &mut names, &facts);
        let spellings = Spellings::of_closure(&mut names, &closed);
        let inferred: BTreeSet<_> = facts.difference(&asserted).copied().collect();
        let respelled = spellings.respell(&inferred);
        assert_eq!(respelled.len(), inferred.len(), "seed {seed}");
        assert!(respelled.is_disjoint(&spellings.respell(&asserted)));
        closed.retain(|fact| names.is_rdf(fact));
        assert_eq!(closed, expanded, "seed {seed}");
        for (order, options) in OPTIONS.iter().enumerate() {
            std::fs::write(&input, shuffled(&text, order as u64)).unwrap();
            let output = command(&input, &[&RULES, *options].concat());
            assert_eq!(found(&output.stdout, &mut names), facts, "seed {seed}");
        }
        // Each other member has a link to the one name. One of equal literals is enough.
        let one = spellings.respell(&facts);
        let same_as = names.of(&Statements::expand("owl:sameAs"));
        for (name, members) in classes(&mut names, &compact) {
            for member in members {
                let link = [member, same_as, name];
                let back = [name, same_as, member];
                let link = if names.is_rdf(&link) { link } else { back };
                assert!(
                    one.is_superset(&spellings.respell(&[link].into())),
                    "seed {seed}"
                );
            }
        }
        agreed += 1;
    }
    assert!(
        agreed > 8 && contradictions > 2,
        "{agreed} {contradictions}"
    );
}

/// Without two equal terms, the default writes what it writes without equality.
#[test]
fn what_no_equality_touches_is_written_as_without_equality() {
    let schema = "<urn:C> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:D> .\n\
        <urn:a> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:C> .\n\
        <urn:a> <urn:p> \"1\" .\n<urn:b> <urn:p> \"1\" .\n\
        <http://www.w3.org/1999/02/22-rdf-syntax-ns#Property> \
        <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:D> .\n";
    let functional = Statements::expand("owl:FunctionalProperty");
    let class = Statements::expand("rdf:type");
    let (same_as, different) = ["owl:sameAs", "owl:differentFrom"]
        .map(Statements::expand)
        .into();
    // The first cannot make terms equal; the others could, but do not.
    let cases = [
        String::new(),
        format!("<urn:p> {class} {functional} .\n"),
        format!("<urn:a> {different} <urn:b> .\n"),
        format!("<urn:a> {same_as} <urn:a> .\n"),
    ];
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    for more in cases {
        std::fs::write(&input, format!("{schema}{more}")).unwrap();
        let [plain, linked] = [&PLAIN[..], &[]].map(|rules| {
            let mut lines = lines(&command(&input, rules));
            // That `owl:sameAs` is a property holds in every graph with equality.
            lines.retain(|line| more.is_empty() || !line.starts_with(&format!("{same_as} ")));
            lines
        });
        assert_eq!(linked, plain, "{more}");
    }
    // Large enough that the pieces of the output come from several rounds.
    for limit in ["1", "200"] {
        let options = ["--max-inferred", limit];
        let all = command(&input, &[&PLAIN[..], &options].concat());
        let linked = command(&input, &options);
        assert_eq!(all.status.code(), linked.status.code());
    }
}

/// Assertions do not wait for the rest of the input, even if they make terms equal.
#[test]
fn assertions_are_written_while_the_input_is_open() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let same_as = Statements::expand("owl:sameAs");
    let mut line = String::new();
    for statement in [
        format!("<urn:b> {same_as} <urn:a> .\n"),
        "<urn:b> <urn:p> <urn:o> .\n".to_owned(),
    ] {
        input.write_all(statement.as_bytes()).unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        assert_eq!(line, statement);
    }
    drop(input);
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut output, &mut rest).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(rest.contains("<urn:a> <urn:p> <urn:o> "));
    assert!(!rest.contains("<urn:b> <urn:p> <urn:o> "));
}

/// Each graph has its own equalities, and so its own names.
#[test]
fn graphs_have_their_own_names() {
    let same_as = Statements::expand("owl:sameAs");
    let input = format!(
        "<urn:b> {same_as} <urn:a> <urn:g> .\n<urn:b> <urn:p> <urn:o> <urn:g> .\n\
         <urn:b> {same_as} <urn:c> <urn:h> .\n<urn:c> <urn:p> <urn:o> <urn:h> .\n\
         <urn:b> <urn:p> <urn:o> .\n"
    );
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.nq");
    std::fs::write(&path, &input).unwrap();
    let run = |emit: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--no-metadata", "--rules", "owl-equality", "--emit", emit])
            .arg(&path)
            .output()
            .unwrap();
        lines(&output)
    };
    let asserted: BTreeSet<_> = input.lines().map(str::to_owned).collect();
    let inferred = BTreeSet::from([
        "<urn:a> <urn:p> <urn:o> <urn:g> .".to_owned(),
        format!("<urn:c> {same_as} <urn:b> <urn:h> ."),
        "<urn:b> <urn:p> <urn:o> <urn:h> .".to_owned(),
    ]);
    assert_eq!(run("asserted"), asserted);
    assert_eq!(run("inferred"), inferred);
    assert_eq!(run("all"), &asserted | &inferred);
}

fn fixture(name: &str) -> PathBuf {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    tests.join("fixtures/same-as").join(name)
}
/// FOAF identifies people by mailbox and home page, so a default run finds that some
/// are the same, and also where the data contradicts itself. It still succeeds.
#[test]
fn people_described_with_foaf() {
    let run = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--no-metadata", "--output-format", "nt"])
            .args(options)
            .args([fixture("foaf.ttl"), fixture("people.ttl")])
            .output()
            .unwrap()
    };
    let output = run(&[]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("2 data quality findings"), "{errors}");
    assert!(errors.contains("1 equalities of terms stated to be different"));
    assert!(errors.contains("1 equalities of literals with different values"));
    let all = lines(&output);
    let foaf = |name: &str| format!("<http://xmlns.com/foaf/0.1/{name}>");
    let has = |s: &str, p: &str, o: &str| all.contains(&format!("{s} {p} {o} ."));
    let staff = |number: u8| format!("<https://hr.example.org/staff/{number}>");
    let wiki = "<https://wiki.example.org/user/asmith>";
    let same_as = Statements::expand("owl:sameAs");
    // Three descriptions of one person, one of them without a name.
    assert!(has(wiki, &same_as, &staff(17)));
    for (property, value) in [
        ("name", "\"Anna Smith\"".to_owned()),
        ("name", "\"A. Smith\"".to_owned()),
        ("homepage", "<https://anna.example.net/>".to_owned()),
        ("knows", staff(23)),
    ] {
        assert!(has(&staff(17), &foaf(property), &value), "{property}");
    }
    assert!(has(&staff(40), &foaf("knows"), &staff(17)));
    // People who share a mailbox and are different, and a person with two ages.
    assert!(!has(&staff(32), &same_as, &staff(31)));
    assert!(!has(&staff(31), &foaf("name"), "\"Dev Patel\""));
    let integer = |n: u8| format!("\"{n}\"^^<http://www.w3.org/2001/XMLSchema#integer>");
    assert!(has(&staff(23), &foaf("age"), &integer(41)));
    assert!(has(&staff(23), &foaf("age"), &integer(42)));

    let strict = run(&["--strict"]);
    assert_eq!(strict.status.code(), Some(1));
    let without = run(&PLAIN);
    assert!(!String::from_utf8_lossy(&without.stderr).contains("findings"));
}
