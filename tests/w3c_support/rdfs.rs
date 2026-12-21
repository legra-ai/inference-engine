//! Official default-map RDFS positives through the existing context and matcher.
#[allow(dead_code)]
#[path = "../closure_support/mod.rs"]
mod closure_support;
#[allow(dead_code, unused_imports)]
#[path = "../source_support/mod.rs"]
mod source_support;
#[allow(dead_code)]
#[path = "../authored_support/syntax.rs"]
mod syntax;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12ClosureOutcome, Rdfs12FragmentEntailment, Rdfs12FragmentLimits,
        Rdfs12FragmentOutcome, Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome, SimpleEntailment,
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
/// Materialize the RDFS closure and match the target in it. An inconsistent source
/// entails every target.
pub(super) async fn closure_holds(
    input: Vec<Triple>,
    target: Target,
    selected: inference_engine::reasoning::LiteralRuleSelection,
) -> Result<bool, String> {
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    parser.fixture.store.inner.asserted.extend(source);
    let (outcome, _) = closure_support::close(&mut parser.fixture, selected)
        .await
        .map_err(|e| format!("RDFS closure: {e}"))?;
    if matches!(outcome, Rdfs12ClosureOutcome::Inconsistent(_)) {
        return Ok(true);
    }
    let Target::Graph(target) = target else {
        return Ok(false);
    };
    let target = convert(&mut parser, target, 1).await?;
    let fixture = &mut parser.fixture;
    Ok(closure_support::matches(&mut fixture.store, &fixture.access, target, selected).await)
}

type SelectedSnapshot = <source_support::MemoryStore as ReasoningStore>::Snapshot;

/// Complete RDF-regime decision for triple-term-free graphs under the mandatory
/// map extended by `selected`. An inconsistency query runs against an empty target.
pub(super) async fn rdf_decide(
    input: Vec<Triple>,
    target: Target,
    selected: inference_engine::reasoning::LiteralRuleSelection,
) -> Result<Decision, String> {
    use inference_engine::entailment::{
        NumericValueLimits, Rdf12Entailment, Rdf12EntailmentConfig, Rdf12EntailmentOutcome,
        Rdf12SelectedMap, ValueModelLimits,
    };
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    parser.fixture.store.inner.asserted.extend(source);
    let rows = match target {
        Target::Graph(target) => convert(&mut parser, target, 1).await?,
        Target::Inconsistency => Vec::new(),
    };
    let target = source_support::MemoryStore::new(rows)
        .snapshot()
        .await
        .map_err(|e| format!("target snapshot: {e}"))?;
    let source = source_support::config();
    let config = Rdf12EntailmentConfig {
        axioms: source.axioms,
        traversal: source.traversal,
        inspection: source.inspection,
        literals: source.literals,
        properties: NonZeroU64::new(3000).unwrap(),
        conflicts: source.conflicts,
        search: limits(),
        iri_bytes: source.iri_bytes,
    };
    let map = Rdf12SelectedMap::new(
        selected,
        NumericValueLimits::new(32768, 1_000_000).unwrap(),
        NonZeroU64::new(2_000_000).unwrap(),
        ValueModelLimits::new(
            NonZeroU32::new(256).unwrap(),
            NonZeroU32::new(256).unwrap(),
            NonZeroU64::new(4096).unwrap(),
            NonZeroU64::new(100_000).unwrap(),
        ),
    );
    let mut diagnostics = source_support::Diagnostics::default();
    Ok(
        match Rdf12Entailment::new(config)
            .with_selected(map)
            .run(
                &mut parser.fixture.store,
                &target,
                &parser.fixture.access,
                &mut diagnostics,
            )
            .await
            .map_err(|e| format!("RDF entailment: {e}"))?
        {
            Rdf12EntailmentOutcome::Entailed(_) => Decision::Proved(true),
            Rdf12EntailmentOutcome::NotEntailed { .. } => Decision::Proved(false),
            Rdf12EntailmentOutcome::Inconsistent(_) => Decision::Inconsistent,
            Rdf12EntailmentOutcome::Unsupported { .. } => Decision::Unsupported,
        },
    )
}

/// Positive-only datatype-aware simple matching; a missing proof is no verdict.
pub(super) async fn simple_numeric_prove(
    input: Vec<Triple>,
    target: Vec<Triple>,
    selected: inference_engine::reasoning::LiteralRuleSelection,
) -> Result<Option<bool>, String> {
    use inference_engine::entailment::{
        NumericProofOutcome, NumericProofSearch, NumericValueLimits,
    };
    let mut parser = Parser::new();
    let source = source_support::MemoryStore::new(convert(&mut parser, input, 0).await?)
        .snapshot()
        .await
        .map_err(|e| format!("source snapshot: {e}"))?;
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| format!("target snapshot: {e}"))?;
    let search = NumericProofSearch::new(
        selected,
        limits(),
        NumericValueLimits::new(32768, 1_000_000).unwrap(),
    );
    Ok(
        match search
            .check(&source, &target, &parser.fixture.access)
            .await
            .map_err(|e| format!("datatype proof: {e}"))?
        {
            NumericProofOutcome::Proved(_) => Some(true),
            NumericProofOutcome::Unsupported(_) => None,
        },
    )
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
        // Positive-only search reports no inconsistency verdicts.
        Rdfs12SchemaOutcome::Inconsistent { .. } | Rdfs12SchemaOutcome::Unsupported { .. } => {}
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

// Only RDF-native positive phases transfer to RDF requests. RDFS source core is
// used only when the manifest actually requests RDFS.
pub(super) async fn numeric_decide(
    input: Vec<Triple>,
    target: Target,
    selected: inference_engine::reasoning::LiteralRuleSelection,
    rdfs: bool,
) -> Result<Decision, String> {
    use inference_engine::{
        entailment::{
            NumericProofOutcome, NumericProofSearch, NumericValueLimits, Rdfs12FragmentRestriction,
            Rdfs12NumericConsistencyOutcome, ValueModelLimits,
        },
        reasoning::{
            LiteralRole, NumericLiteralTyper, Rdf12LiteralOccurrences, Rdfs12NumericSource,
            Rdfs12NumericSourceOutcome, TripleSource,
        },
    };
    let rules = selected;
    let values_selection = selected;
    let config = source_support::config();
    let values = NumericValueLimits::new(32768, 1_000_000).unwrap();
    let work = NonZeroU64::new(2_000_000).unwrap();
    let mut parser = Parser::new();
    let source = convert(&mut parser, input, 0).await?;
    parser.fixture.store.inner.asserted.extend(source);
    let original = parser
        .fixture
        .store
        .snapshot()
        .await
        .map_err(|e| e.to_string())?;
    let fragment = Rdfs12FragmentLimits::new(config.traversal, limits(), config.iri_bytes);
    let schema = Rdfs12SchemaEntailment::new(fragment, config.structural);
    if matches!(target, Target::Inconsistency) {
        if !rdfs {
            return Ok(Decision::Unsupported);
        }
        match schema
            .check_numeric_consistency(&original, &parser.fixture.access, rules, values)
            .await
            .map_err(|e| e.to_string())?
        {
            Rdfs12NumericConsistencyOutcome::Consistent { .. } => {
                return Ok(Decision::Proved(false));
            }
            Rdfs12NumericConsistencyOutcome::Inconsistent { .. } => {
                return Ok(Decision::Inconsistent);
            }
            Rdfs12NumericConsistencyOutcome::Unsupported { .. } => {}
        }
    }
    if let Target::Graph(target) = &target {
        // A target with an ill-typed selected literal has no model in this datatype
        // map; a source with a checked RDFS model (also an RDF model) does not entail it.
        let goal = source_support::MemoryStore::new(convert(&mut parser, target.clone(), 1).await?)
            .snapshot()
            .await
            .map_err(|e| e.to_string())?;
        let mut cursor = Rdf12LiteralOccurrences::new(
            goal.scan([None, None, None])
                .await
                .map_err(|e| e.to_string())?,
            &parser.fixture.access,
            LiteralRole::TargetContext,
            config.traversal,
        );
        // Discarded scratch: only the completed lexical diagnostics count is used.
        let mut scratch = source_support::MemoryStore::new([]);
        let inspected = NumericLiteralTyper::new(
            rules,
            config.literals,
            32768,
            work,
            LiteralRole::TargetContext,
        )
        .map_err(|e| e.to_string())?
        .run(&mut scratch, &mut cursor)
        .await
        .map_err(|e| e.to_string())?;
        if inspected.diagnostics != 0
            && matches!(
                schema
                    .check_numeric_consistency(&original, &parser.fixture.access, rules, values)
                    .await
                    .map_err(|e| e.to_string())?,
                Rdfs12NumericConsistencyOutcome::Consistent { .. }
            )
        {
            return Ok(Decision::Proved(false));
        }
    }
    if rdfs && let Target::Graph(target) = &target {
        // The checked schema model under the selected map; literal-free inputs only.
        let goal = source_support::MemoryStore::new(convert(&mut parser, target.clone(), 1).await?)
            .snapshot()
            .await
            .map_err(|e| e.to_string())?;
        match schema
            .run_selected(
                &original,
                &mut parser.fixture.store,
                &goal,
                &parser.fixture.access,
                rules,
                ValueModelLimits::new(
                    NonZeroU32::new(256).unwrap(),
                    NonZeroU32::MIN,
                    NonZeroU64::new(4096).unwrap(),
                    NonZeroU64::new(100_000).unwrap(),
                ),
            )
            .await
            .map_err(|e| e.to_string())?
        {
            Rdfs12SchemaOutcome::Entailed(_) => return Ok(Decision::Proved(true)),
            Rdfs12SchemaOutcome::NotEntailed { .. } => return Ok(Decision::Proved(false)),
            Rdfs12SchemaOutcome::Inconsistent { .. } => return Ok(Decision::Inconsistent),
            Rdfs12SchemaOutcome::Unsupported { .. } => {}
        }
    }
    if !rdfs && let Target::Graph(target) = &target {
        // Only a completed countermodel or a refused source form transfers to RDF.
        let goal = source_support::MemoryStore::new(convert(&mut parser, target.clone(), 1).await?)
            .snapshot()
            .await
            .map_err(|e| e.to_string())?;
        match Rdfs12FragmentEntailment::new(fragment)
            .check_numeric(
                &original,
                &goal,
                &parser.fixture.access,
                values_selection,
                values,
            )
            .await
            .map_err(|e| e.to_string())?
        {
            Rdfs12FragmentOutcome::NotEntailed { .. } => return Ok(Decision::Proved(false)),
            Rdfs12FragmentOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::IllTypedLiteral,
                occurrence,
            } => {
                return Ok(if occurrence.role == LiteralRole::Source {
                    Decision::Inconsistent
                } else {
                    Decision::Unsupported
                });
            }
            Rdfs12FragmentOutcome::Entailed(_) | Rdfs12FragmentOutcome::Unsupported { .. } => {}
        }
    }
    if rdfs {
        if matches!(
            Rdfs12NumericSource::new(rules, config, values, work)
                .run(&mut parser.fixture.store, &parser.fixture.access)
                .await
                .map_err(|e| e.to_string())?,
            Rdfs12NumericSourceOutcome::Conflicting { .. }
        ) {
            return Ok(Decision::Inconsistent);
        }
    } else {
        let mut cursor = Rdf12LiteralOccurrences::new(
            original
                .scan([None, None, None])
                .await
                .map_err(|e| e.to_string())?,
            &parser.fixture.access,
            LiteralRole::Source,
            config.traversal,
        );
        let inspected =
            NumericLiteralTyper::new(rules, config.literals, 32768, work, LiteralRole::Source)
                .map_err(|e| e.to_string())?
                .run(&mut parser.fixture.store, &mut cursor)
                .await
                .map_err(|e| e.to_string())?;
        if inspected.diagnostics != 0 {
            return Ok(Decision::Inconsistent);
        }
    }
    let Target::Graph(target) = target else {
        return Ok(Decision::Unsupported);
    };
    let target = source_support::MemoryStore::new(convert(&mut parser, target, 1).await?)
        .snapshot()
        .await
        .map_err(|e| e.to_string())?;
    let mut cursor = Rdf12LiteralOccurrences::new(
        target
            .scan([None, None, None])
            .await
            .map_err(|e| e.to_string())?,
        &parser.fixture.access,
        LiteralRole::TargetContext,
        config.traversal,
    );
    let inspected = NumericLiteralTyper::new(
        rules,
        config.literals,
        32768,
        work,
        LiteralRole::TargetContext,
    )
    .map_err(|e| e.to_string())?
    .run(&mut parser.fixture.store, &mut cursor)
    .await
    .map_err(|e| e.to_string())?;
    if inspected.diagnostics != 0 {
        return Ok(Decision::Unsupported);
    }
    let source = parser
        .fixture
        .store
        .snapshot()
        .await
        .map_err(|e| e.to_string())?;
    match NumericProofSearch::new(selected, limits(), values)
        .check(&source, &target, &parser.fixture.access)
        .await
        .map_err(|e| e.to_string())?
    {
        NumericProofOutcome::Proved(_) => Ok(Decision::Proved(true)),
        NumericProofOutcome::Unsupported(_) => Ok(Decision::Unsupported),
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
