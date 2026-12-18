use super::super::{Rdfs12FragmentEntailment, Rdfs12FragmentError};
use super::Rdfs12SchemaEntailment;
use crate::{
    entailment::{
        IriTermAccess, ValueModelLimits,
        values::{
            Cases, Isolation, LiteralFree, ValueCatalogue, ValueClassifier, ValueConflict,
            ValueResources,
        },
    },
    reasoning::{
        LiteralRole, LiteralRuleSelection, OccurrencePath, ReasoningStore, TermOccurrence,
        TermPosition, TripleSource,
    },
};
use rdf_reasoning::RdfMappedDatatype;
use std::num::{NonZeroU32, NonZeroU64};

/// The outcome of giving datatype-typed resources literal values.
pub(in super::super) enum DatatypeValues<T> {
    /// Every typed resource denotes a distinct value of its minimal region;
    /// this many entailed datatype typings were staged.
    Assigned { inferred: u64 },
    /// A resource's datatypes share no value, or a datatype IRI is typed.
    Inconsistent(TermOccurrence<T>),
    /// A resource is forced to share a value or has no minimal region.
    Unsupported(TermOccurrence<T>),
}

impl Rdfs12SchemaEntailment {
    /// Give every closure resource typed by a mapped datatype a literal value.
    ///
    /// Resources reach datatype classes only through domain/range declarations
    /// of used properties. In the ordinary-schema model each such resource can
    /// denote a fresh distinct value whose memberships are exactly the
    /// datatypes containing every value its typing admits, when that profile
    /// is realized by enough unnamed values; the graphs are literal-free, so
    /// no value is named. Its entailed typings are staged. A resource typed
    /// only by `rdfs:Literal` denotes itself: literal values need not belong to
    /// a mapped datatype.
    pub(in super::super) async fn datatype_values<C, D, A>(
        &self,
        closure: &C,
        scratch: &mut D,
        access: &A,
        selection: LiteralRuleSelection,
    ) -> Result<DatatypeValues<C::Term>, Rdfs12FragmentError<C::Term, C::Error>>
    where
        C: TripleSource,
        D: ReasoningStore<Term = C::Term, Error = C::Error>,
        A: IriTermAccess<Term = C::Term, Error = C::Error>,
    {
        let catalogue = ValueCatalogue::resolve(scratch, selection.mapped()).await?;
        let terms = LiteralFree(access);
        let classifier = ValueClassifier {
            closure,
            catalogue: &catalogue,
            terms: &terms,
            isolation: Isolation::None,
            // Cases are refused, so only the typing cap applies.
            limits: ValueModelLimits::new(
                NonZeroU32::MIN,
                NonZeroU32::MIN,
                NonZeroU64::MIN,
                self.structural.inferred(),
            ),
        };
        let mut resources = ValueResources::default();
        if let Some(conflict) = classifier.survey(scratch, &mut resources).await? {
            let (term, datatype) = match conflict {
                ValueConflict::EmptyIntersection { resource, typing } => (
                    resource,
                    typing
                        .iter()
                        .next()
                        .expect("conflicting typings are nonempty"),
                ),
                ValueConflict::DatatypeValue { resource, datatype } => (resource, datatype),
            };
            return Ok(DatatypeValues::Inconsistent(Self::typing(
                &catalogue, term, datatype,
            )));
        }
        Rdfs12FragmentEntailment::cancelled(access)?;
        if let Some(constrained) = classifier.classify(&mut resources, Cases::Refuse).await? {
            let datatype = constrained
                .typing
                .iter()
                .next()
                .expect("constrained resources are typed");
            return Ok(DatatypeValues::Unsupported(Self::typing(
                &catalogue,
                constrained.term,
                datatype,
            )));
        }
        Ok(DatatypeValues::Assigned {
            inferred: resources.inferred,
        })
    }

    // The closure typing triple of `term` into `datatype`.
    fn typing<T: Clone + Eq>(
        catalogue: &ValueCatalogue<T>,
        term: T,
        datatype: RdfMappedDatatype,
    ) -> TermOccurrence<T> {
        let root = [
            term.clone(),
            catalogue.rdf_type.clone(),
            catalogue.class(datatype).clone(),
        ];
        TermOccurrence {
            term,
            root: root.clone(),
            parent: root,
            role: LiteralRole::Source,
            path: OccurrencePath::root(TermPosition::Subject),
        }
    }
}
