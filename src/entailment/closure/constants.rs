//! Terms that a closure gets from the program of the caller, and not from the graph.
use crate::reasoning::{
    ReasoningError, ReasoningStore, RuleConstant, RuleProgram, TripleCursor, TripleSource,
};
use std::{error::Error, marker::PhantomData};

const CONTAINER_PROPERTY: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#_";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// The literals, triple terms and container properties that rules of the caller can add to
/// the graph, as objects of triples.
///
/// What follows from such a term alone is derived once, before the rules run. So these
/// terms count as terms of the graph, whether or not a rule ever concludes them. The
/// triples are only a form in which to read them, and are no facts.
pub(super) struct ProgramTerms<T, E> {
    // bounded: the constants of one finite program.
    rows: Vec<[T; 3]>,
    error: PhantomData<fn() -> E>,
}
impl<T, E> ProgramTerms<T, E> {
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}
impl<T: Clone + Eq + Send + Sync, E: Error + Send + Sync + 'static> ProgramTerms<T, E> {
    pub async fn of<S>(
        store: &mut S,
        program: Option<&RuleProgram>,
    ) -> Result<Self, ReasoningError<E>>
    where
        S: ReasoningStore<Term = T, Error = E>,
    {
        // bounded: the constants of one finite program.
        let mut rows = Vec::new();
        for (_, constant) in program.into_iter().flat_map(RuleProgram::concluded) {
            let matters = match constant {
                RuleConstant::Iri(iri) => iri.as_str().starts_with(CONTAINER_PROPERTY),
                RuleConstant::Literal(_) | RuleConstant::Triple(_) => true,
                RuleConstant::BlankNode(_) => false,
            };
            if !matters {
                continue;
            }
            let term = store.resolve_constant(constant).await;
            let term = term.map_err(ReasoningError::Storage)?;
            let term = term.ok_or(ReasoningError::UnsupportedConstant)?;
            let rdf_type = store.resolve_iri(RDF_TYPE).await;
            let rdf_type = rdf_type.map_err(ReasoningError::Storage)?;
            rows.push([rdf_type.clone(), rdf_type, term]);
        }
        Ok(Self {
            rows,
            error: PhantomData,
        })
    }
}
impl<T, E> TripleSource for ProgramTerms<T, E>
where
    T: Clone + Eq + Send + Sync,
    E: Error + Send + Sync + 'static,
{
    type Term = T;
    type Error = E;
    type Cursor = ProgramCursor<T, E>;
    async fn scan(&self, pattern: [Option<T>; 3]) -> Result<Self::Cursor, E> {
        let matches = |row: &&[T; 3]| {
            let mut fields = pattern.iter().zip(*row);
            fields.all(|(known, term)| known.as_ref().is_none_or(|known| known == term))
        };
        // bounded: the constants of one finite program.
        let rows: Vec<_> = self.rows.iter().filter(matches).cloned().collect();
        Ok(ProgramCursor {
            rows: rows.into_iter(),
            error: PhantomData,
        })
    }
}

pub(super) struct ProgramCursor<T, E> {
    rows: std::vec::IntoIter<[T; 3]>,
    error: PhantomData<fn() -> E>,
}
impl<T, E> TripleCursor for ProgramCursor<T, E>
where
    T: Clone + Eq + Send + Sync,
    E: Error + Send + Sync + 'static,
{
    type Term = T;
    type Error = E;
    async fn next(&mut self) -> Result<Option<[T; 3]>, E> {
        Ok(self.rows.next())
    }
}
