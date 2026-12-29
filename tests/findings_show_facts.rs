//! Each statement that a finding shows is a fact, stated or derived.
#![cfg(feature = "cli")]
use inference_engine::engine::ProblemKind as Kind;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
    path::Path,
    process::Command,
};

const PREFIXES: &str = "@prefix : <urn:> . @prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";
const SHACL: &str = "http://www.w3.org/ns/shacl#";

/// What a run says about its input.
struct Run {
    // Statements in N-Triples syntax, without the dot at the end.
    facts: HashSet<String>,
    // The properties of each result with their values, in the order of the report.
    results: Vec<BTreeMap<String, String>>,
    errors: String,
}
impl Run {
    fn new(directory: &Path, input: &str, options: &[&str]) -> Self {
        std::fs::write(directory.join("d.ttl"), format!("{PREFIXES}{input}")).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(directory)
            .args(["--output-format", "nt", "--metadata-output", "report.nt"])
            .args(options)
            .arg("d.ttl")
            .output()
            .unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{errors}");
        let facts = String::from_utf8(output.stdout).unwrap();
        let facts = facts
            .lines()
            .map(|line| line.trim_end_matches(" .").to_owned());
        let report = std::fs::read_to_string(directory.join("report.nt")).unwrap();
        let mut results = Vec::<(String, BTreeMap<_, _>)>::new();
        for line in report.lines() {
            let line = line.trim_end_matches(" .");
            let (subject, rest) = line.split_once(' ').unwrap();
            let (property, value) = rest.split_once(' ').unwrap();
            if value == format!("<{SHACL}ValidationResult>") {
                results.push((subject.to_owned(), BTreeMap::new()));
            }
            if let Some((_, result)) = results.last_mut().filter(|(name, _)| name == subject) {
                let property = property.trim_matches(['<', '>']);
                let property = property.trim_start_matches(SHACL);
                result.insert(property.to_owned(), value.to_owned());
            }
        }
        Self {
            facts: facts.collect(),
            results: results.into_iter().map(|(_, result)| result).collect(),
            errors,
        }
    }
    /// Check the statement of each result, and that the screen shows the same. The answer is
    /// how many there are.
    fn check(&self) -> usize {
        let listed: Vec<_> = self.lines().collect();
        let mut statements = 0;
        for result in &self.results {
            let [focus, path, value, other] =
                ["focusNode", "resultPath", "value", "sourceConstraint"]
                    .map(|name| result.get(name).map(String::as_str));
            let focus = focus.unwrap();
            let (Some(path), Some(value)) = (path, value) else {
                continue;
            };
            statements += 1;
            let shown = format!("{focus} {path} {value}");
            assert!(self.facts.contains(&shown), "{shown}: {}", self.errors);
            if value.len() < 200 && self.results.len() <= 10 {
                let is_listed = |line: &&str| line.contains(&format!(": {shown}"));
                assert!(listed.iter().any(is_listed), "{shown}: {}", self.errors);
            }
            // What it contradicts is a statement as well, if it is not a schema of its own.
            let kind = &result["sourceConstraintComponent"];
            let against = match kind.rsplit('#').next().unwrap() {
                "MemberOfDisjointClasses>" | "MemberOfClassAndComplement>" => {
                    format!("{focus} {path} {}", other.unwrap())
                }
                "DisjointPropertiesSharePair>" => format!("{focus} {} {value}", other.unwrap()),
                _ => continue,
            };
            assert!(self.facts.contains(&against), "{against}: {}", self.errors);
        }
        statements
    }
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.errors.lines().filter(|line| line.starts_with("- "))
    }
    fn messages(&self) -> impl Iterator<Item = &str> {
        let results = self.results.iter();
        results.map(|result| result["resultMessage"].trim_matches('"'))
    }
}
fn list(names: impl IntoIterator<Item = String>) -> String {
    let names: Vec<_> = names.into_iter().collect();
    format!("( {} )", names.join(" "))
}

/// A small graph for each kind. Some kinds have several ways to be found.
#[test]
fn the_statement_of_each_kind_of_finding_is_a_fact() {
    let huge = format!("\"{}\"^^xsd:integer", "1".repeat(2 << 20));
    let long = list((0..33).map(|i| format!(":p{i}")));
    // With the least memory there is room for 57,344 equal terms, on every machine.
    let mut many = ":p a owl:InverseFunctionalProperty . :m0 owl:differentFrom :m1 .\n".to_owned();
    for i in 0..60_000 {
        writeln!(many, ":m{i} :p :v .").unwrap();
    }
    let key = ":C owl:hasKey ( :p ) . :a a :C ; :p :v . :b a :C ; :p :v .";
    let inverse = ":p a owl:InverseFunctionalProperty . :a :p :v . :b :p :v .";
    let one = ":r owl:maxCardinality \"1\"^^xsd:nonNegativeInteger ; owl:onProperty :p .";
    let zero = ":r owl:onProperty :p ; owl:maxCardinality \"0\"^^xsd:nonNegativeInteger .";
    let cases = [
        (
            Kind::IllTypedLiteral,
            ":x :p \"old\"^^xsd:integer .".to_owned(),
        ),
        (
            Kind::IllTypedLiteral,
            ":a :says <<( :x :says <<( :y :p \"old\"^^xsd:integer )>> )>> .".to_owned(),
        ),
        (
            Kind::LiteralOutsideDatatype,
            ":p rdfs:range xsd:integer . :x :p \"old\" .".to_owned(),
        ),
        (
            Kind::DatatypeAsValue,
            "xsd:integer a xsd:integer .".to_owned(),
        ),
        (
            Kind::FalseDatatypeInclusion,
            "xsd:integer rdfs:subClassOf xsd:boolean .".to_owned(),
        ),
        (
            Kind::EmptyValueIntersection,
            ":p rdfs:range xsd:integer, xsd:boolean . :s :p :v .".to_owned(),
        ),
        (
            Kind::EqualButStatedDifferent,
            ":a owl:sameAs :b ; owl:differentFrom :b .".to_owned(),
        ),
        (
            Kind::EqualButStatedDifferent,
            ":p a owl:FunctionalProperty . :s :p :a, :b . :a owl:differentFrom :b .".to_owned(),
        ),
        (
            Kind::EqualButStatedDifferent,
            format!("{inverse} :a owl:differentFrom :b ."),
        ),
        (
            Kind::EqualButStatedDifferent,
            format!("{key} :a owl:differentFrom :b ."),
        ),
        (
            Kind::EqualButStatedDifferent,
            format!("{one} :s a :r ; :p :a, :b . :a owl:differentFrom :b ."),
        ),
        (
            Kind::EqualLiteralsWithDifferentValues,
            ":p a owl:FunctionalProperty . :s :p 1, 2 .".to_owned(),
        ),
        (
            Kind::EqualLiteralsWithDifferentValues,
            format!("{inverse} :a owl:sameAs 1 . :b owl:sameAs 2 ."),
        ),
        (
            Kind::EqualLiteralsWithDifferentValues,
            format!("{key} :a owl:sameAs 1 . :b owl:sameAs 2 ."),
        ),
        (
            Kind::EqualTermsWithFixedMeanings,
            "rdfs:Class owl:sameAs rdfs:Literal .".to_owned(),
        ),
        (
            Kind::EqualTermsWithFixedMeanings,
            ":p a owl:InverseFunctionalProperty . rdfs:Class :p :v . rdfs:Literal :p :v ."
                .to_owned(),
        ),
        (Kind::TooManyContradictingTerms, many),
        (
            Kind::IrreflexiveProperty,
            ":q rdfs:subPropertyOf :p . :p a owl:IrreflexiveProperty . :a :q :a .".to_owned(),
        ),
        (
            Kind::AsymmetricProperty,
            ":p a owl:AsymmetricProperty . :a :p :b . :b :p :a .".to_owned(),
        ),
        (
            Kind::DisjointProperties,
            ":p owl:propertyDisjointWith :q . :a :p :b ; :q :b .".to_owned(),
        ),
        (
            Kind::DisjointProperties,
            "[] a owl:AllDisjointProperties ; owl:members ( :o :p :q ) . :a :p :b ; :q :b ."
                .to_owned(),
        ),
        (
            Kind::DisjointClasses,
            ":C owl:disjointWith :D . :a a :C, :D .".to_owned(),
        ),
        (
            Kind::DisjointClasses,
            "[] a owl:AllDisjointClasses ; owl:members ( :B :C :D ) . :a a :C, :D .".to_owned(),
        ),
        (
            Kind::ComplementClasses,
            ":C owl:complementOf :D . :a a :C, :D .".to_owned(),
        ),
        (
            Kind::MemberOfNothing,
            ":C rdfs:subClassOf owl:Nothing . :a a :C .".to_owned(),
        ),
        (
            Kind::NegativeAssertion,
            "[] owl:sourceIndividual :a ; owl:assertionProperty :p ; owl:targetValue 1 . :a :p 1 ."
                .to_owned(),
        ),
        (
            Kind::MaximumCardinality,
            format!("{zero} :a a :r ; :p :b ."),
        ),
        (
            Kind::IncompleteList,
            ":C owl:intersectionOf :l . :l rdf:first :D .".to_owned(),
        ),
        (
            Kind::AmbiguousList,
            ":C owl:unionOf :l . :l rdf:first :D, :E ; rdf:rest rdf:nil .".to_owned(),
        ),
        (
            Kind::CyclicList,
            ":C owl:oneOf :l . :l rdf:first :D ; rdf:rest :l .".to_owned(),
        ),
        (Kind::UncheckedLiteral, format!(":x :p {huge} .")),
        (
            Kind::UncheckedLiteral,
            format!(":a :says <<( :x :p {huge} )>> ."),
        ),
        (
            Kind::UnusedLongList,
            format!(":p owl:propertyChainAxiom {long} ."),
        ),
    ];
    for kind in Kind::ALL {
        assert!(cases.iter().any(|(known, _)| *known == kind), "{kind:?}");
    }
    let directory = tempfile::tempdir().unwrap();
    for (kind, input) in &cases {
        // So little memory that there is no room for the terms.
        let options: &[&str] = match kind {
            Kind::TooManyContradictingTerms => &["--max-memory", "1"],
            _ => &[],
        };
        let run = Run::new(directory.path(), input, options);
        let iri = format!("<{}>", kind.iri());
        let is_there = |result: &BTreeMap<_, _>| result["sourceConstraintComponent"] == iri;
        assert!(run.results.iter().any(is_there), "{kind:?}: {}", run.errors);
        let statements = run.check();
        // A term without a common value of its datatypes has no single statement.
        let has_none = *kind == Kind::EmptyValueIntersection;
        assert_eq!(statements == 0, has_none, "{kind:?}: {}", run.errors);
    }
}

/// The two terms that a statement makes equal are named if it does not show them, and so is a
/// literal inside a triple term.
#[test]
fn a_finding_names_the_terms_that_its_statement_hides() {
    let equal = "The statement makes two terms equal that are stated to be different.";
    let both = "It makes <urn:a> and <urn:b> equal.";
    let itself = "Both the same and different: <urn:a> \
                  <http://www.w3.org/2002/07/owl#differentFrom> <urn:a>";
    let twice = "Both the same and different: <urn:a> \
                 <http://www.w3.org/2002/07/owl#sameAs> <urn:a>";
    let cases = [
        (
            ":C owl:hasKey :l . :l rdf:first :p ; rdf:rest rdf:nil . :a a :C ; :p :v .
             :b a :C ; :p :v . :a owl:differentFrom :b .",
            "Both the same and different: <urn:C> <http://www.w3.org/2002/07/owl#hasKey> <urn:l> \
             makes <urn:a> and <urn:b> equal",
            format!("{equal} {both}"),
        ),
        (
            ":p a owl:InverseFunctionalProperty . :a :p :v . :b :p :v . :a owl:differentFrom :b .",
            "Both the same and different: <urn:b> <urn:p> <urn:v> \
             makes <urn:a> and <urn:b> equal",
            format!("{equal} {both}"),
        ),
        (
            ":p a owl:FunctionalProperty . :s :p :a, :b . :a owl:differentFrom :b .",
            "Both the same and different: <urn:s> <urn:p> <urn:b> \
             makes <urn:a> and <urn:b> equal",
            format!("{equal} {both}"),
        ),
        // The statement has both already.
        (
            ":a owl:sameAs :b . :a owl:differentFrom :b .",
            "Both the same and different: <urn:a> <http://www.w3.org/2002/07/owl#sameAs> <urn:b>",
            equal.to_owned(),
        ),
        // A term that is different from itself. The statement is about that term alone, whatever
        // else makes it equal to others.
        (":a owl:differentFrom :a .", itself, equal.to_owned()),
        (
            ":p a owl:InverseFunctionalProperty . :a :p :v ; owl:differentFrom :a ; owl:sameAs :c .
             :c :p :v .",
            itself,
            equal.to_owned(),
        ),
        (
            ":C owl:hasKey ( :p ) . :a a :C ; :p :v ; owl:differentFrom :a ; owl:sameAs :c .
             :c a :C ; :p :v .",
            itself,
            equal.to_owned(),
        ),
        (
            "[] a owl:AllDifferent ; owl:members ( :a :b :a ) . :C owl:hasKey ( :p ) .
             :a a :C ; :p :v . :c a :C ; :p :v .",
            twice,
            equal.to_owned(),
        ),
        (
            "[] a owl:AllDifferent ; owl:members ( :a :b :a ) .
             :p a owl:InverseFunctionalProperty . :a :p :v . :c :p :v .",
            twice,
            equal.to_owned(),
        ),
        (
            ":a :says <<( :x :age \"old\"^^xsd:integer )>> .",
            "Invalid literal: <urn:a> <urn:says> <<( <urn:x> <urn:age> \
             \"old\"^^<http://www.w3.org/2001/XMLSchema#integer> )>> \
             has the literal \"old\"^^<http://www.w3.org/2001/XMLSchema#integer>",
            "The lexical form is not valid for <http://www.w3.org/2001/XMLSchema#integer>. \
             The literal is \\\"old\\\"^^<http://www.w3.org/2001/XMLSchema#integer>."
                .to_owned(),
        ),
        (
            ":x :age \"old\"^^xsd:integer .",
            "Invalid literal: <urn:x> <urn:age> \
             \"old\"^^<http://www.w3.org/2001/XMLSchema#integer>",
            "The lexical form is not valid for <http://www.w3.org/2001/XMLSchema#integer>."
                .to_owned(),
        ),
    ];
    let directory = tempfile::tempdir().unwrap();
    for (input, line, message) in cases {
        let run = Run::new(directory.path(), input, &[]);
        let lines: Vec<_> = run.lines().collect();
        assert_eq!(lines, [format!("- {line}")]);
        assert_eq!(run.messages().collect::<Vec<_>>(), [message]);
    }
}

/// The report has the data itself, but its messages can be copied to a log.
#[test]
fn a_named_term_with_personal_data_is_withheld() {
    let input = ":p a owl:InverseFunctionalProperty . <mailto:ann@example.org> :p :v . :b :p :v .
        :b owl:differentFrom <mailto:ann@example.org> .
        :a :says <<( :x :age \"ann@example.org\"^^xsd:integer )>> .";
    let directory = tempfile::tempdir().unwrap();
    let run = Run::new(directory.path(), input, &[]);
    assert_eq!(run.results.len(), 2, "{}", run.errors);
    let withheld = "(withheld: e-mail address)";
    for text in run.lines().chain(run.messages()) {
        assert!(!text.contains("ann@") && text.contains(withheld), "{text}");
    }
    run.check_facts_only();
}
impl Run {
    /// As [`Self::check`], for a screen that withholds terms.
    fn check_facts_only(&self) {
        for result in &self.results {
            let shown = ["focusNode", "resultPath", "value"].map(|name| result[name].as_str());
            assert!(self.facts.contains(&shown.join(" ")), "{shown:?}");
        }
    }
}

const WAYS: [&[&str]; 5] = [
    &[],
    &["--workers", "1"],
    &["--workers", "8"],
    &["--max-memory", "1"],
    &["--max-memory", "64", "--workers", "3"],
];

/// Every member that contradicts another one is named, and there are not more findings for a
/// statement than such members. A finding names one pair, not all of them.
#[test]
fn each_member_is_named_and_findings_do_not_multiply() {
    const MEMBERS: usize = 60;
    let all = list((0..MEMBERS).map(|i| format!(":m{i}")));
    let mut input = format!("[] a owl:AllDifferent ; owl:members {all} . :C owl:hasKey ( :p ) .\n");
    for i in 0..MEMBERS {
        writeln!(input, ":m{i} a :C ; :p :v{}, :v{} .", i % 7, i % 5 + 10).unwrap();
    }
    let directory = tempfile::tempdir().unwrap();
    let mut messages = BTreeSet::new();
    for options in WAYS {
        let run = Run::new(directory.path(), &input, options);
        assert_eq!(run.check(), run.results.len());
        assert!(run.results.len() <= MEMBERS, "{}", run.results.len());
        let count = format!("{} equalities of terms", run.results.len());
        assert!(run.errors.contains(&count), "{}", run.errors);
        let text = run.messages().collect::<Vec<_>>().join("\n");
        for i in 0..MEMBERS {
            assert!(text.contains(&format!("<urn:m{i}>")), "{i}: {text}");
        }
        messages.insert(text);
    }
    assert_eq!(messages.len(), 1);
}

/// Several statements can make the same terms equal. Each is a finding, whatever the memory and
/// the number of workers are.
#[test]
fn several_statements_for_the_same_terms_do_not_depend_on_the_run() {
    let mut inverse = ":p a owl:InverseFunctionalProperty . :a owl:differentFrom :b .\n".to_owned();
    for i in 0..20 {
        writeln!(inverse, ":a :p :v{i} . :b :p :v{i} .").unwrap();
    }
    let keys =
        ":C owl:hasKey ( :p ), ( :q ) . :a a :C ; :p 1, 2 ; :q 3 . :b a :C ; :p 1, 2 ; :q 3 .
        :a owl:differentFrom :b .";
    let directory = tempfile::tempdir().unwrap();
    for (input, count) in [(inverse.as_str(), 20), (keys, 2)] {
        let mut seen = BTreeSet::new();
        for options in WAYS {
            let run = Run::new(directory.path(), input, options);
            assert_eq!((run.check(), run.results.len()), (count, count));
            let mut shown: Vec<_> = run.results.iter().map(|r| r["value"].clone()).collect();
            shown.extend(run.messages().map(str::to_owned));
            shown.extend(run.lines().map(str::to_owned));
            seen.insert(shown);
        }
        assert_eq!(seen.len(), 1, "{seen:?}");
    }
}

/// One key compares couples of its members, and another one, with more members, groups them.
/// Each member is named, or the same as one that is, and neither key has a finding for each
/// couple. The first member differs from none, so it is the same as another one.
#[test]
fn members_of_a_group_and_of_couples_are_named() {
    const COUPLED: usize = 20;
    const MEMBERS: usize = 25;
    let different = list((1..MEMBERS).map(|i| format!(":m{i}")));
    let properties = list((0..COUPLED).map(|i| format!(":p{i}")));
    let mut input = format!(
        "[] a owl:AllDifferent ; owl:members {different} . :C owl:hasKey {properties}, ( :g ) .\n"
    );
    for member in 0..MEMBERS {
        writeln!(input, ":m{member} a :C ; :g :v .").unwrap();
        // Two values that all share but for two members in turn make ever more different
        // groups, so the couples are fewer.
        for property in 0..COUPLED {
            for value in 0..2 {
                let has_both = member != property && member != (property + 1) % COUPLED;
                if member < COUPLED && (has_both || value == member % 2) {
                    writeln!(input, ":m{member} :p{property} :v{value} .").unwrap();
                }
            }
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let mut seen = BTreeSet::new();
    for options in [WAYS[0], WAYS[1], WAYS[3]] {
        let rules = ["--rules", "owl-equality,owl-lists,owl-consistency"];
        let run = Run::new(directory.path(), &input, &[&rules[..], options].concat());
        assert_eq!(run.check(), run.results.len());
        let mut of_keys = BTreeMap::<_, usize>::new();
        for result in &run.results {
            *of_keys.entry(&result["value"]).or_default() += 1;
        }
        assert_eq!(of_keys.len(), 2, "{of_keys:?}");
        assert!(
            of_keys.values().all(|count| *count <= MEMBERS),
            "{of_keys:?}"
        );
        let text = run.messages().collect::<Vec<_>>().join("\n");
        let is_named = |i: usize| text.contains(&format!("<urn:m{i}>"));
        for i in 0..MEMBERS {
            let is_same = |j: usize| {
                let same =
                    |a, b| format!("<urn:m{a}> <http://www.w3.org/2002/07/owl#sameAs> <urn:m{b}>");
                [same(i, j), same(j, i)]
                    .iter()
                    .any(|fact| run.facts.contains(fact))
            };
            let known = is_named(i) || (0..MEMBERS).any(|j| is_named(j) && is_same(j));
            assert!(known, "{i}: {text}");
        }
        seen.insert(text);
    }
    assert_eq!(seen.len(), 1);
}
