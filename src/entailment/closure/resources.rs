use super::{PropositionTypings, Rdfs12ClosureError};
use crate::{
    entailment::{
        EntailmentTerms,
        values::{TypedResources, ValueCatalogue, ValueTerms},
    },
    reasoning::{
        LiteralTermAccess, Rdf12SourceDiagnostic, ReasoningError, ReasoningStore, TripleCursor,
        TripleSource,
    },
};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};

pub(super) const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

/// Term access in which only literals of a mapped datatype have a fixed value.
///
/// Any other literal denotes an unknown resource, like an IRI, so a datatype
/// typing constrains it in the same way.
pub(super) struct MappedLiterals<'a, A> {
    pub access: &'a A,
    pub map: RdfMappedDatatypeSet,
}
impl<A: LiteralTermAccess> MappedLiterals<'_, A> {
    /// Whether the value of a literal is in a datatype, so that a typing of it is no error.
    ///
    /// The value decides and not how it is written: 1.0 is an integer. `false` also stands for
    /// a value that nobody knows.
    pub async fn is_in(
        &self,
        literal: &A::Term,
        datatype: RdfMappedDatatype,
    ) -> Result<bool, A::Error> {
        let known = self.access.datatypes_of_value(literal).await?;
        Ok(known.is_some_and(|known| known.contains(datatype)))
    }
}
impl<A: EntailmentTerms> EntailmentTerms for MappedLiterals<'_, A> {
    type Term = A::Term;
    type Error = A::Error;
    async fn is_blank(&self, term: &A::Term) -> Result<bool, A::Error> {
        self.access.is_blank(term).await
    }
    async fn triple_term(&self, term: &A::Term) -> Result<Option<[A::Term; 3]>, A::Error> {
        self.access.triple_term(term).await
    }
    fn is_cancelled(&self) -> bool {
        self.access.is_cancelled()
    }
}
impl<A: LiteralTermAccess> ValueTerms for MappedLiterals<'_, A> {
    async fn is_literal(&self, term: &A::Term) -> Result<bool, A::Error> {
        self.access.has_datatype_in(term, self.map).await
    }
}

/// Checks on one finished closure.
pub(super) struct Survey<'a, S: TripleSource, A> {
    /// The asserted graph.
    pub source: &'a S,
    /// The graph with its axioms and value-based literal typings, before rules.
    pub typed: &'a S,
    pub closure: &'a S,
    pub catalogue: &'a ValueCatalogue<S::Term>,
    pub terms: &'a A,
}
impl<S, A> Survey<'_, S, MappedLiterals<'_, A>>
where
    S: TripleSource,
    A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
{
    /// The first derived literal typing that contradicts the literal's value.
    pub async fn false_literal_typing(
        &self,
    ) -> Result<Option<Rdf12SourceDiagnostic<S::Term>>, Rdfs12ClosureError<S::Term, S::Error>> {
        let mut steps = 0_u64;
        for (datatype, class) in &self.catalogue.classes {
            let pattern = [
                None,
                Some(self.catalogue.rdf_type.clone()),
                Some(class.clone()),
            ];
            let mut rows = Self::open(self.source, pattern.clone()).await?;
            while let Some(row) = self.next(&mut rows, &mut steps).await? {
                if self.is_literal(&row[0]).await? {
                    return Err(Rdfs12ClosureError::GeneralizedSource { triple: row });
                }
            }
            // Those that follow from the values are there before the rules run. A later one is
            // false, unless the literal got it from another one with its value.
            let added = self.closure.scan_added(self.typed, pattern.clone()).await;
            let (mut rows, exact) = match added.map_err(ReasoningError::Storage)? {
                Some(rows) => (rows, true),
                None => (Self::open(self.closure, pattern).await?, false),
            };
            while let Some(row) = self.next(&mut rows, &mut steps).await? {
                if self.is_literal(&row[0]).await?
                    && (exact || !self.any(self.typed, row.clone().map(Some)).await?)
                {
                    let [literal, _, _] = row;
                    let is_true = self.terms.is_in(&literal, *datatype).await;
                    if is_true.map_err(ReasoningError::Storage)? {
                        continue;
                    }
                    return Ok(Some(Rdf12SourceDiagnostic::LiteralOutsideDatatype {
                        literal,
                        datatype: *datatype,
                    }));
                }
            }
        }
        Ok(None)
    }
}
impl<S, A> Survey<'_, S, A>
where
    S: TripleSource,
    A: ValueTerms<Term = S::Term, Error = S::Error>,
{
    async fn is_literal(
        &self,
        term: &S::Term,
    ) -> Result<bool, Rdfs12ClosureError<S::Term, S::Error>> {
        let literal = self.terms.is_literal(term).await;
        Ok(literal.map_err(ReasoningError::Storage)?)
    }

    /// The first stated subclass relation between two mapped datatypes whose
    /// values contradict it. Values that no term denotes are only visible here.
    pub async fn false_inclusion<R>(
        &self,
        store: &mut R,
    ) -> Result<Option<Rdf12SourceDiagnostic<S::Term>>, Rdfs12ClosureError<S::Term, S::Error>>
    where
        R: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        let subclass = store
            .resolve_iri(&format!("{RDFS}subClassOf"))
            .await
            .map_err(ReasoningError::Storage)?;
        for (subset, class) in &self.catalogue.classes {
            let mut typing = RdfMappedDatatypeSet::EMPTY;
            typing.insert(*subset);
            let entailed = self.catalogue.entailed(typing);
            // bounded: pairs of the finite catalogue, each one exact probe.
            for (superset, other) in &self.catalogue.classes {
                if entailed.contains(*superset) {
                    continue;
                }
                let probe = [class, &subclass, other].map(|term| Some(term.clone()));
                if self.any(self.closure, probe).await? {
                    return Ok(Some(Rdf12SourceDiagnostic::FalseDatatypeInclusion {
                        subset: *subset,
                        superset: *superset,
                    }));
                }
            }
        }
        Ok(None)
    }

    /// Typed resources, other than `witnesses`, without a region of unlimited
    /// values that has exactly their entailed datatypes.
    pub async fn confined(
        &self,
        witnesses: &[S::Term],
    ) -> Result<u64, Rdfs12ClosureError<S::Term, S::Error>> {
        let mut confined = 0_u64;
        let mut typed = TypedResources::new(self.closure, self.catalogue, self.terms);
        while let Some(resource) = typed.next().await? {
            if self.catalogue.confines(resource.typing) && !witnesses.contains(&resource.term) {
                confined += 1;
            }
        }
        Ok(confined)
    }

    /// Whether the classes of the `rdfs14a` witness, which every triple term
    /// shares, have consequences beyond the witness's own triples.
    pub async fn proposition_typings<R>(
        &self,
        store: &mut R,
        witness: &S::Term,
    ) -> Result<PropositionTypings, Rdfs12ClosureError<S::Term, S::Error>>
    where
        R: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        let mut classes = Vec::with_capacity(2 + self.catalogue.classes.len());
        for name in ["Datatype", "ContainerMembershipProperty"] {
            let class = store
                .resolve_iri(&format!("{RDFS}{name}"))
                .await
                .map_err(ReasoningError::Storage)?;
            classes.push(class);
        }
        classes.extend(
            self.catalogue
                .classes
                .iter()
                .map(|(_, class)| class.clone()),
        );
        // bounded: one exact probe per class of the finite catalogue.
        for class in classes {
            let probe = [witness.clone(), self.catalogue.rdf_type.clone(), class].map(Some);
            if self.any(self.closure, probe).await? {
                return Ok(PropositionTypings::Partial);
            }
        }
        Ok(PropositionTypings::Complete)
    }

    pub async fn open(
        graph: &S,
        pattern: [Option<S::Term>; 3],
    ) -> Result<S::Cursor, Rdfs12ClosureError<S::Term, S::Error>> {
        Ok(graph.scan(pattern).await.map_err(ReasoningError::Storage)?)
    }

    async fn any(
        &self,
        graph: &S,
        pattern: [Option<S::Term>; 3],
    ) -> Result<bool, Rdfs12ClosureError<S::Term, S::Error>> {
        let mut rows = Self::open(graph, pattern).await?;
        Ok(self.next(&mut rows, &mut 0).await?.is_some())
    }

    async fn next(
        &self,
        rows: &mut S::Cursor,
        steps: &mut u64,
    ) -> Result<Option<[S::Term; 3]>, Rdfs12ClosureError<S::Term, S::Error>> {
        *steps += 1;
        crate::cooperative::checkpoint(*steps).await;
        Self::read(self.terms, rows).await
    }

    pub async fn read(
        terms: &A,
        rows: &mut S::Cursor,
    ) -> Result<Option<[S::Term; 3]>, Rdfs12ClosureError<S::Term, S::Error>> {
        if terms.is_cancelled() {
            return Err(ReasoningError::Cancelled.into());
        }
        Ok(rows.next().await.map_err(ReasoningError::Storage)?)
    }
}
