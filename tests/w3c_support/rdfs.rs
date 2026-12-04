//! Official default-map RDFS positives through the existing context and matcher.
#[allow(dead_code, unused_imports)]
#[path = "../source_support/mod.rs"]
mod source_support;
#[allow(dead_code)]
#[path = "../authored_support/syntax.rs"]
mod syntax;
use inference_engine::{
    entailment::{EntailmentLimits, SimpleEntailment},
    reasoning::{Rdfs12Context, Rdfs12ContextOutcome, ReasoningStore},
};
use oxrdf::Triple;
use std::num::{NonZeroU32, NonZeroU64};
use syntax::Parser;

pub(super) async fn check(input: Vec<Triple>, target: Vec<Triple>) -> Result<Option<bool>, String> {
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| format!("target snapshot: {e}"))?;
    parser.fixture.store.inner.asserted.extend(source);
    let mut diagnostics = source_support::Diagnostics::default();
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
        Rdfs12ContextOutcome::SourceConflicting(_) => return Ok(None),
        Rdfs12ContextOutcome::Prepared { .. } => {}
    }
    let closure = parser
        .fixture
        .store
        .snapshot()
        .await
        .map_err(|e| format!("closure snapshot: {e}"))?;
    let limits = EntailmentLimits::new(
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(256).unwrap(),
        NonZeroU64::new(2_000_000).unwrap(),
    );
    let matched = SimpleEntailment::new(limits)
        .check(&closure, &target, &parser.fixture.access)
        .await
        .map_err(|e| format!("consistent matching: {e}"))?;
    // A failed positive proof search is inconclusive, never negative entailment.
    Ok(matched.entailed.then_some(true))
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

#[cfg(test)]
mod tests {
    use super::check;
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
}
