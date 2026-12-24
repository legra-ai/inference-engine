//! The typings that follow from the terms of a graph alone.
use super::{Rdfs12Closure, Rdfs12ClosureError, Rdfs12ClosureReport, constants::ProgramTerms};
use crate::{
    entailment::{
        Rdf12SelectedMap,
        rdf::{MembershipTyper, SelectedReads, Unvalued},
        values::RDF_TYPE,
    },
    reasoning::{
        LiteralRole, LiteralTermAccess, LiteralTyping, Rdf12LiteralOccurrences, Rdf12LiteralTyper,
        Rdf12OccurrenceCursor, Rdf12OccurrenceTyper, Rdfs12SourceError, ReasoningError,
        ReasoningStore, Roots, TripleSource,
    },
};

impl Rdfs12Closure {
    // GrdfD1 with the datatype iff-condition, rdfD2 and rdfs4. No rule creates a
    // literal or a triple term, and those that a program of the caller names are known,
    // so one pass before the rules is enough.
    pub(super) async fn type_terms<S, A>(
        &self,
        store: &mut S,
        (source, named): (&S::Snapshot, &ProgramTerms<S::Term, S::Error>),
        access: &A,
        mut reads: Option<&mut SelectedReads>,
        unvalued: Unvalued,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        if !named.is_empty() {
            let reads = reads.as_deref_mut();
            self.read_literals(store, named, access, reads, unvalued, report)
                .await?;
            self.type_occurrences(store, named, access, report).await?;
        }
        if let Some(inferred) = self.type_known_literals(store, source, unvalued).await? {
            report.add(|r| &mut r.inferred, inferred)?;
        } else {
            self.read_literals(store, source, access, reads, unvalued, report)
                .await?;
        }
        // The rules type every term that is not in a triple term. The union includes
        // the axioms, whose terms appear in the closure too.
        let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        self.type_occurrences(store, &view, access, report).await
    }
    /// Type the terms inside triple terms.
    async fn type_occurrences<S, G, A>(
        &self,
        store: &mut S,
        graph: &G,
        access: &A,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let roots = Roots::TripleTerms.of(graph).await?;
        let limits = self.config.traversal;
        let mut terms = Rdf12OccurrenceCursor::new(roots, access, LiteralRole::Source, limits);
        let inferred = self.config.structural.inferred();
        let typed = Rdf12OccurrenceTyper::new(inferred, LiteralRole::Source)
            .run(store, &mut terms)
            .await
            .map_err(Rdfs12SourceError::Occurrences)?;
        report.add(|r| &mut r.inferred, typed.inferred)
    }

    /// Have the store type the literals, if it knows their datatypes.
    async fn type_known_literals<S: ReasoningStore>(
        &self,
        store: &mut S,
        source: &S::Snapshot,
        unvalued: Unvalued,
    ) -> Result<Option<u64>, ReasoningError<S::Error>> {
        let (map, _) = Rdf12SelectedMap::value_map(self.selected);
        let rdf_type = store.resolve_iri(RDF_TYPE).await;
        let rdf_type = rdf_type.map_err(ReasoningError::Storage)?;
        // bounded: one per mapped datatype.
        let mut classes = Vec::new();
        for datatype in map.iter() {
            let class = store.resolve_iri(datatype.iri()).await;
            classes.push((datatype, class.map_err(ReasoningError::Storage)?));
        }
        let typing = LiteralTyping {
            source,
            rdf_type,
            classes,
            tolerant: unvalued == Unvalued::Skip,
        };
        let typed = store.type_literals(typing).await;
        typed.map_err(ReasoningError::Storage)
    }

    /// Read every literal and type it by its value.
    async fn read_literals<S, G, A>(
        &self,
        store: &mut S,
        source: &G,
        access: &A,
        reads: Option<&mut SelectedReads>,
        unvalued: Unvalued,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut literals =
            Rdf12LiteralOccurrences::new(roots, access, LiteralRole::Source, config.traversal);
        let typed = Rdf12LiteralTyper::new(config.literals, LiteralRole::Source)
            .skip_ill_typed(unvalued == Unvalued::Skip)
            .run(store, &mut literals)
            .await
            .map_err(Rdfs12SourceError::Literals)?;
        report.add(|r| &mut r.inferred, typed.inferred)?;
        report.add(|r| &mut r.lexical_bytes, typed.bytes)?;
        if let Some(reads) = reads {
            let typed = MembershipTyper {
                reads,
                traversal: config.traversal,
                occurrences: config.literals.occurrences(),
                inferred: config.literals.inferred(),
                unvalued,
            }
            .run(store, source, access)
            .await?;
            report.add(|r| &mut r.inferred, typed)?;
        }
        Ok(())
    }
}
