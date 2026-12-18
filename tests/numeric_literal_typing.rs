//! Native inspections provide shared numeric metadata without changing assertions.
#[allow(dead_code)]
mod source_support;
use inference_engine::reasoning::{
    Evidence, LiteralOccurrenceCursor, LiteralOccurrenceRead, LiteralReader, LiteralRole,
    LiteralTypingError, NumericLiteralDiagnostic, NumericLiteralTyper, Rdf12LiteralOccurrences,
    ReasoningStore, TripleSource,
};
use iri_rfc3987::Iri;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_structural_model::{Literal, LiteralMetadata};
use source_support::{Fixture, config};
use std::{io, num::NonZeroU64};
fn literal(f: &mut Fixture, d: N, text: &str) -> u64 {
    let metadata =
        Literal::typed(String::new(), Iri::parse_owned(d.iri().to_owned()).unwrap()).unwrap();
    f.literal_metadata(text, metadata.metadata().clone())
}
fn typer(selected: &[N], role: LiteralRole) -> NumericLiteralTyper {
    NumericLiteralTyper::new(
        selected,
        config().literals,
        32768,
        NonZeroU64::new(1_000_000).unwrap(),
        role,
    )
    .unwrap()
}
#[tokio::test]
async fn compiled_metadata_clauses_preserve_original_nested_occurrences_and_shared_evidence() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let i = literal(&mut f, N::Xsd(Xd::Integer), "01");
    let d = literal(&mut f, N::Xsd(Xd::Decimal), "1.0");
    let q = f.quoted([a, p, d]).await;
    f.store.inner.asserted.extend([[a, p, i], [a, p, q]]);
    let source = f.store.snapshot().await.unwrap();
    let mut cursor = Rdf12LiteralOccurrences::new(
        source.scan([None, None, None]).await.unwrap(),
        &f.access,
        LiteralRole::Source,
        config().traversal,
    );
    let report = typer(
        &[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)],
        LiteralRole::Source,
    )
    .run(&mut f.store, &mut cursor)
    .await
    .unwrap();
    assert_eq!(report.typing.inferred, 2);
    assert_eq!(report.typing.bytes, 5);
    assert_eq!(report.diagnostics, 0);
    assert_eq!(f.store.inner.asserted.len(), 2);
    for evidence in &f.store.inner.evidence {
        let Evidence::SelectedLiteral {
            rule,
            occurrence,
            lexical_bytes,
        } = &evidence.evidence
        else {
            panic!("numeric metadata provenance")
        };
        assert_eq!(occurrence.role, LiteralRole::Source);
        assert_eq!(evidence.triple[0], occurrence.literal);
        assert!(matches!(
            (rule, *lexical_bytes),
            (N::Xsd(Xd::Integer), 2) | (N::Xsd(Xd::Decimal), 3)
        ));
        let bytes = postcard::to_allocvec(&evidence.evidence).unwrap();
        assert_eq!(
            postcard::from_bytes::<Evidence<u64>>(&bytes).unwrap(),
            evidence.evidence
        );
    }
}
#[tokio::test]
async fn asserted_datatype_declarations_do_not_select_numeric_meaning() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let i = literal(&mut f, N::Xsd(Xd::Integer), "flargh");
    let integer = f.iri(N::Xsd(Xd::Integer).iri());
    let datatype = f.iri("http://www.w3.org/2000/01/rdf-schema#Datatype");
    f.store
        .inner
        .asserted
        .extend([[a, p, i], [integer, 1, datatype]]);
    let source = f.store.snapshot().await.unwrap();
    let mut cursor = Rdf12LiteralOccurrences::new(
        source.scan([None, None, None]).await.unwrap(),
        &f.access,
        LiteralRole::Source,
        config().traversal,
    );
    let report = typer(&[], LiteralRole::Source)
        .run(&mut f.store, &mut cursor)
        .await
        .unwrap();
    assert_eq!(report.typing.opaque, 1);
    assert_eq!(report.diagnostics, 0);
    assert!(f.store.inner.inferred.is_empty());
}
#[tokio::test]
async fn ill_typed_selected_literals_are_reported_after_eof_with_exact_phase() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let i = literal(&mut f, N::Xsd(Xd::Integer), "flargh");
    let root = [a, p, i];
    f.store.inner.asserted.insert(root);
    let source = f.store.snapshot().await.unwrap();
    let mut cursor = Rdf12LiteralOccurrences::new(
        source.scan([None, None, None]).await.unwrap(),
        &f.access,
        LiteralRole::Source,
        config().traversal,
    );
    let report = typer(&[N::Xsd(Xd::Integer)], LiteralRole::Source)
        .run(&mut f.store, &mut cursor)
        .await
        .unwrap();
    assert_eq!(report.diagnostics, 1);
    let Some(NumericLiteralDiagnostic::SelectedLexical {
        rule,
        occurrence,
        lexical_bytes,
        ..
    }) = report.first_diagnostic
    else {
        panic!("numeric lexical witness")
    };
    assert_eq!(rule, N::Xsd(Xd::Integer));
    assert_eq!(occurrence.literal, i);
    assert_eq!(occurrence.root, root);
    assert_eq!(occurrence.role, LiteralRole::Source);
    assert_eq!(lexical_bytes, 6);
    assert!(f.store.inner.inferred.is_empty());
}
struct FaultReader<R> {
    inner: R,
    fail: bool,
}
impl<R: LiteralReader<Error = io::Error>> LiteralReader for FaultReader<R> {
    type Error = io::Error;
    fn metadata(&self) -> LiteralMetadata<&str> {
        self.inner.metadata()
    }
    async fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out).await?;
        if n == 0 && self.fail {
            return Err(io::Error::other("late numeric reader failure"));
        }
        Ok(n)
    }
    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }
}
struct FaultCursor<C> {
    inner: C,
    key: u64,
}
impl<C: LiteralOccurrenceCursor<Term = u64, Error = io::Error>> LiteralOccurrenceCursor
    for FaultCursor<C>
{
    type Term = u64;
    type Error = io::Error;
    type Reader = FaultReader<C::Reader>;
    async fn next(&mut self) -> LiteralOccurrenceRead<u64, Self::Reader, io::Error> {
        Ok(self.inner.next().await?.map(|(occurrence, reader)| {
            let fail = occurrence.literal == self.key;
            (
                occurrence,
                FaultReader {
                    inner: reader,
                    fail,
                },
            )
        }))
    }
}
#[tokio::test]
async fn pending_lexical_diagnostics_do_not_survive_late_reader_or_source_eof_failure() {
    for late_reader in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let bad = literal(&mut f, N::Xsd(Xd::Integer), "flargh");
        let good = literal(&mut f, N::Xsd(Xd::Integer), "01");
        f.store.inner.asserted.extend([[a, p, bad], [a, p, good]]);
        f.store.inner.fail_cursor = !late_reader;
        let source = f.store.snapshot().await.unwrap();
        let cursor = Rdf12LiteralOccurrences::new(
            source.scan([None, None, None]).await.unwrap(),
            &f.access,
            LiteralRole::Source,
            config().traversal,
        );
        let mut cursor = FaultCursor {
            inner: cursor,
            key: if late_reader { good } else { u64::MAX },
        };
        assert!(
            typer(&[N::Xsd(Xd::Integer)], LiteralRole::Source)
                .run(&mut f.store, &mut cursor)
                .await
                .is_err()
        );
    }
}
#[tokio::test]
async fn role_mismatch_fails_before_reading_or_staging_numeric_metadata() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let i = literal(&mut f, N::Xsd(Xd::Integer), "01");
    f.store.inner.asserted.insert([a, p, i]);
    let source = f.store.snapshot().await.unwrap();
    let mut cursor = Rdf12LiteralOccurrences::new(
        source.scan([None, None, None]).await.unwrap(),
        &f.access,
        LiteralRole::TargetContext,
        config().traversal,
    );
    assert!(matches!(
        typer(&[N::Xsd(Xd::Integer)], LiteralRole::Source)
            .run(&mut f.store, &mut cursor)
            .await,
        Err(LiteralTypingError::RoleMismatch { .. })
    ));
    assert!(f.store.inner.inferred.is_empty());
}
