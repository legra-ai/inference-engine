//! Metadata that the installed command adds after the facts.
#![cfg(feature = "cli")]
use oxrdf::{Dataset, NamedNode, NamedNodeRef, Term, TermRef};
use oxrdfio::{RdfFormat, RdfParser};
use rdf_reasoning::{RdfSelectedDatatype, XsdDatatype};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const PROV: &str = "http://www.w3.org/ns/prov#";
const DCAT: &str = "http://www.w3.org/ns/dcat#";
const SPDX: &str = "http://spdx.org/rdf/terms#";
const SH: &str = "http://www.w3.org/ns/shacl#";
const DCTERMS: &str = "http://purl.org/dc/terms/";
const RAW: &str = "https://ekgf.org/ontology/raw#";
const QUALITY: [&str; 0] = [];

fn run(input: &[u8], args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    output
}

/// The quads of one document.
struct Document(Dataset);
impl Document {
    fn parse(bytes: &[u8], format: RdfFormat) -> Self {
        // Keep blank labels, which join the findings to the facts.
        let quads = RdfParser::from_format(format).for_slice(bytes);
        Self(quads.collect::<Result<_, _>>().unwrap())
    }
    fn nq(output: &Output) -> Self {
        Self::parse(&output.stdout, RdfFormat::NQuads)
    }
    fn objects(&self, subject: &Term, predicate: &str) -> Vec<Term> {
        let predicate = NamedNode::new(predicate).unwrap();
        self.0
            .iter()
            .filter(|q| TermRef::from(q.subject) == subject.as_ref() && q.predicate == predicate)
            .map(|q| q.object.into_owned())
            .collect()
    }
    fn object(&self, subject: &Term, predicate: &str) -> Term {
        let mut objects = self.objects(subject, predicate);
        assert_eq!(objects.len(), 1, "{subject} {predicate}: {objects:?}");
        objects.pop().unwrap()
    }
    fn typed(&self, class: &str) -> Vec<Term> {
        let class = NamedNode::new(class).unwrap();
        let ty = NamedNodeRef::new(RDF_TYPE).unwrap();
        self.0
            .iter()
            .filter(|q| q.predicate == ty && q.object == class.as_ref().into())
            .map(|q| q.subject.into_owned().into())
            .collect()
    }
    fn only(&self, class: &str) -> Term {
        let mut typed = self.typed(class);
        assert_eq!(typed.len(), 1, "{class}: {typed:?}");
        typed.pop().unwrap()
    }
    /// The graphs that hold metadata: those that type a run.
    fn run_graphs(&self) -> BTreeSet<String> {
        let activity = NamedNode::new(format!("{PROV}Activity")).unwrap();
        self.0
            .iter()
            .filter(|q| q.object == activity.as_ref().into())
            .map(|q| q.graph_name.to_string())
            .collect()
    }
    fn facts(&self) -> BTreeSet<String> {
        let graphs = self.run_graphs();
        self.0
            .iter()
            .filter(|q| !graphs.contains(&q.graph_name.to_string()))
            .map(|q| q.to_string())
            .collect()
    }
    /// Facts without blank nodes. Every closure has blank witnesses of its own.
    fn named_facts(&self) -> BTreeSet<String> {
        let facts = self.facts().into_iter();
        facts.filter(|quad| !quad.contains("_:")).collect()
    }
    fn metadata(&self) -> BTreeSet<String> {
        let graphs = self.run_graphs();
        self.0
            .iter()
            .filter(|q| graphs.contains(&q.graph_name.to_string()))
            .map(|q| q.to_string())
            .collect()
    }
    fn uses(&self, namespace: &str) -> bool {
        self.metadata().iter().any(|quad| {
            !quad.contains(&format!("<{PROV}Activity>")) && quad.contains(&format!("<{namespace}"))
        })
    }
    /// Check what SHACL requires of a report, and return its results.
    fn results(&self) -> Vec<Term> {
        let report = self.only(&format!("{SH}ValidationReport"));
        let results = self.objects(&report, &format!("{SH}result"));
        let conforms = self.object(&report, &format!("{SH}conforms"));
        assert_eq!(
            conforms,
            oxrdf::Literal::from(results.is_empty()).into(),
            "{results:?}"
        );
        let typed: BTreeSet<_> = self
            .typed(&format!("{SH}ValidationResult"))
            .iter()
            .map(Term::to_string)
            .collect();
        assert_eq!(typed, results.iter().map(Term::to_string).collect());
        for result in &results {
            for required in ["focusNode", "resultSeverity", "sourceConstraintComponent"] {
                self.object(result, &format!("{SH}{required}"));
            }
            for optional in ["resultPath", "value", "resultMessage"] {
                let found = self.objects(result, &format!("{SH}{optional}"));
                assert!(found.len() <= 1, "{found:?}");
            }
            for path in self.objects(result, &format!("{SH}resultPath")) {
                assert!(path.is_named_node());
            }
        }
        results
    }
    /// Check the description of one input against its bytes.
    fn assert_describes(&self, input: &Term, bytes: &[u8], media_type: &str) {
        let size = self.object(input, &format!("{DCAT}byteSize"));
        let expected = format!("\"{}\"^^<{XSD}nonNegativeInteger>", bytes.len());
        assert_eq!(size.to_string(), expected);
        assert_eq!(
            self.object(input, &format!("{DCAT}mediaType")).to_string(),
            format!("<https://www.iana.org/assignments/media-types/{media_type}>")
        );
        let checksum = self.object(input, &format!("{SPDX}checksum"));
        let hex: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            self.object(&checksum, &format!("{SPDX}checksumValue"))
                .to_string(),
            format!("\"{hex}\"^^<{XSD}hexBinary>")
        );
        assert_eq!(
            self.object(&checksum, &format!("{SPDX}algorithm"))
                .to_string(),
            format!("<{SPDX}checksumAlgorithm_sha256>")
        );
    }
    fn assert_time(&self, subject: &Term, predicate: &str) -> String {
        let Term::Literal(time) = self.object(subject, predicate) else {
            panic!("a time is a literal")
        };
        assert_eq!(time.datatype().as_str(), format!("{XSD}dateTime"));
        let datatype = RdfSelectedDatatype::Xsd(XsdDatatype::DateTime);
        assert!(datatype.interpret(time.value()).is_ok(), "{time}");
        time.value().to_owned()
    }
}

fn data() -> String {
    format!(
        "<urn:Dog> <{RDFS}subClassOf> <urn:Animal> .\n<urn:fido> <{RDF_TYPE}> <urn:Dog> .\n\
         <urn:fido> <urn:age> \"abc\"^^<{XSD}integer> .\n\
         _:b <urn:age> \"300\"^^<{XSD}integer> <urn:g> .\n\
         <urn:age> <{RDFS}range> <{XSD}byte> <urn:g> .\n"
    )
}

#[test]
fn stdin_is_described_and_findings_are_a_shacl_report() {
    let input = data();
    let output = run(input.as_bytes(), &QUALITY);
    let doc = Document::nq(&output);
    // The metadata comes last and is in one graph of its own.
    let graph = doc.run_graphs();
    assert_eq!(graph.len(), 1);
    let graph = graph.first().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let first = text.lines().position(|l| l.contains(graph)).unwrap();
    assert!(text.lines().skip(first).all(|l| l.contains(graph)));

    let activity = doc.only(&format!("{PROV}Activity"));
    let start = doc.assert_time(&activity, &format!("{PROV}startedAtTime"));
    let end = doc.assert_time(&activity, &format!("{PROV}endedAtTime"));
    assert!(start[..19] <= end[..19]);
    let agent = doc.object(&activity, &format!("{PROV}wasAssociatedWith"));
    assert_eq!(agent, doc.only(&format!("{PROV}SoftwareAgent")));
    let source = doc.object(&activity, &format!("{PROV}used"));
    assert_eq!(source, doc.only(&format!("{DCAT}Distribution")));
    doc.assert_describes(&source, input.as_bytes(), "application/n-quads");
    let result = doc.only(&format!("{DCAT}Dataset"));
    assert_eq!(
        doc.object(&result, &format!("{PROV}wasDerivedFrom")),
        source
    );
    assert_eq!(
        doc.object(&result, &format!("{PROV}wasGeneratedBy")),
        activity
    );
    // Stdin has no name, address or time of change.
    assert!(doc.typed(&format!("{RAW}File")).is_empty());
    for absent in [
        format!("{RAW}fileName"),
        format!("{DCAT}downloadURL"),
        format!("{DCTERMS}modified"),
    ] {
        assert!(doc.objects(&source, &absent).is_empty());
    }

    let mut seen = BTreeSet::new();
    for result in doc.results() {
        let get = |name: &str| doc.object(&result, &format!("{SH}{name}")).to_string();
        let graph = doc.objects(&result, &format!("{DCTERMS}source"));
        assert_eq!(get("resultPath"), "<urn:age>");
        seen.insert((
            get("focusNode").replace("input0_b", "b"),
            get("value"),
            get("sourceConstraintComponent"),
            graph.first().map(Term::to_string),
        ));
    }
    let expected = [
        (
            "<urn:fido>".to_owned(),
            format!("\"abc\"^^<{XSD}integer>"),
            format!("<{SH}DatatypeConstraintComponent>"),
            None,
        ),
        (
            "_:b".to_owned(),
            format!("\"300\"^^<{XSD}integer>"),
            "<https://ekgf.org/ontology/data-quality#ValueOutsideDatatype>".to_owned(),
            Some("<urn:g>".to_owned()),
        ),
    ];
    assert_eq!(seen, expected.into_iter().collect());
}

#[test]
fn every_kind_of_finding_makes_a_well_formed_result() {
    let input = format!(
        "<urn:x> <{RDF_TYPE}> <{XSD}byte> .\n<urn:x> <{RDF_TYPE}> <{XSD}string> .\n\
         <{XSD}byte> <{RDF_TYPE}> <{XSD}integer> .\n\
         <{XSD}integer> <{RDFS}subClassOf> <{XSD}byte> .\n\
         <urn:C> <{RDFS}subClassOf> <{XSD}byte> .\n<urn:p> <{RDFS}range> <urn:C> .\n\
         <urn:a> <urn:p> \"300\"^^<{XSD}integer> .\n\
         <urn:a> <urn:q> <<( <urn:b> <urn:p> \"x\"^^<{XSD}byte> )>> .\n"
    );
    let doc = Document::nq(&run(input.as_bytes(), &QUALITY));
    let constraints: BTreeSet<_> = doc
        .results()
        .iter()
        .map(|result| {
            let constraint = doc.object(result, &format!("{SH}sourceConstraintComponent"));
            let constraint = constraint.to_string();
            let name = constraint.trim_matches(['<', '>']);
            name.rsplit('#').next().unwrap().to_owned()
        })
        .collect();
    let expected = [
        "DatatypeConstraintComponent",
        "DatatypeUsedAsValue",
        "FalseDatatypeInclusion",
        "NoCommonDatatypeValue",
        "ValueOutsideDatatype",
    ];
    assert_eq!(constraints, expected.map(str::to_owned).into());
}

#[test]
fn files_are_described_with_their_origin() {
    let directory = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = directory.path().join(name);
        fs::write(&path, text).unwrap();
        path.canonicalize().unwrap()
    };
    let (a, b) = ("<urn:a> <urn:p> <urn:b> .", "<urn:a> <urn:p> <urn:c> .\n");
    let files = [
        (write("a b.ttl", a), a, "text/turtle"),
        (write("b.nt", b), b, "application/n-triples"),
        (write("copy.ttl", a), a, "text/turtle"),
    ];
    let mut paths: Vec<_> = files.iter().map(|(p, ..)| p.to_str().unwrap()).collect();
    paths.insert(0, "--record-paths");
    let doc = Document::nq(&run(b"", &paths));
    let sources = doc.typed(&format!("{RAW}File"));
    // Equal contents are one source, as in triplify.
    assert_eq!(sources.len(), 2);
    for source in &sources {
        let name = doc.object(source, &format!("{RAW}fileName")).to_string();
        let (path, text, media_type) = files
            .iter()
            .find(|(path, ..)| {
                name == format!("\"{}\"", path.file_name().unwrap().to_str().unwrap())
            })
            .unwrap();
        doc.assert_describes(source, text.as_bytes(), media_type);
        doc.assert_time(source, &format!("{DCTERMS}modified"));
        assert!(
            doc.objects(source, &format!("{DCAT}downloadURL"))
                .is_empty()
        );
        let url = doc.object(source, &format!("{PROV}atLocation"));
        let url = url::Url::parse(url.to_string().trim_matches(['<', '>'])).unwrap();
        let described = url.to_file_path().unwrap().canonicalize().unwrap();
        assert_eq!(&described, path);
    }
}

#[test]
fn each_option_leaves_out_its_own_kind() {
    let input = data();
    let kinds = |args: &[&str]| {
        let doc = Document::nq(&run(input.as_bytes(), &[&QUALITY[..], args].concat()));
        assert!(doc.facts().iter().any(|quad| quad.contains("<urn:Animal>")));
        [SH, PROV, DCAT].map(|namespace| doc.uses(namespace))
    };
    assert_eq!(kinds(&[]), [true, true, true]);
    assert!(!kinds(&["--no-quality"])[0]);
    let without_provenance = Document::nq(&run(
        input.as_bytes(),
        &[&QUALITY[..], &["--no-provenance"]].concat(),
    ));
    assert!(!without_provenance.uses(&format!("{PROV}was")));
    assert!(!without_provenance.uses(&format!("{PROV}startedAtTime")));
    assert_eq!(without_provenance.run_graphs().len(), 1);
    let without_distribution = Document::nq(&run(
        input.as_bytes(),
        &[&QUALITY[..], &["--no-distribution"]].concat(),
    ));
    assert!(!without_distribution.uses(SPDX));
    assert!(without_distribution.uses(&format!("{PROV}used")));
    for none in [
        &["--no-metadata"][..],
        &["--no-quality", "--no-provenance", "--no-distribution"],
    ] {
        let doc = Document::nq(&run(input.as_bytes(), &[&QUALITY[..], none].concat()));
        assert_eq!(doc.run_graphs().len(), 0);
        assert_eq!(doc.metadata().len(), 0);
    }
    // The findings are still counted for the user.
    let output = run(
        input.as_bytes(),
        &[&QUALITY[..], &["--no-metadata"]].concat(),
    );
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("2 data quality findings"), "{errors}");
}

#[test]
fn a_profile_without_checks_claims_no_conformance() {
    let doc = Document::nq(&run(data().as_bytes(), &["--rules", "rdfs-core"]));
    assert!(!doc.uses(SH));
    assert!(doc.uses(DCAT));
}

#[test]
fn a_clean_graph_conforms() {
    let doc = Document::nq(&run(b"<urn:a> <urn:p> <urn:b> .\n", &QUALITY));
    assert!(doc.results().is_empty());
}

#[test]
fn every_format_holds_the_same_metadata() {
    let input = "<urn:a> <urn:p> \"abc\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n";
    let mut sizes = BTreeSet::new();
    for (name, format, graphs) in [
        ("nq", RdfFormat::NQuads, 1),
        ("trig", RdfFormat::TriG, 1),
        ("nt", RdfFormat::NTriples, 0),
        ("ttl", RdfFormat::Turtle, 0),
    ] {
        let args = [&QUALITY[..], &["--output-format", name]].concat();
        let doc = Document::parse(&run(input.as_bytes(), &args).stdout, format);
        assert_eq!(doc.results().len(), 1);
        let named = doc
            .0
            .iter()
            .filter(|q| q.graph_name != oxrdf::GraphNameRef::DefaultGraph);
        assert_eq!(named.count() > 0, graphs == 1, "{name}");
        sizes.insert(doc.0.len());
    }
    assert_eq!(sizes.len(), 1);
}

#[test]
fn metadata_can_go_to_a_file_of_its_own() {
    let directory = tempfile::tempdir().unwrap();
    let path = |name: &str| directory.path().join(name).to_str().unwrap().to_owned();
    for buffered in [false, true] {
        for (name, format) in [("m.ttl", RdfFormat::Turtle), ("m.trig", RdfFormat::TriG)] {
            let file = path(name);
            let mut args = [&QUALITY[..], &["--metadata-output", &file]].concat();
            if buffered {
                args.push("--buffer-output");
            }
            let doc = Document::nq(&run(data().as_bytes(), &args));
            assert_eq!(doc.run_graphs().len(), 0);
            let metadata = Document::parse(&fs::read(&file).unwrap(), format);
            assert_eq!(metadata.results().len(), 2);
            metadata.only(&format!("{DCAT}Distribution"));
        }
    }
    let (facts, input) = (path("facts.nq"), path("input.nq"));
    fs::write(&input, data()).unwrap();
    for args in [
        &["--metadata-output", &facts, "-o", &facts][..],
        &["--metadata-output", &input],
        &["--metadata-output", "-"],
        &["--metadata-output", &path("m.unknown")],
        &["--metadata-output", &path("m.nq"), "--no-metadata"],
        &[
            "--metadata-output",
            &path("m.nq"),
            "--no-provenance",
            "--no-distribution",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args([&["--rules", "rdfs-core"], args, &[&input]].concat())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty());
    }
    assert_eq!(fs::read_to_string(&input).unwrap(), data());
    assert!(!Path::new(&path("m.nq")).exists());
}

#[test]
fn a_pipeline_keeps_one_record_per_run_and_infers_nothing_from_it() {
    // Each run renames blank nodes, so quads are compared without any.
    let input = data().replace("_:b", "<urn:b>");
    for profile in [&["--rules", "rdfs-core"][..], &QUALITY] {
        let plain = Document::nq(&run(
            input.as_bytes(),
            &[profile, &["--no-metadata"]].concat(),
        ))
        .named_facts();
        let mut previous = run(input.as_bytes(), profile);
        for runs in 2..=4 {
            let next = run(&previous.stdout, profile);
            let (before, after) = (Document::nq(&previous), Document::nq(&next));
            assert_eq!(after.run_graphs().len(), runs);
            assert!(after.metadata().is_superset(&before.metadata()));
            assert_eq!(after.named_facts().len(), plain.len());
            let activities = after.typed(&format!("{PROV}Activity"));
            let informed: Vec<_> = activities
                .iter()
                .map(|run| after.objects(run, &format!("{PROV}wasInformedBy")).len())
                .collect();
            // Each run names all earlier ones.
            assert_eq!(informed.iter().sum::<usize>(), runs * (runs - 1) / 2);
            previous = next;
        }
        // Selecting inferred facts does not lose the earlier records either.
        let inferred = run(
            &previous.stdout,
            &[profile, &["--emit", "inferred"]].concat(),
        );
        let (before, after) = (Document::nq(&previous), Document::nq(&inferred));
        assert!(after.metadata().is_superset(&before.metadata()));
        assert_eq!(after.run_graphs().len(), 5);
        assert!(
            !after
                .facts()
                .iter()
                .any(|q| q.contains("<urn:age> \"abc\""))
        );
    }
}

#[test]
fn a_record_without_provenance_is_recognized_too() {
    let first = run(
        data().replace("_:b", "<urn:b>").as_bytes(),
        &["--no-provenance", "--rules", "rdfs-core"],
    );
    let second = Document::nq(&run(&first.stdout, &["--rules", "rdfs-core"]));
    assert_eq!(second.run_graphs().len(), 2);
    let first = Document::nq(&first);
    assert_eq!(second.facts(), first.facts());
}

#[test]
fn provenance_data_of_the_user_is_ordinary_input() {
    // The graph is not the one that belongs to this activity.
    let graph = "<urn:uuid:5c146b14-3c52-8afd-938a-375d0df1fbf6>";
    let input = format!(
        "<urn:uuid:01a29847-ca26-739e-997a-454c2223c70b> <{RDF_TYPE}> <{PROV}Activity> {graph} .\n\
         <{PROV}Activity> <{RDFS}subClassOf> <urn:Event> {graph} .\n"
    );
    let output = run(input.as_bytes(), &["--no-metadata"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(&format!(
        "<urn:uuid:01a29847-ca26-739e-997a-454c2223c70b> <{RDF_TYPE}> <urn:Event> {graph} ."
    )));
}
