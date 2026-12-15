//! Consumer requirements shared by the CLI and the published RDF line codec.
#![cfg(feature = "cli")]

use iri_rfc3987::Iri;
use rdf_line_codec::{LineSyntax, LineWriter, RdfVersion};
use std::{
    io::Write,
    num::NonZeroUsize,
    process::{Command, Stdio},
};

fn nested(depth: usize) -> String {
    let mut object = String::from("<urn:leaf>");
    for _ in 0..depth {
        object = format!("<<( <urn:s> <urn:p> {object} )>>");
    }
    format!("<urn:root> <urn:claims> {object} .\n")
}

#[test]
fn cli_preserves_its_existing_depth_above_thirty_two() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--profile", "rdfs-subclass", "--emit", "asserted"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(nested(40).as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .matches("<<(")
            .count(),
        40
    );
}

#[tokio::test]
async fn shared_codec_preserves_the_cli_configured_depth() {
    let syntax = LineSyntax::new(
        Iri::parse_owned("urn:input:0".to_owned()).unwrap(),
        RdfVersion::V12,
        64,
    );
    let triple = syntax
        .parse_ntriple(nested(40).trim_end().as_bytes())
        .unwrap()
        .unwrap();
    let mut writer = LineWriter::new(
        Vec::new(),
        RdfVersion::V12,
        NonZeroUsize::new(8192).unwrap(),
        64,
    );
    writer.stage_ntriple(&triple).unwrap();
    writer.flush().await.unwrap();
    let bytes = writer.into_inner().unwrap();
    assert_eq!(
        String::from_utf8(bytes.clone())
            .unwrap()
            .matches("<<(")
            .count(),
        40
    );
    assert!(
        syntax
            .parse_ntriple(bytes.trim_ascii_end())
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn shared_writer_escapes_rdf12_controls_and_normalizes_language_case() {
    let syntax = LineSyntax::new(
        Iri::parse_owned("urn:input:0".to_owned()).unwrap(),
        RdfVersion::V12,
        64,
    );
    let triple = syntax
        .parse_ntriple(br#"<urn:s> <urn:p> "\b\f\u0001\u007F"@EN ."#)
        .unwrap()
        .unwrap();
    let mut writer = LineWriter::new(
        Vec::new(),
        RdfVersion::V12,
        NonZeroUsize::new(8192).unwrap(),
        64,
    );
    writer.stage_ntriple(&triple).unwrap();
    writer.flush().await.unwrap();
    let bytes = writer.into_inner().unwrap();
    assert!(bytes.windows(4).any(|part| part == br"\b\f"));
    assert!(bytes.ends_with(b"@en .\n"));
    assert!(
        !bytes
            .iter()
            .any(|byte| matches!(byte, 0..=8 | 11..=31 | 127))
    );
    let parsed = syntax
        .parse_ntriple(bytes.trim_ascii_end())
        .unwrap()
        .unwrap();
    let rdf_structural_model::Term::Literal(literal) = parsed.object() else {
        panic!("literal")
    };
    assert_eq!(literal.lexical(), "\u{8}\u{c}\u{1}\u{7f}");
}
