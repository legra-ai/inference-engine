//! Execute the installed Rust command against real files and OS pipes.
#![cfg(feature = "cli")]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
fn directory() -> PathBuf {
    tempfile::tempdir().unwrap().keep()
}

/// Facts only; `cli_metadata.rs` covers what the command adds to them.
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .arg("--no-metadata")
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn multiple_files_infer_subclass_membership_and_stdout_contains_only_rdf() {
    let p = directory();
    let schema = p.join("schema.ttl");
    let facts = p.join("facts.ttl");
    fs::write(
        &schema,
        "<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .",
    )
    .unwrap();
    fs::write(&facts, "<urn:Fido> a <urn:Dog> .").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        schema.to_str().unwrap(),
        facts.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(
        text.contains(
            "<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> ."
        )
    );
    assert!(
        text.contains("<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> .")
    );
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn late_parse_failure_leaves_no_stdout_and_preserves_existing_output() {
    let p = directory();
    let input = p.join("bad.ttl");
    let output = p.join("output.nq");
    fs::write(&input, "<urn:a> <urn:p> <urn:b> .\n<broken").unwrap();
    fs::write(&output, "previous result").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        "--buffer-output",
        input.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous result");
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn inference_stays_inside_named_graphs() {
    let p = directory();
    let input = p.join("graphs.nq");
    fs::write(&input,"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> <urn:g1> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> <urn:g2> .\n<urn:Rex> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> <urn:g1> .").unwrap();
    let o = run(&["--profile", "rdfs-subclass", input.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains(
        "<urn:Rex> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal> <urn:g1> ."
    ));
    assert!(
        !text.contains("<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Animal>")
    );
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn inferred_only_omits_assertions_and_asserted_duplicates_win() {
    let p = directory();
    let input = p.join("facts.ttl");
    fs::write(&input,"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> . <urn:Fido> a <urn:Dog> .").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        "--emit",
        "inferred",
        input.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8(o.stdout).unwrap().lines().count(), 1);
    fs::write(&input,"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> . <urn:Fido> a <urn:Dog>, <urn:Animal> .").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        "--emit",
        "inferred",
        input.to_str().unwrap(),
    ]);
    assert!(o.status.success());
    assert!(o.stdout.is_empty());
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn generalized_facts_are_projected_only_at_output_and_still_participate_in_reasoning() {
    let p = directory();
    let input = p.join("literal.ttl");
    fs::write(&input, r#"<urn:s> <urn:p> "text" ."#).unwrap();
    let o = run(&["--profile", "rdfs-core", input.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&o.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(rows.len() > 1);
    assert!(String::from_utf8_lossy(&o.stderr).contains("projection omitted"));
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn blank_labels_are_scoped_per_input_and_reused_within_the_same_input() {
    let p = directory();
    let a = p.join("a.ttl");
    let b = p.join("b.ttl");
    fs::write(&a, "_:x <urn:p> <urn:a> . _:x <urn:q> <urn:b> .").unwrap();
    fs::write(&b, "_:x <urn:r> <urn:c> .").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        a.to_str().unwrap(),
        b.to_str().unwrap(),
    ]);
    assert!(o.status.success());
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&o.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 3);
    let row = |p: &str| rows.iter().find(|q| q.predicate.as_str() == p).unwrap();
    assert_eq!(row("urn:p").subject, row("urn:q").subject);
    assert_ne!(row("urn:p").subject, row("urn:r").subject);
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn stdin_and_explicit_formats_work_without_rdf_on_stderr_or_diagnostics_on_stdout() {
    use std::{io::Write, process::Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--profile", "rdfs-subclass", "--input-format", "ttl", "-"])
        .arg("--no-metadata")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"<urn:a> <urn:p> <urn:b> .")
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success());
    assert_eq!(o.stdout, b"<urn:a> <urn:p> <urn:b> .\n");
}
#[test]
fn unsupported_profiles_formats_and_limits_fail_without_publishing_data() {
    let p = directory();
    let input = p.join("input.ttl");
    fs::write(&input, "<urn:a> <urn:p> <urn:b> .").unwrap();
    for option in [
        ["--max-steps", "1"],
        ["--max-input-bytes", "1"],
        ["--max-term-bytes", "1"],
        ["--max-output-bytes", "1"],
        ["--input-format", "unknown"],
    ] {
        let o = run(&[
            "--profile",
            "rdfs-subclass",
            "--buffer-output",
            input.to_str().unwrap(),
            option[0],
            option[1],
        ]);
        assert!(!o.status.success(), "{option:?}");
        assert!(o.stdout.is_empty());
    }
    let o = run(&["--profile", "owl2-rl", input.to_str().unwrap()]);
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    let datatype = [
        "--profile",
        "rdfs-core",
        "--ignore-datatype",
        "all",
        input.to_str().unwrap(),
    ];
    let o = run(&datatype);
    assert!(!o.status.success(), "rdfs-core has no datatype map");
    assert!(o.stdout.is_empty());
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn named_graphs_cannot_disappear_into_triple_output_and_trig_round_trips() {
    let p = directory();
    let input = p.join("input.nq");
    fs::write(&input, "<urn:a> <urn:p> <urn:b> <urn:g> .").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        input.to_str().unwrap(),
        "--output-format",
        "nt",
    ]);
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        input.to_str().unwrap(),
        "--output-format",
        "trig",
    ]);
    assert!(o.status.success());
    let rows = oxttl::TriGParser::new()
        .for_slice(&o.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].graph_name.to_string(), "<urn:g>");
    fs::remove_dir_all(p).unwrap();
}
#[test]
fn successful_file_output_replaces_the_previous_file_and_keeps_stdout_empty() {
    let p = directory();
    let input = p.join("in.ttl");
    let output = p.join("out.nt");
    fs::write(&input, "<urn:a> <urn:p> <urn:b> .").unwrap();
    fs::write(&output, "old").unwrap();
    let o = run(&[
        "--profile",
        "rdfs-subclass",
        "--buffer-output",
        input.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.stdout.is_empty());
    assert_eq!(
        fs::read_to_string(output).unwrap(),
        "<urn:a> <urn:p> <urn:b> .\n"
    );
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn reasoning_limits_preserve_existing_output_and_apply_across_graphs() {
    let p = directory();
    let input = p.join("input.nq");
    let output = p.join("out.nq");
    fs::write(&input,"<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> <urn:g1> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> <urn:g1> .\n<urn:Dog> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:Animal> <urn:g2> .\n<urn:Fido> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <urn:Dog> <urn:g2> .").unwrap();
    for cap in [["--max-inferred", "1"], ["--max-rounds", "1"]] {
        fs::write(&output, "previous result").unwrap();
        let o = run(&[
            "--profile",
            "rdfs-subclass",
            "--buffer-output",
            input.to_str().unwrap(),
            "-o",
            output.to_str().unwrap(),
            cap[0],
            cap[1],
        ]);
        assert!(!o.status.success());
        assert!(o.stdout.is_empty());
        assert_eq!(fs::read_to_string(&output).unwrap(), "previous result");
    }
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn rdf12_terms_round_trip_without_asserting_quoted_contents_or_normalizing_values() {
    let p = directory();
    let input = p.join("rdf12.ttl");
    fs::write(&input,"_:x <urn:claims> <<( _:x <urn:rel> \"مرحبا\"@ar--rtl )>> .\n<urn:s> <urn:p> \"+01\"^^<http://www.w3.org/2001/XMLSchema#integer> .").unwrap();
    let o = run(&["--profile", "rdfs-subclass", input.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rows = oxttl::NQuadsParser::new()
        .for_slice(&o.stdout)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    let quoted = rows
        .iter()
        .find(|q| q.predicate.as_str() == "urn:claims")
        .unwrap();
    let oxrdf::Term::Triple(inner) = &quoted.object else {
        panic!("triple term lost")
    };
    assert_eq!(quoted.subject, inner.subject);
    let oxrdf::Term::Literal(literal) = &inner.object else {
        panic!("directional literal lost")
    };
    assert_eq!(literal.value(), "مرحبا");
    assert_eq!(literal.language(), Some("ar"));
    assert!(literal.to_string().ends_with("@ar--rtl"));
    let numeric = rows
        .iter()
        .find(|q| q.predicate.as_str() == "urn:p")
        .unwrap();
    let oxrdf::Term::Literal(literal) = &numeric.object else {
        panic!("typed literal lost")
    };
    assert_eq!(literal.value(), "+01");
    fs::remove_dir_all(p).unwrap();
}

/// The prototype's passes and its rounds are two ways to one closure.
#[test]
fn closing_the_schema_first_gives_the_same_triples() {
    const SCHEMA: &str = "http://www.w3.org/2000/01/rdf-schema";
    let graphs = [
        // Only the typing of a subject brings in `rdfs:Resource`.
        "<http://a/x> <http://a/p> <http://a/y> .".to_owned(),
        // Only a derived statement uses the superproperty.
        format!(
            "<http://a/p> <{SCHEMA}#subPropertyOf> <http://a/q> .\n\
             <http://a/x> <http://a/p> <http://a/y> ."
        ),
        // The typing of `rdfs:Resource` has a consequence of its own.
        format!(
            "<{SCHEMA}#Resource> <{SCHEMA}#subClassOf> <http://a/D> .\n\
             <http://a/x> <http://a/p> <http://a/y> ."
        ),
        // Data that extends the schema.
        format!(
            "<http://a/sub> <{SCHEMA}#subPropertyOf> <{SCHEMA}#subClassOf> .\n\
             <http://a/C> <http://a/sub> <http://a/D> .\n\
             <http://a/x> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://a/C> ."
        ),
    ];
    let directory = directory();
    for (number, graph) in graphs.iter().enumerate() {
        let path = directory.join(format!("{number}.nt"));
        std::fs::write(&path, graph).unwrap();
        for profile in ["rdfs", "rdfs-core"] {
            let closure = |schema_first: bool| {
                let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
                if schema_first {
                    command.env("IE_EXPERIMENT_SCHEMA_FIRST", "1");
                }
                let arguments = ["--no-metadata", "--profile", profile];
                let output = command.args(arguments).arg(&path).output().unwrap();
                assert!(output.status.success());
                let text = String::from_utf8(output.stdout).unwrap();
                let lines = text.lines().map(str::to_owned);
                lines.collect::<std::collections::BTreeSet<_>>()
            };
            assert_eq!(closure(true), closure(false), "{profile}: {graph}");
        }
    }
}
