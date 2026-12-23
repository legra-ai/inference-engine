//! The notice about names that a property made equal.
#![cfg(feature = "cli")]
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    process::{Command, Output},
};

const PREFIXES: &str = "@prefix : <urn:> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n\
    :mailbox a owl:InverseFunctionalProperty .\n:mother a owl:FunctionalProperty .\n";
const NOTICE: &str = "names combined because of";

fn run(input: &str, options: &[&str]) -> Output {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.trig");
    std::fs::write(&path, format!("{PREFIXES}{input}")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--output-format", "nq"])
        .args(options)
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    output
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// The properties that the notice lists, with the numbers of names.
fn combined(output: &Output) -> Vec<(u64, &str)> {
    let lines = errors(output).lines().filter_map(|line| {
        let (names, property) = line.split_once(" names combined because of the property ")?;
        Some((names.parse().unwrap(), property))
    });
    lines.collect()
}

#[test]
fn the_notice_names_the_property_and_not_the_value() {
    let input = ":Anna :mailbox \"private@example.org\" .\n:A_Smith :mailbox \"private@example.org\" .\n\
         :Bo :mother :Carla , :C_Jones , :Mama .\n";
    for options in [
        &[][..],
        &["--strict"],
        &["--rules", "owl-equality", "--same-as", "compact"],
        &["--same-as", "expanded", "--emit", "asserted"],
    ] {
        let output = run(input, options);
        assert_eq!(
            combined(&output),
            [(3, "<urn:mother>"), (2, "<urn:mailbox>")]
        );
        let errors = errors(&output);
        assert!(errors.contains("/equal-terms/#names-that-were-combined\n"));
        assert!(errors.contains("--rules without owl-equality\n"));
        assert!(!errors.contains("private"), "{errors}");
        assert!(!errors.contains("Anna"), "{errors}");
        assert!(!errors.contains("findings"), "{errors}");
    }
    for options in [&["--quiet"][..], &["--rules", "rdfs,owl-relational"]] {
        assert!(!errors(&run(input, options)).contains(NOTICE));
    }
}

#[test]
fn there_is_no_notice_if_no_property_made_names_equal() {
    for input in [
        "",
        ":Anna :mailbox \"a\" .\n:Bo :mailbox \"b\" .\n",
        ":Anna owl:sameAs :A_Smith .\n",
        // It is stated as well.
        ":Anna :mailbox \"a\" .\n:A_Smith :mailbox \"a\" ; owl:sameAs :Anna .\n",
        ":Anna :mailbox \"a\" .\n:A_Smith :mailbox \"a\" ; owl:sameAs :x .\n:x owl:sameAs :Anna .\n",
        // Two spellings of a number are not two names.
        ":height a owl:FunctionalProperty .\n:Anna :height 1 , 01 .\n",
        // The two stay apart, which is a finding.
        ":Anna :mailbox \"a\" ; owl:differentFrom :Bo .\n:Bo :mailbox \"a\" .\n",
    ] {
        for memory in [&[][..], &["--max-memory", "1"]] {
            let output = run(input, memory);
            assert!(!errors(&output).contains(NOTICE), "{input} {output:?}");
        }
    }
}

#[test]
fn a_name_that_a_later_step_makes_equal_counts() {
    // The mothers are equal only because the children are.
    let input = ":Anna :mailbox \"a\" ; :mother :Carla .\n:A_Smith :mailbox \"a\" ; :mother :C_Jones .\n\
         :Dev :parent :Eva , :E_Smith .\n:parent owl:sameAs :mother .\n";
    let output = run(input, &["--rules", "owl-equality"]);
    let found: BTreeMap<_, _> = combined(&output).into_iter().map(|(n, p)| (p, n)).collect();
    assert_eq!(found.len(), 2, "{output:?}");
    assert_eq!(found["<urn:mailbox>"], 2);
    assert_eq!(found["<urn:mother>"], 4);
}

#[test]
fn only_some_properties_are_listed_and_graphs_are_added_up() {
    let mut input = String::new();
    for property in 0..8 {
        writeln!(input, ":p{property} a owl:InverseFunctionalProperty .").unwrap();
        for name in 0..property + 2 {
            writeln!(input, ":x{property}_{name} :p{property} \"v\" .").unwrap();
        }
    }
    let output = run(&input, &[]);
    let expected = [
        (9, "<urn:p7>"),
        (8, "<urn:p6>"),
        (7, "<urn:p5>"),
        (6, "<urn:p4>"),
        (5, "<urn:p3>"),
    ];
    assert_eq!(combined(&output), expected);
    let errors = errors(&output);
    assert!(
        errors
            .contains("  and names combined because of 3 more properties, restrictions or keys\n")
    );

    let graph = ":mailbox a owl:InverseFunctionalProperty . :a :mailbox 1 . :b :mailbox 1 .";
    let input = format!(":g1 {{ {graph} }}\n:g2 {{ {graph} }}\n");
    let output = run(&input, &["--no-metadata"]);
    assert_eq!(combined(&output), [(4, "<urn:mailbox>")]);
}

/// Names with mailboxes, some of which are stated to be equal.
struct People {
    // bounded: the facts of one small graph.
    mailboxes: BTreeSet<(u64, u64, u64)>,
    equal: BTreeSet<(u64, u64)>,
}
impl People {
    const PROPERTIES: u64 = 4;

    fn new(seed: u64) -> Self {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut below = |limit: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % limit
        };
        let people = 5 + below(60);
        let mailboxes =
            (0..people).map(|_| (below(Self::PROPERTIES), below(people / 2), below(people)));
        let mailboxes = mailboxes.collect();
        let equal = (0..people / 4)
            .map(|_| (below(people), below(people)))
            .collect();
        Self { mailboxes, equal }
    }
    fn text(&self) -> String {
        let mut text = String::new();
        for property in 0..Self::PROPERTIES {
            writeln!(text, ":p{property} a owl:InverseFunctionalProperty .").unwrap();
        }
        for (property, value, person) in &self.mailboxes {
            writeln!(text, ":x{person} :p{property} \"{value}\" .").unwrap();
        }
        for (a, b) in &self.equal {
            writeln!(text, ":x{a} owl:sameAs :x{b} .").unwrap();
        }
        text
    }
    /// The first name that the statements make equal to one.
    fn stated(&self, person: u64) -> u64 {
        let mut known = BTreeSet::from([person]);
        loop {
            let before = known.len();
            for (a, b) in &self.equal {
                if known.contains(a) || known.contains(b) {
                    known.extend([*a, *b]);
                }
            }
            if known.len() == before {
                return *known.first().unwrap();
            }
        }
    }
    fn combined(&self) -> BTreeMap<String, u64> {
        let mut owners: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for (property, value, person) in &self.mailboxes {
            let owners = owners.entry((property, value)).or_default();
            owners.insert(self.stated(*person));
        }
        let mut names: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
        for ((property, _), owners) in owners {
            if owners.len() > 1 {
                names.entry(property).or_default().extend(owners);
            }
        }
        let names = names.into_iter();
        names
            .map(|(property, names)| (format!("<urn:p{property}>"), names.len() as u64))
            .collect()
    }
}

#[test]
fn the_numbers_are_those_of_a_plain_count_in_any_run() {
    let mut noticed = 0;
    for seed in 0..40 {
        let people = People::new(seed);
        let expected = people.combined();
        noticed += expected.len();
        for options in [
            &["--workers", "1"][..],
            &["--workers", "5"],
            &["--workers", "16"],
            &["--max-memory", "1"],
        ] {
            let output = run(
                &people.text(),
                &[&["--rules", "owl-equality"], options].concat(),
            );
            let found = combined(&output).into_iter();
            let found: BTreeMap<_, _> = found.map(|(n, p)| (p.to_owned(), n)).collect();
            assert_eq!(found, expected, "{seed} {options:?}");
        }
    }
    assert!(noticed > 60, "{noticed}");
}
