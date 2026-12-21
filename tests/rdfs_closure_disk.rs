//! The materialized RDFS closure of a persisted graph, read back after reopening.
#![cfg(feature = "oxigraph-disk-tests")]
#[allow(dead_code)]
mod closure_support;
#[path = "schema_disk_support/graph.rs"]
#[allow(dead_code)]
mod graph;
#[path = "disk_literal_support/mod.rs"]
mod payloads;
#[allow(dead_code)]
mod source_support;
#[path = "schema_disk_support/store.rs"]
#[allow(dead_code)]
mod store;
use closure_support::{closure, collect};
use inference_engine::{
    entailment::{PropositionTypings, Rdfs12ClosureOutcome, Rdfs12PropositionView},
    reasoning::{LiteralRuleSelection, Rdf12SourceDiagnostic, TripleSource},
};
use iri_rfc3987::Iri;
use oxigraph::store::Store;
use rdf_reasoning::{RdfMappedDatatype, RdfSelectedDatatype as N, XsdDatatype as D};
use rdf_structural_model::Literal;
use source_support::{Diagnostics, Fixture};
use std::{path::Path, sync::Arc};
use tokio::{fs, task};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

async fn open(path: &Path) -> Arc<Store> {
    let path = path.to_owned();
    // Audited async boundary: opening a RocksDB store can read disk.
    task::spawn_blocking(move || Arc::new(Store::open(path).unwrap()))
        .await
        .unwrap()
}
async fn insert(db: &Arc<Store>, name: &str, rows: &[[u64; 3]]) {
    let quads: Vec<_> = rows
        .iter()
        .map(|row| graph::quad(*row, &graph::name(name)))
        .collect();
    let db = db.clone();
    // Audited async boundary: durable fixture rows and one flush.
    task::spawn_blocking(move || {
        for quad in &quads {
            db.insert(quad).unwrap();
        }
        db.flush().unwrap();
    })
    .await
    .unwrap();
}
async fn close(db: Arc<Store>) {
    // Audited async boundary: flush and release the only RocksDB handle.
    task::spawn_blocking(move || {
        assert_eq!(Arc::strong_count(&db), 1);
        db.flush().unwrap();
    })
    .await
    .unwrap();
}
async fn integer(f: &mut Fixture, path: &Path, text: &str) -> u64 {
    let datatype = Iri::parse_owned(D::Integer.iri().to_owned()).unwrap();
    let literal = Literal::typed(String::new(), datatype).unwrap();
    let id = f.literal_metadata("", literal.metadata().clone());
    let metadata = serde_json::to_vec(literal.metadata()).unwrap();
    fs::write(path.join(format!("{id}.json")), metadata)
        .await
        .unwrap();
    fs::write(path.join(format!("{id}.literal")), text)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn a_persisted_closure_survives_reopen_and_answers_propositions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let mut f = Fixture::new();
    let [s, p, q, class, claim] = ["s", "p", "q", "C", "Claim"].map(|n| f.iri(&format!("urn:{n}")));
    let ty = f.iri(&format!("{RDF}type"));
    let sub_class = f.iri(&format!("{RDFS}subClassOf"));
    let sub_property = f.iri(&format!("{RDFS}subPropertyOf"));
    let range = f.iri(&format!("{RDFS}range"));
    let proposition = f.iri(&format!("{RDFS}Proposition"));
    let byte = f.iri(D::Byte.iri());
    let small = integer(&mut f, path, "007").await;
    let large = integer(&mut f, path, "300").await;
    let quoted = f.quoted([s, p, small]).await;
    let Fixture {
        store: metadata,
        access: terms,
    } = f;
    let access = payloads::Access {
        terms: &terms,
        directory: path,
        cancel: metadata.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = open(&path.join("db")).await;
    let source = [
        [s, p, small],
        [s, q, quoted],
        [p, sub_property, q],
        [byte, sub_class, class],
        [proposition, sub_class, claim],
    ];
    insert(&db, "urn:closed", &source).await;
    insert(&db, "urn:conflicting", &source).await;
    insert(&db, "urn:conflicting", &[[s, p, large], [q, range, byte]]).await;
    close(db).await;

    let selected = LiteralRuleSelection::new(&[N::Xsd(D::Integer), N::Xsd(D::Byte)]);
    let db = open(&path.join("db")).await;
    let mut diagnostics = Diagnostics::default();
    let metadata = {
        let mut scratch = store::Scratch::new(&db, graph::name("urn:closed"), metadata);
        let outcome = closure(selected)
            .run(&mut scratch, &access, &mut diagnostics)
            .await
            .unwrap();
        assert!(
            matches!(outcome, Rdfs12ClosureOutcome::Closed(report)
                if report.confined == 0 && report.propositions == PropositionTypings::Complete),
            "{outcome:?}"
        );
        scratch.metadata
    };
    close(db).await;

    // The closure is read back from disk, not from anything the run retained.
    let db = open(&path.join("db")).await;
    let mut scratch = store::Scratch::new(&db, graph::name("urn:conflicting"), metadata);
    let stored = graph::Graph::new(&db, graph::name("urn:closed"));
    for row in [[s, q, small], [small, ty, byte], [small, ty, class]] {
        assert!(collect(&stored, row.map(Some)).await.contains(&row));
    }
    let typing = [quoted, ty, claim];
    assert!(collect(&stored, typing.map(Some)).await.is_empty());
    let view = Rdfs12PropositionView::open(&mut scratch, &stored, &access)
        .await
        .unwrap();
    assert!(collect(&view, typing.map(Some)).await.contains(&typing));
    {
        let _: &dyn Send = &view.scan([None, Some(ty), None]).await.unwrap();
    }
    drop(stored);

    let outcome = closure(selected)
        .run(&mut scratch, &access, &mut diagnostics)
        .await
        .unwrap();
    assert!(matches!(outcome, Rdfs12ClosureOutcome::Inconsistent(_)));
    assert_eq!(
        diagnostics.0,
        [Rdf12SourceDiagnostic::LiteralOutsideDatatype {
            literal: large,
            datatype: RdfMappedDatatype::Selected(N::Xsd(D::Byte)),
        }]
    );
    drop(scratch);
    drop(access);
    close(db).await;
}
