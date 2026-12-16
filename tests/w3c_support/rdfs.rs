//! Official default-map RDFS positives through the existing context and matcher.
#[allow(dead_code, unused_imports)]
#[path = "../source_support/mod.rs"]
mod source_support;
#[allow(dead_code)]
#[path = "../authored_support/syntax.rs"]
mod syntax;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
        Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
        SimpleEntailment,
    },
    reasoning::{
        Rdfs12Context, Rdfs12ContextOutcome, Rdfs12Source, Rdfs12SourceOutcome, ReasoningStore,
    },
};
use oxrdf::Triple;
use std::num::{NonZeroU32, NonZeroU64};
use syntax::Parser;

pub(super) enum Target {
    Graph(Vec<Triple>),
    Inconsistency,
}
pub(super) enum Decision {
    Proved(bool),
    Inconsistent,
    Unsupported,
}
enum Search {
    PositiveOnly,
    CheckedFragments,
}
pub(super) async fn check(input: Vec<Triple>, target: Vec<Triple>) -> Result<Option<bool>, String> {
    match run(input, Target::Graph(target), Search::PositiveOnly).await? {
        Decision::Proved(value) => Ok(Some(value)),
        Decision::Inconsistent | Decision::Unsupported => Ok(None),
    }
}
pub(super) async fn decide(input: Vec<Triple>, target: Target) -> Result<Decision, String> {
    run(input, target, Search::CheckedFragments).await
}
async fn run(input: Vec<Triple>, target: Target, search: Search) -> Result<Decision, String> {
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    parser.fixture.store.inner.asserted.extend(source);
    let mut diagnostics = source_support::Diagnostics::default();
    let Target::Graph(target) = target else {
        let source = parser
            .fixture
            .store
            .snapshot()
            .await
            .map_err(|e| format!("source snapshot: {e}"))?;
        let config = source_support::context_config();
        let fragment =
            Rdfs12FragmentLimits::new(config.source.traversal, limits(), config.source.iri_bytes);
        match Rdfs12SchemaEntailment::new(fragment, config.source.structural)
            .check_consistency(&source, &parser.fixture.access, 1_000_000)
            .await
            .map_err(|e| format!("source consistency model: {e}"))?
        {
            Rdfs12SchemaConsistencyOutcome::Consistent(_) => return Ok(Decision::Proved(false)),
            Rdfs12SchemaConsistencyOutcome::Inconsistent { .. } => {
                return Ok(Decision::Inconsistent);
            }
            Rdfs12SchemaConsistencyOutcome::Unsupported { .. } => {}
        }
        return match Rdfs12Source::new(source_support::config())
            .run(
                &mut parser.fixture.store,
                &parser.fixture.access,
                &mut diagnostics,
            )
            .await
            .map_err(|e| format!("source consistency: {e}"))?
        {
            Rdfs12SourceOutcome::Conflicting(_) => Ok(Decision::Inconsistent),
            // Completing selected checks with zero diagnostics does not certify consistency.
            Rdfs12SourceOutcome::Prepared(_) => Ok(Decision::Unsupported),
        };
    };
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| format!("target snapshot: {e}"))?;
    if matches!(search, Search::CheckedFragments)
        && let Some(entailed) = checked_fragments(&mut parser, &target).await?
    {
        return Ok(Decision::Proved(entailed));
    }
    match Rdfs12Context::new(source_support::context_config())
        .run(
            &mut parser.fixture.store,
            &parser.fixture.access,
            &target,
            &mut diagnostics,
        )
        .await
        .map_err(|e| format!("RDFS context: {e}"))?
    {
        Rdfs12ContextOutcome::SourceConflicting(_) => return Ok(Decision::Inconsistent),
        Rdfs12ContextOutcome::Prepared { .. } => {}
    }
    let closure = parser
        .fixture
        .store
        .snapshot()
        .await
        .map_err(|e| format!("closure snapshot: {e}"))?;
    let matched = SimpleEntailment::new(limits())
        .check(&closure, &target, &parser.fixture.access)
        .await
        .map_err(|e| format!("consistent matching: {e}"))?;
    // A failed positive proof search is inconclusive, never negative entailment.
    Ok(if matched.entailed {
        Decision::Proved(true)
    } else {
        Decision::Unsupported
    })
}
type SelectedSnapshot = <source_support::MemoryStore as ReasoningStore>::Snapshot;

// No positive-context search participates in this stronger-model negative proof.
pub(super) async fn refute(input: Vec<Triple>, target: Vec<Triple>) -> Result<bool, String> {
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    parser.fixture.store.inner.asserted.extend(source);
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| format!("target snapshot: {e}"))?;
    Ok(checked_fragments(&mut parser, &target).await? == Some(false))
}

async fn checked_fragments(
    parser: &mut Parser,
    target: &SelectedSnapshot,
) -> Result<Option<bool>, String> {
    let source = parser
        .fixture
        .store
        .snapshot()
        .await
        .map_err(|e| format!("source snapshot: {e}"))?;
    let config = source_support::context_config();
    let fragment =
        Rdfs12FragmentLimits::new(config.source.traversal, limits(), config.source.iri_bytes);
    match Rdfs12FragmentEntailment::new(fragment)
        .check(&source, target, &parser.fixture.access)
        .await
        .map_err(|e| format!("source fragment: {e}"))?
    {
        Rdfs12FragmentOutcome::Entailed(_) => return Ok(Some(true)),
        Rdfs12FragmentOutcome::NotEntailed { .. } => return Ok(Some(false)),
        Rdfs12FragmentOutcome::Unsupported { .. } => {}
    }
    match Rdfs12SchemaEntailment::new(fragment, config.source.structural)
        .run(
            &source,
            &mut parser.fixture.store,
            target,
            &parser.fixture.access,
        )
        .await
        .map_err(|e| format!("schema fragment: {e}"))?
    {
        Rdfs12SchemaOutcome::Entailed(_) => return Ok(Some(true)),
        Rdfs12SchemaOutcome::NotEntailed { .. } => return Ok(Some(false)),
        Rdfs12SchemaOutcome::Unsupported { .. } => {}
    }
    Ok(None)
}

fn limits() -> EntailmentLimits {
    EntailmentLimits::new(
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(256).unwrap(),
        NonZeroU64::new(2_000_000).unwrap(),
    )
}

async fn convert(
    parser: &mut Parser,
    triples: Vec<Triple>,
    scope: u8,
) -> Result<Vec<[u64; 3]>, String> {
    assert!(triples.len() <= 128, "bounded semantic adapter row limit");
    // bounded: at most 128 original fixture rows, sharing the capped syntax dictionary.
    let mut rows = Vec::new();
    for triple in triples {
        rows.push(
            parser
                .triple(triple, scope, 0)
                .await
                .map_err(|e| e.to_string())?,
        );
    }
    Ok(rows)
}

// Only positive value proofs transfer here; no RDFS-only seeds or negative rules.
pub(super) async fn numeric_proof(
    input: Vec<Triple>,
    target: Vec<Triple>,
    selected: &[xsd_datatypes::XsdNumericDatatype],
) -> Result<bool, String> {
    use inference_engine::entailment::{
        NumericProofOutcome, NumericProofSearch, NumericValueLimits,
    };
    let mut parser = Parser::new();
    let source = source_support::MemoryStore::new(convert(&mut parser, input, 0).await?)
        .snapshot()
        .await
        .map_err(|e| e.to_string())?;
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| e.to_string())?;
    let search = NumericProofSearch::new(
        selected,
        limits(),
        NumericValueLimits::new(32768, 1_000_000).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    match search
        .check(&source, &target, &parser.fixture.access)
        .await
        .map_err(|e| e.to_string())?
    {
        NumericProofOutcome::Proved(_) => Ok(true),
        NumericProofOutcome::Unsupported(_) => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::{Decision, Target, check, decide};
    use oxrdf::{NamedNode, Triple};

    #[tokio::test]
    async fn an_unproved_rdfs_target_remains_unsupported_instead_of_false() {
        let target = Triple::new(
            NamedNode::new("urn:missing:subject").unwrap(),
            NamedNode::new("urn:missing:predicate").unwrap(),
            NamedNode::new("urn:missing:object").unwrap(),
        );
        assert_eq!(check(Vec::new(), vec![target]).await.unwrap(), None);
    }

    #[tokio::test]
    async fn checked_negative_fragments_remain_distinct_from_positive_search() {
        let target = Triple::new(
            NamedNode::new("urn:missing:subject").unwrap(),
            NamedNode::new("urn:missing:predicate").unwrap(),
            NamedNode::new("urn:missing:object").unwrap(),
        );
        assert!(matches!(
            decide(Vec::new(), Target::Graph(vec![target]))
                .await
                .unwrap(),
            Decision::Proved(false)
        ));
    }

    #[tokio::test]
    async fn zero_supported_diagnostics_do_not_prove_source_consistency() {
        let datatype = Triple::new(
            NamedNode::new("urn:source:subject").unwrap(),
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
            NamedNode::new("http://www.w3.org/2001/XMLSchema#string").unwrap(),
        );
        assert!(matches!(
            decide(vec![datatype], Target::Inconsistency).await.unwrap(),
            Decision::Unsupported
        ));
    }

    #[tokio::test]
    async fn an_unrecognized_integer_literal_has_an_ordinary_schema_model() {
        let row = Triple::new(
            NamedNode::new("urn:source:subject").unwrap(),
            NamedNode::new("urn:source:predicate").unwrap(),
            oxrdf::Literal::new_typed_literal(
                "flargh",
                NamedNode::new("http://www.w3.org/2001/XMLSchema#integer").unwrap(),
            ),
        );
        assert!(matches!(
            decide(vec![row], Target::Inconsistency).await.unwrap(),
            Decision::Proved(false)
        ));
    }

    #[tokio::test]
    async fn an_ordinary_class_can_also_be_a_property_without_inconsistency() {
        let property = NamedNode::new("urn:source:property").unwrap();
        let class = NamedNode::new("urn:source:class").unwrap();
        let rows = vec![
            Triple::new(
                property.clone(),
                NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
                NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property").unwrap(),
            ),
            Triple::new(
                class,
                NamedNode::new("http://www.w3.org/2000/01/rdf-schema#subClassOf").unwrap(),
                property,
            ),
        ];
        assert!(matches!(
            decide(rows, Target::Inconsistency).await.unwrap(),
            Decision::Proved(false)
        ));
    }
}
