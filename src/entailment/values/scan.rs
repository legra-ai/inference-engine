use super::{ValueCatalogue, ValueModelError};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{TripleCursor, TripleSource},
};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::future::Future;

/// Term access the value phase needs beyond structure: literal detection.
pub(in crate::entailment) trait ValueTerms: EntailmentTerms {
    /// Whether the term is a literal; its value is fixed, never chosen.
    fn is_literal(
        &self,
        term: &Self::Term,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

/// Term access for literal-free graphs: no term is a literal.
pub(in crate::entailment) struct LiteralFree<'a, A>(pub &'a A);
impl<A: EntailmentTerms> EntailmentTerms for LiteralFree<'_, A> {
    type Term = A::Term;
    type Error = A::Error;
    async fn is_blank(&self, term: &A::Term) -> Result<bool, A::Error> {
        self.0.is_blank(term).await
    }
    async fn triple_term(&self, term: &A::Term) -> Result<Option<[A::Term; 3]>, A::Error> {
        self.0.triple_term(term).await
    }
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}
impl<A: EntailmentTerms> ValueTerms for LiteralFree<'_, A> {
    async fn is_literal(&self, _: &A::Term) -> Result<bool, A::Error> {
        Ok(false)
    }
}

/// One non-literal closure term typed by mapped datatypes, reported once.
pub(in crate::entailment) struct TypedResource<T> {
    pub term: T,
    pub typing: RdfMappedDatatypeSet,
}

/// Streams every non-literal closure resource typed by a mapped datatype, once.
///
/// Rows are scanned per datatype class in catalogue order; a resource is
/// reported at the first class of its typing, so no seen-set is retained.
pub(in crate::entailment) struct TypedResources<'a, C: TripleSource, A> {
    closure: &'a C,
    catalogue: &'a ValueCatalogue<C::Term>,
    terms: &'a A,
    class: usize,
    rows: Option<C::Cursor>,
    steps: u64,
}
impl<'a, C, A> TypedResources<'a, C, A>
where
    C: TripleSource,
    A: ValueTerms<Term = C::Term, Error = C::Error>,
{
    pub fn new(closure: &'a C, catalogue: &'a ValueCatalogue<C::Term>, terms: &'a A) -> Self {
        Self {
            closure,
            catalogue,
            terms,
            class: 0,
            rows: None,
            steps: 0,
        }
    }

    pub async fn next(
        &mut self,
    ) -> Result<Option<TypedResource<C::Term>>, ValueModelError<C::Error>> {
        loop {
            self.steps += 1;
            crate::cooperative::checkpoint(self.steps).await;
            if self.terms.is_cancelled() {
                return Err(ValueModelError::Cancelled);
            }
            let Some(rows) = self.rows.as_mut() else {
                let Some((_, class)) = self.catalogue.classes.get(self.class) else {
                    return Ok(None);
                };
                let pattern = [
                    None,
                    Some(self.catalogue.rdf_type.clone()),
                    Some(class.clone()),
                ];
                self.rows = Some(
                    self.closure
                        .scan(pattern)
                        .await
                        .map_err(ValueModelError::Storage)?,
                );
                continue;
            };
            let Some(row) = rows.next().await.map_err(ValueModelError::Storage)? else {
                self.rows = None;
                self.class += 1;
                continue;
            };
            let [term, _, _] = row;
            if self
                .terms
                .is_literal(&term)
                .await
                .map_err(ValueModelError::Storage)?
            {
                continue;
            }
            let typing = self.typing(&term).await?;
            if typing.iter().next() != Some(self.catalogue.classes[self.class].0) {
                continue;
            }
            return Ok(Some(TypedResource { term, typing }));
        }
    }

    async fn typing(
        &self,
        term: &C::Term,
    ) -> Result<RdfMappedDatatypeSet, ValueModelError<C::Error>> {
        let pattern = [
            Some(term.clone()),
            Some(self.catalogue.rdf_type.clone()),
            None,
        ];
        let mut rows = self
            .closure
            .scan(pattern)
            .await
            .map_err(ValueModelError::Storage)?;
        let mut typing = RdfMappedDatatypeSet::EMPTY;
        while let Some([_, _, class]) = rows.next().await.map_err(ValueModelError::Storage)? {
            if self.terms.is_cancelled() {
                return Err(ValueModelError::Cancelled);
            }
            if let Some(datatype) = self.catalogue.datatype(&class) {
                typing.insert(datatype);
            }
        }
        Ok(typing)
    }

    /// Whether a blank resource occurs only in typings into mapped datatypes.
    pub async fn is_isolated_blank(
        &self,
        term: &C::Term,
    ) -> Result<bool, ValueModelError<C::Error>> {
        if !self
            .terms
            .is_blank(term)
            .await
            .map_err(ValueModelError::Storage)?
        {
            return Ok(false);
        }
        let mut rows = self
            .closure
            .scan([Some(term.clone()), None, None])
            .await
            .map_err(ValueModelError::Storage)?;
        while let Some([_, predicate, object]) =
            rows.next().await.map_err(ValueModelError::Storage)?
        {
            if predicate != self.catalogue.rdf_type || self.catalogue.datatype(&object).is_none() {
                return Ok(false);
            }
        }
        for pattern in [
            [None, Some(term.clone()), None],
            [None, None, Some(term.clone())],
        ] {
            let mut rows = self
                .closure
                .scan(pattern)
                .await
                .map_err(ValueModelError::Storage)?;
            if rows
                .next()
                .await
                .map_err(ValueModelError::Storage)?
                .is_some()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
