//! Persisted xsd:int and rdf:XMLLiteral source consistency survives reopen.
#![cfg(feature = "oxigraph-disk-tests")]
#[path = "schema_disk_support/graph.rs"]
#[allow(dead_code)]
mod graph;
#[path = "disk_literal_support/mod.rs"]
mod payloads;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdfs12FragmentLimits,
        Rdfs12NumericConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{LiteralRuleSelection, NumericLiteralDiagnostic},
};
use iri_rfc3987::Iri;
use oxigraph::store::Store;
use rdf_reasoning::{
    RdfSelectedDatatype as N, RdfSelectedValueError, RdfXmlLiteralError, XsdDatatype as Xd,
};
use rdf_structural_model::Literal;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{fs, task};

async fn open(path: &Path) -> Arc<Store> {
    let path = path.to_owned();
    Arc::new(
        task::spawn_blocking(move || Store::open(path))
            .await
            .unwrap()
            .unwrap(),
    )
}
async fn row(db: &Arc<Store>, name: &str, row: [u64; 3], present: bool) {
    let db = db.clone();
    let quad = graph::quad(row, &graph::name(name));
    task::spawn_blocking(move || {
        if present {
            db.insert(&quad)?
        } else {
            db.remove(&quad)?
        };
        db.flush()
    })
    .await
    .unwrap()
    .unwrap();
}
async fn close(db: Arc<Store>) {
    task::spawn_blocking(move || {
        assert_eq!(Arc::strong_count(&db), 1);
        db.flush()?;
        drop(db);
        Ok::<_, io::Error>(())
    })
    .await
    .unwrap()
    .unwrap();
}
async fn literal(f: &mut source_support::Fixture, path: &Path, iri: &str, text: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(iri.to_owned()).unwrap()).unwrap();
    // This fixture dictionary supplies bounded classification only; payload reads use files.
    let id = f.literal_metadata("", l.metadata().clone());
    fs::write(
        path.join(format!("{id}.json")),
        serde_json::to_vec(l.metadata()).unwrap(),
    )
    .await
    .unwrap();
    fs::write(path.join(format!("{id}.literal")), text)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn persisted_int_and_xml_literal_consistency_uses_selected_payloads_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "int-xml-model-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk:a");
    let p = f.iri("urn:disk:p");
    let zero = literal(&mut f, &path, N::Xsd(Xd::Int).iri(), "-2147483648").await;
    let inf = literal(&mut f, &path, N::XML_LITERAL_IRI, "<a b='1'>t</a>").await;
    let bad = literal(&mut f, &path, N::Xsd(Xd::Int).iri(), " 3 ").await;
    let bad_xml = literal(&mut f, &path, N::XML_LITERAL_IRI, "<").await;
    let access = payloads::Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = open(&path.join("db")).await;
    for name in ["urn:selected", "urn:frozen"] {
        row(&db, name, [a, p, zero], true).await;
        row(&db, name, [a, p, inf], true).await;
    }
    let config = source_support::config();
    let u = |n| NonZeroU32::new(n).unwrap();
    let checker = Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(u(8), u(8), u(16), NonZeroU64::new(100000).unwrap()),
            config.iri_bytes,
        ),
        config.structural,
    );
    let values = NumericValueLimits::new(64, 4096).unwrap();
    let selected = LiteralRuleSelection::new(&[N::Xsd(Xd::Int)]).with(N::XmlLiteral);
    let check = async |db: &Arc<Store>, name: &str| {
        checker
            .check_numeric_consistency(
                &graph::Graph::new(db, graph::name(name)),
                &access,
                selected,
                values,
            )
            .await
    };
    for name in ["urn:selected", "urn:frozen"] {
        assert!(matches!(
            check(&db, name).await.unwrap(),
            Rdfs12NumericConsistencyOutcome::Consistent { .. }
        ));
    }
    row(&db, "urn:selected", [a, p, bad], true).await;
    let Rdfs12NumericConsistencyOutcome::Inconsistent {
        diagnostic:
            NumericLiteralDiagnostic::SelectedLexical {
                rule, occurrence, ..
            },
        ..
    } = check(&db, "urn:selected").await.unwrap()
    else {
        panic!("persisted int lexical witness")
    };
    assert_eq!((rule, occurrence.root), (N::Xsd(Xd::Int), [a, p, bad]));
    assert!(matches!(
        check(&db, "urn:frozen").await.unwrap(),
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    close(db).await;
    let db = open(&path.join("db")).await;
    assert!(matches!(
        check(&db, "urn:selected").await.unwrap(),
        Rdfs12NumericConsistencyOutcome::Inconsistent { .. }
    ));
    row(&db, "urn:selected", [a, p, bad], false).await;
    row(&db, "urn:selected", [a, p, bad_xml], true).await;
    let Rdfs12NumericConsistencyOutcome::Inconsistent {
        diagnostic:
            NumericLiteralDiagnostic::SelectedLexical {
                rule,
                occurrence,
                error,
                ..
            },
        ..
    } = check(&db, "urn:selected").await.unwrap()
    else {
        panic!("persisted XMLLiteral lexical witness")
    };
    assert_eq!(
        (rule, occurrence.root, error),
        (
            N::XmlLiteral,
            [a, p, bad_xml],
            RdfSelectedValueError::XmlLiteral(RdfXmlLiteralError::InvalidLexical)
        )
    );
    row(&db, "urn:selected", [a, p, bad_xml], false).await;
    assert!(matches!(
        check(&db, "urn:selected").await.unwrap(),
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    fs::remove_file(path.join(format!("{zero}.literal")))
        .await
        .unwrap();
    assert!(check(&db, "urn:selected").await.is_err());
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}
