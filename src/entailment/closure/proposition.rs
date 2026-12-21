use crate::{
    entailment::EntailmentTerms,
    reasoning::{Rdf12WitnessStore, TripleCursor, TripleSource},
};
use rdf_reasoning::Rdf12ExistentialAxiomId;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS_RESOURCE: &str = "http://www.w3.org/2000/01/rdf-schema#Resource";

/// An RDFS closure in which each triple term is also a proposition (`rdfs14`).
///
/// The closure from [`super::Rdfs12Closure`] does not store that a triple term
/// is an `rdfs:Proposition`, nor what follows from it. This view derives those
/// rows while a scan reads them, and never writes them.
///
/// The closure holds one blank that is a proposition and nothing else, the
/// `rdfs14a` witness. A rule that applies to it applies to each triple term in the
/// same way, so each row of the witness holds for each triple term of the graph.
/// Rows that the closure also stores are repeated, which rules and matching
/// allow. See [`super::PropositionTypings`] for the one case this misses.
///
/// Triple terms are found through their stored `rdfs:Resource` typing: one probe
/// when the subject is given, one streamed scan otherwise.
pub struct Rdfs12PropositionView<'a, S: TripleSource, A> {
    closure: &'a S,
    access: &'a A,
    names: Names<S::Term>,
}

#[derive(Clone)]
struct Names<T> {
    witness: T,
    rdf_type: T,
    resource: T,
}

impl<'a, S, A> Rdfs12PropositionView<'a, S, A>
where
    S: TripleSource,
    A: EntailmentTerms<Term = S::Term, Error = S::Error>,
{
    /// View a completed `closure` snapshot of `store`.
    ///
    /// # Errors
    /// Resolving the witness or a vocabulary IRI in the store failed.
    pub async fn open<W>(store: &mut W, closure: &'a S, access: &'a A) -> Result<Self, S::Error>
    where
        W: Rdf12WitnessStore<Term = S::Term, Error = S::Error>,
    {
        Ok(Self {
            closure,
            access,
            names: Names {
                witness: store
                    .resolve_existential_blank(Rdf12ExistentialAxiomId::Rdfs14a)
                    .await?,
                rdf_type: store.resolve_iri(RDF_TYPE).await?,
                resource: store.resolve_iri(RDFS_RESOURCE).await?,
            },
        })
    }
}

impl<'a, S, A> TripleSource for Rdfs12PropositionView<'a, S, A>
where
    S: TripleSource,
    A: EntailmentTerms<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    type Cursor = Rdfs12PropositionCursor<'a, S, A>;
    async fn scan(&self, pattern: [Option<S::Term>; 3]) -> Result<Self::Cursor, S::Error> {
        let stored = self.closure.scan(pattern.clone()).await?;
        Ok(Rdfs12PropositionCursor {
            closure: self.closure,
            access: self.access,
            names: self.names.clone(),
            pattern,
            stage: Stage::Stored(stored),
            witness_rows: None,
        })
    }
}

enum Stage<C> {
    /// Rows of the closure itself.
    Stored(C),
    /// Resources of the closure, among them its triple terms.
    Resources(C),
    Done,
}

/// Streams stored rows, then the derived rows of each triple term.
///
/// bounded: two open cursors and the current triple term.
pub struct Rdfs12PropositionCursor<'a, S: TripleSource, A> {
    closure: &'a S,
    access: &'a A,
    names: Names<S::Term>,
    pattern: [Option<S::Term>; 3],
    stage: Stage<S::Cursor>,
    witness_rows: Option<(S::Term, S::Cursor)>,
}
impl<S, A> Rdfs12PropositionCursor<'_, S, A>
where
    S: TripleSource,
    A: EntailmentTerms<Term = S::Term, Error = S::Error>,
{
    // The candidate subjects of derived rows, or `Done` when there are none.
    async fn resources(&mut self) -> Result<Stage<S::Cursor>, S::Error> {
        let [subject, predicate, _] = &self.pattern;
        match subject {
            Some(subject) => {
                if self.access.triple_term(subject).await?.is_none() {
                    return Ok(Stage::Done);
                }
            }
            None => {
                let probe = [Some(self.names.witness.clone()), predicate.clone(), None];
                if self.closure.scan(probe).await?.next().await?.is_none() {
                    return Ok(Stage::Done);
                }
            }
        }
        let probe = [
            subject.clone(),
            Some(self.names.rdf_type.clone()),
            Some(self.names.resource.clone()),
        ];
        Ok(Stage::Resources(self.closure.scan(probe).await?))
    }

    // The witness rows that match the pattern once `triple_term` replaces it.
    async fn open_witness(&mut self, triple_term: &S::Term) -> Result<Option<S::Cursor>, S::Error> {
        let witness = &self.names.witness;
        let object = match &self.pattern[2] {
            Some(object) if object == triple_term => Some(witness.clone()),
            Some(object) if object == witness => return Ok(None),
            object => object.clone(),
        };
        let probe = [Some(witness.clone()), self.pattern[1].clone(), object];
        self.closure.scan(probe).await.map(Some)
    }
}
impl<S, A> TripleCursor for Rdfs12PropositionCursor<'_, S, A>
where
    S: TripleSource,
    A: EntailmentTerms<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    async fn next(&mut self) -> Result<Option<[S::Term; 3]>, S::Error> {
        let mut steps = 0_u64;
        loop {
            steps += 1;
            crate::cooperative::checkpoint(steps).await;
            if let Some((triple_term, rows)) = self.witness_rows.as_mut() {
                if let Some([_, predicate, object]) = rows.next().await? {
                    let object = if object == self.names.witness {
                        triple_term.clone()
                    } else {
                        object
                    };
                    return Ok(Some([triple_term.clone(), predicate, object]));
                }
                self.witness_rows = None;
            }
            match &mut self.stage {
                Stage::Stored(rows) => {
                    if let Some(row) = rows.next().await? {
                        return Ok(Some(row));
                    }
                    self.stage = self.resources().await?;
                }
                Stage::Resources(rows) => {
                    let Some([resource, _, _]) = rows.next().await? else {
                        self.stage = Stage::Done;
                        continue;
                    };
                    if self.access.triple_term(&resource).await?.is_none() {
                        continue;
                    }
                    self.witness_rows = self
                        .open_witness(&resource)
                        .await?
                        .map(|rows| (resource, rows));
                }
                Stage::Done => return Ok(None),
            }
        }
    }
}
