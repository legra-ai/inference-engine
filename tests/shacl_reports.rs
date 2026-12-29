//! The report has the results that SHACL wants, and says on its own what else a check found out.
//! The command and the library write the same.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader, command, written};
use inference_engine::{
    engine::{Collected, Engine, FindingDetails, FindingKind, RuleSet, RunEnd},
    shacl::DisallowedSeverities,
};
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use std::collections::BTreeMap;

const PREFIXES: &str = "@prefix : <urn:> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";

/// What a report says.
#[derive(Debug, Eq, PartialEq)]
struct Report {
    /// Focus node, component, severity and source constraint of each result, also of equal ones.
    results: Vec<String>,
    /// Focus node, path or value, and message of each note.
    notes: Vec<String>,
    conforms: bool,
    disallows: Vec<String>,
}
impl Report {
    fn of(quads: &[Quad]) -> Self {
        let mut nodes = BTreeMap::<String, BTreeMap<String, Vec<String>>>::new();
        for quad in quads {
            let triple = quad.triple();
            let subject = match triple.subject() {
                Subject::Iri(iri) => iri.as_str().to_owned(),
                Subject::BlankNode(node) => format!("_:{}", node.label()),
                Subject::Extension(never) => match *never {},
            };
            let property = Self::name(triple.predicate().as_str());
            let about = nodes.entry(subject).or_default();
            let object = Self::text(triple.object());
            about.entry(property).or_default().push(object);
        }
        let of = |node: &BTreeMap<String, Vec<String>>, name: &str| {
            let mut values = node.get(name).cloned().unwrap_or_default();
            values.sort_unstable();
            values
        };
        let all = |class: &str, names: &[&str]| {
            let nodes = nodes.values();
            let nodes = nodes.filter(|node| of(node, "type").iter().any(|one| one == class));
            let line = |node| {
                let parts = names.iter().map(|name| of(node, name).join(","));
                parts.collect::<Vec<_>>().join(" ")
            };
            let mut lines: Vec<_> = nodes.map(line).collect();
            lines.sort_unstable();
            lines
        };
        let report = nodes.values();
        let mut report = report.filter(|node| of(node, "type") == ["ValidationReport"]);
        let report = report.next().expect("there is a report");
        let names = [
            "focusNode",
            "sourceConstraintComponent",
            "resultSeverity",
            "sourceConstraint",
        ];
        let results = all("ValidationResult", &names);
        let notes = all(
            "Note",
            &["focusNode", "resultPath", "value", "resultMessage"],
        );
        assert_eq!(of(report, "result").len(), results.len());
        assert_eq!(of(report, "note").len(), notes.len());
        Self {
            results,
            notes,
            conforms: of(report, "conforms") == ["true"],
            disallows: of(report, "conformanceDisallows"),
        }
    }
    /// Without the end that the names of all components have.
    fn short(iri: &str) -> String {
        let name = Self::name(iri);
        name.trim_end_matches("ConstraintComponent").to_owned()
    }
    fn name(iri: &str) -> String {
        let name = iri.rsplit(['#', '/', ':']).next().unwrap();
        name.to_owned()
    }
    fn text(term: &Term) -> String {
        match term {
            Term::Iri(iri) => Self::short(iri.as_str()),
            Term::Literal(literal) => literal.lexical().to_owned(),
            // The command writes the labels of the input with a mark of the input.
            Term::BlankNode(node) => format!("_:{}", node.label()),
            other => panic!("{other:?} is in no report here"),
        }
    }
}
/// Check data with its shapes with the command and with the library. Returns the report, and the
/// exit status and messages of the command.
async fn checked(turtle: &str, disallows: Option<&str>) -> (Report, i32, String) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("d.ttl"), format!("{PREFIXES}{turtle}")).unwrap();
    let mut options = vec!["check", "--rules", "none", "d.ttl"];
    options.extend(
        disallows
            .into_iter()
            .flat_map(|set| ["--conformance-disallows", set]),
    );
    let output = command(folder.path(), &options);
    let errors = String::from_utf8(output.stderr.clone()).unwrap();
    let reader = Reader::new();
    let report = Report::of(&reader.quads(&written(&output)));

    let options = [
        "--rules",
        "none",
        "--no-metadata",
        "--emit",
        "asserted",
        "d.ttl",
    ];
    let quads = reader.quads(&written(&command(folder.path(), &options)));
    let mut engine = Engine::new()
        .rule_sets(Vec::<RuleSet>::new())
        .findings_only()
        .report_in(GraphName::Default);
    if let Some(set) = disallows {
        engine = engine.conformance_disallows(set.parse::<DisallowedSeverities>().unwrap());
    }
    let mut results = Collected::default();
    let end = engine.run(Batches::new(&quads, 2), &mut results).await;
    let end = end.unwrap();
    assert_eq!(Report::of(&results.facts), report, "{turtle}");
    assert!(matches!(end, RunEnd::Complete(_)));
    assert_eq!(end.conforms(), Some(report.conforms));
    let mut results_told = 0;
    let mut notes_told = 0;
    for finding in &results.findings {
        // A finding is there once, and says how often SHACL counts its result.
        match &finding.details {
            FindingDetails::Shape(details) => {
                results_told += details.times.min(1_000) as usize;
                notes_told += usize::from(details.times > 1_000);
            }
            _ => notes_told += usize::from(finding.kind == FindingKind::WithoutEffect),
        }
    }
    let told = (results_told, notes_told);
    assert_eq!(told, (report.results.len(), report.notes.len()));
    (report, output.status.code().unwrap(), errors)
}

#[tokio::test]
async fn a_result_has_the_constraint_that_is_a_query() {
    let shapes = ":S sh:targetNode :a ; sh:sparql :Q ; sh:nodeKind sh:Literal .
        :Q sh:select \"SELECT $this { }\" .";
    let (report, ..) = checked(shapes, None).await;
    assert_eq!(
        report.results,
        ["a NodeKind Violation ", "a SPARQL Violation Q"]
    );
}

/// The value of `sh:expression`, or the shape that the expression of `sh:nodeByExpression` gives.
/// Two target nodes lead to `:c`, so SHACL counts each of its results twice.
#[tokio::test]
async fn a_result_has_the_constraint_that_is_an_expression() {
    let shapes = "@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
        :R sh:targetNode :a, :b ; sh:property [ sh:path :p ; sh:property [ sh:path :q ;
            sh:expression [ shnex:pathValues :ok ] , [ shnex:var \"nothing\" ] ;
            sh:nodeByExpression [ shnex:pathValues :shape ] ] ] .
        :T a sh:NodeShape ; sh:nodeKind sh:Literal .
        :a :p :c . :b :p :c . :c :q :d ; :ok true . :d :shape :T .";
    let (report, status, _) = checked(shapes, None).await;
    assert_eq!(status, 1);
    let [one, two, by, again] = &report.results[..] else {
        panic!("{:?}", report.results);
    };
    // The variable has no value, so its expression gives nothing. The other one gives `true`.
    assert!(one.starts_with("c Expression Violation _:"), "{one}");
    assert_eq!(one, two);
    assert_eq!([by, again], ["c NodeByExpression Violation T"; 2]);
    let [note] = &report.notes[..] else {
        panic!("{:?}", report.notes);
    };
    assert!(
        note.contains("\"nothing\"") && note.contains("gives nothing"),
        "{note}"
    );
}

/// `:c` is a value of `:p` twice, for two target nodes, and two languages have two values each.
#[tokio::test]
async fn a_result_is_there_as_often_as_shacl_counts_it() {
    let nested = ":S sh:targetNode :a, :b ; sh:property [ sh:path :p ;
            sh:property [ sh:path :q ; sh:minCount 1 ] ] .
        :a :p :c . :b :p :c .";
    let (report, ..) = checked(nested, None).await;
    assert_eq!(report.results, ["c MinCount Violation "; 2]);
    let languages = ":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:uniqueLang true ] .
        :a :p \"1\"@en, \"2\"@en, \"1\"@nl, \"2\"@nl, \"3\"@nl .";
    let (report, ..) = checked(languages, None).await;
    assert_eq!(report.results, ["a UniqueLang Violation "; 2]);
}

/// Both shapes of a level lead to both of the next, so the count doubles each time.
#[tokio::test]
async fn a_count_that_doubles_does_not_fill_the_disk() {
    for (levels, targets, told) in [
        (40, 1, "SHACL counts this result 1099511627776 times."),
        // More than any number of 64 bits.
        (
            62,
            8,
            "SHACL counts this result at least 18446744073709551615 times.",
        ),
    ] {
        let mut shapes = ":S sh:property :A0, :B0 .\n".to_owned();
        for n in 0..targets {
            shapes.push_str(&format!(
                ":S sh:targetNode :n{n} . :n{n} :p :a . :a :p :a .\n"
            ));
        }
        for n in 0..levels {
            let next = n + 1;
            shapes.push_str(&format!(
                ":A{n} sh:path :p ; sh:property :A{next}, :B{next} .
                 :B{n} sh:path :p ; sh:property :A{next}, :B{next} .\n"
            ));
        }
        shapes.push_str(&format!(
            ":A{levels} sh:path :q ; sh:minCount 1 . :B{levels} sh:path :q ."
        ));
        let (report, status, _) = checked(&shapes, None).await;
        assert_eq!(status, 1);
        assert_eq!(report.results, vec!["a MinCount Violation "; 1_000]);
        let [note] = &report.notes[..] else {
            panic!("{:?}", report.notes);
        };
        assert_eq!(*note, format!("a q  {told} The report has it 1000 times."));
    }
}

/// The results stream, so little memory is enough for many of them.
#[test]
fn many_equal_results_need_little_memory() {
    const MANY: usize = 20_000;
    const MOST: usize = 1_000;
    let folder = tempfile::tempdir().unwrap();
    let mut data = format!(
        "{PREFIXES}:S sh:targetSubjectsOf :p ; sh:property [ sh:path :p ;
            sh:property [ sh:path :q ; sh:minCount 1 ] ] .\n"
    );
    for n in 0..MANY {
        data.push_str(&format!(":n{n} :p :c .\n"));
    }
    std::fs::write(folder.path().join("d.ttl"), data).unwrap();
    let output = command(
        folder.path(),
        &["check", "--rules", "none", "--max-memory", "1", "d.ttl"],
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.matches("shacl#ValidationResult> ").count(), MOST);
    let note = "SHACL counts this result 20000 times. The report has it 1000 times.";
    assert_eq!(text.matches(note).count(), 1);
    // For people it is one finding.
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("1 data quality finding\n"), "{errors}");
}

#[tokio::test]
async fn the_severity_of_a_result_decides_whether_data_conforms() {
    let sets: [(Option<&str>, &[&str], &[&str]); 5] = [
        (None, &["Violation", "Warning", "Info"], &[]),
        (
            Some("info,violation,warning"),
            &["Violation", "Warning", "Info"],
            &[],
        ),
        (
            Some("violation,warning"),
            &["Violation", "Warning"],
            &["Violation", "Warning"],
        ),
        (
            Some("violation,urn:own"),
            &["Violation", "own"],
            &["Violation", "own"],
        ),
        (
            Some("any"),
            &["Violation", "Warning", "Info", "Debug", "Trace", "own"],
            &["Debug", "Info", "Trace", "Violation", "Warning"],
        ),
    ];
    for (set, disallowed, stated) in sets {
        for severity in ["Violation", "Warning", "Info", "Debug", "Trace", "own"] {
            let name = match severity {
                "own" => ":own".to_owned(),
                _ => format!("sh:{severity}"),
            };
            let shape =
                format!(":S sh:targetNode :a ; sh:nodeKind sh:Literal ; sh:severity {name} .");
            let (report, status, errors) = checked(&shape, set).await;
            let conforms = !disallowed.contains(&severity);
            assert_eq!(report.conforms, conforms, "{set:?} {severity}");
            assert_eq!(report.results, [format!("a NodeKind {severity} ")]);
            let mut stated = stated.to_vec();
            if set == Some("any") && severity == "own" {
                stated.push("own");
            }
            assert_eq!(report.disallows, stated, "{set:?} {severity}");
            // Without the option only a violation counts for the status.
            let fails = match set {
                None => severity == "Violation",
                Some(_) => !conforms,
            };
            assert_eq!(status, i32::from(fails), "{set:?} {severity}");
            let told = "sh:conforms is false in the report; the check passes";
            assert_eq!(errors.contains(told), !conforms && !fails, "{errors}");
        }
    }
}

/// `:a` has a value that does not conform to `:Small`, by a severity that counts or not.
#[tokio::test]
async fn the_severities_count_for_nested_shapes_and_conditions() {
    let small = ":Small sh:nodeKind sh:Literal ; sh:severity sh:Info . ";
    let nested = format!("{small} :S sh:targetNode :a ; sh:node :Small .");
    let conditional =
        format!("{small} :S sh:targetNode :a ; sh:condition :Small ; sh:class :Missing .");
    for (set, conforms) in [
        (None, false),
        (Some("violation"), true),
        (Some("any"), false),
    ] {
        let (report, ..) = checked(&nested, set).await;
        assert_eq!(report.results.is_empty(), conforms, "{set:?}");
        let (report, ..) = checked(&conditional, set).await;
        assert_eq!(report.results.is_empty(), !conforms, "{set:?}");
        // A rule with the same condition runs for the same nodes.
        let folder = tempfile::tempdir().unwrap();
        let rule = format!(
            "{PREFIXES}{small} :S sh:targetNode :a ; sh:rule [ a sh:TripleRule ;
                sh:subject sh:this ; sh:predicate :is ; sh:object :small ; sh:condition :Small ] ."
        );
        std::fs::write(folder.path().join("d.ttl"), rule).unwrap();
        let mut options = vec![
            "--rules",
            "none",
            "--no-metadata",
            "--emit",
            "inferred",
            "d.ttl",
        ];
        options.extend(
            set.into_iter()
                .flat_map(|set| ["--conformance-disallows", set]),
        );
        let facts = String::from_utf8(command(folder.path(), &options).stdout).unwrap();
        assert_eq!(
            facts.contains("<urn:a> <urn:is> <urn:small>"),
            conforms,
            "{set:?}"
        );
    }
}

#[tokio::test]
async fn what_a_check_says_about_itself_is_no_result() {
    let ignored = ":S sh:targetNode :a ; sh:nodeKind sh:IRI ; :unit \"cm\" ; sh:returnType :T .
        :Most a sh:ConstraintComponent ; sh:parameter [ sh:path :most ], :Unit ;
            sh:validator [ sh:ask \"ASK { }\" ] .
        :data sh:shapesGraph :elsewhere .
        :Unit sh:path :unit ; sh:optinal true .";
    for set in [None, Some("any")] {
        let (report, status, _) = checked(ignored, set).await;
        assert!(report.conforms && report.results.is_empty(), "{report:?}");
        assert_eq!(status, 0);
        let notes = &report.notes;
        for (focus, message) in [
            ("Unit optinal ", "It may be misspelled."),
            ("S most Most", "there is no value for its parameter"),
            ("S returnType ", "for other things than shapes"),
            ("data shapesGraph elsewhere", "Nothing is loaded from here"),
        ] {
            let mut notes = notes.iter();
            let is_there = notes.any(|note| note.starts_with(focus) && note.contains(message));
            assert!(is_there, "{focus}: {:?}", report.notes);
        }
        assert_eq!(notes.len(), 4, "{notes:?}");
    }
}

/// Functions, types of targets and shapes that nothing uses do not stop the others.
#[tokio::test]
async fn only_what_takes_part_has_to_be_supported() {
    let declared = ":function a sh:SPARQLFunction ; sh:parameter [ sh:path :x ; sh:order 1 ] ;
            sh:returnType :T ; sh:select \"SELECT ?x { }\" .
        :expression a sh:NamedParameterExpressionFunction ; sh:bodyExpression [ :x :y ] ;
            sh:parameter [ sh:path :x ; sh:keyParameter true ] .
        :All a sh:JSTargetType, sh:SPARQLTargetType ; rdfs:subClassOf sh:Target ;
            sh:jsFunctionName \"all\" ; sh:jsLibrary :Library ; sh:labelTemplate \"All\" .
        :Library a sh:JSLibrary ; sh:jsLibraryURL \"http://example.org/a.js\" .
        :Unused a sh:NodeShape ; sh:js [ sh:jsFunctionName \"f\" ] .
        :User sh:property [ sh:path :p ; sh:node :Unused ] . ";
    let good = ":S sh:targetNode :a ; sh:nodeKind sh:Literal . ";
    let (report, status, errors) = checked(&format!("{declared}{good}"), None).await;
    assert_eq!(report.results, ["a NodeKind Violation "]);
    // But everybody hears about the shape that cannot be used.
    let [note] = &report.notes[..] else {
        panic!("{:?}", report.notes);
    };
    assert!(note.starts_with("Unused js "), "{note}");
    let told =
        "The property <http://www.w3.org/ns/shacl#js> of shape <urn:Unused> is not supported";
    assert!(errors.contains(told), "{errors}");
    assert!(!report.conforms && status == 1);

    let refused = |more: &str, reason: &str| {
        let folder = tempfile::tempdir().unwrap();
        let text = format!("{PREFIXES}{declared}{good}{more}");
        std::fs::write(folder.path().join("d.ttl"), text).unwrap();
        let output = command(folder.path(), &["check", "--rules", "none", "d.ttl"]);
        let errors = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{more}: {errors}");
        assert!(errors.contains(reason), "{more}: {errors}");
    };
    let unsupported = "shape <urn:Unused>: sh:js is not supported yet";
    refused(":Unused sh:targetNode :a .", unsupported);
    refused(":T sh:targetNode :a ; sh:not :User .", unsupported);
    // The data can ask for a shape, too.
    refused(":a sh:shape :Unused .", unsupported);
    refused(":a sh:shape :User .", unsupported);
    refused(
        ":T sh:nodeKind sh:IRI ; sh:target [ a :All ] .",
        "sh:target is not supported yet",
    );
    refused(
        ":T sh:targetClas :C ; sh:nodeKind sh:IRI .",
        "sh:targetClas is no term of SHACL",
    );
}

/// An ontology can have hundreds of them: the report names each, and the command says it in one line.
#[tokio::test]
async fn many_unused_shapes_are_one_line() {
    let mut shapes = ":S sh:targetNode :a ; sh:nodeKind sh:IRI .\n".to_owned();
    for n in 100..300 {
        shapes.push_str(&format!(":U{n} a sh:NodeShape ; sh:js [ ] .\n"));
    }
    let (report, status, errors) = checked(&shapes, None).await;
    assert_eq!((report.notes.len(), status), (200, 0));
    assert!(report.conforms && report.results.is_empty());
    assert!(errors.contains("200 shapes that nothing uses"), "{errors}");
    assert!(errors.contains(", and 197 more."), "{errors}");
    assert_eq!(errors.matches("<urn:U").count(), 3, "{errors}");
}

#[tokio::test]
async fn a_result_lacks_annotations_and_the_report_says_so() {
    let shapes = ":S sh:targetNode :a ; sh:sparql :Q .
        :Q sh:select \"SELECT $this ?t { BIND (1 AS ?t) }\" ;
            sh:resultAnnotation [ sh:annotationProperty :time ; sh:annotationVarName \"t\" ] .";
    let (report, ..) = checked(shapes, None).await;
    assert_eq!(report.results.len(), 1);
    assert_eq!(report.notes.len(), 1);
    assert!(
        report.notes[0].starts_with("Q resultAnnotation "),
        "{:?}",
        report.notes
    );
}

/// A file without shapes can have a mistake in something else. That is told, and is no check.
#[test]
fn a_mistake_without_shapes_is_told_and_is_no_check() {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    };
    write("d.ttl", ":a :p :b .");
    write(
        "s.ttl",
        ":C a sh:ConstraintComponent ; sh:parameter :P . :P sh:path :p ; sh:optinal true .",
    );
    let run = |rules| {
        let options = ["check", "--rules", rules, "d.ttl", "--shapes", "s.ttl"];
        let output = command(folder.path(), &options);
        (
            output.status.code(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (status, errors) = run("rdfs-core");
    assert_eq!(status, Some(2));
    assert!(errors.contains("check needs shapes"), "{errors}");
    let (status, errors) = run("rdfs");
    assert_eq!(status, Some(0));
    assert!(errors.contains("have no shapes"), "{errors}");
    assert!(errors.contains("It may be misspelled."), "{errors}");
}
