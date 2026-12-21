use super::evidence::IriKind::{Class, Ordinary, Property, Proposition, Resource, SubClass, Type};
use super::evidence::{Inspection, IriKind, TargetEvidence, is_reserved_iri};
use super::{Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentRestriction};
use crate::reasoning::LiteralRuleSelection;
use crate::{
    entailment::IriTermAccess,
    reasoning::{LiteralRole, Rdf12OccurrenceCursor, TermOccurrence, TermPosition, TripleSource},
};
use std::future::Future;

pub(super) trait AdmissionInspection<A: IriTermAccess>: Send {
    fn inspect(
        &mut self,
        access: &A,
        occurrence: &TermOccurrence<A::Term>,
        inspection: Inspection,
    ) -> impl Future<Output = Result<Inspection, Rdfs12FragmentError<A::Term, A::Error>>> + Send;
}
struct RejectLiterals;
impl<A: IriTermAccess> AdmissionInspection<A> for RejectLiterals {
    async fn inspect(
        &mut self,
        _: &A,
        _: &TermOccurrence<A::Term>,
        inspection: Inspection,
    ) -> Result<Inspection, Rdfs12FragmentError<A::Term, A::Error>> {
        Ok(inspection)
    }
}

#[derive(Clone, Copy)]
pub(super) enum SourceGrammar {
    Restricted,
    OrdinarySchema,
    NumericSchema(LiteralRuleSelection),
    /// Numeric-schema roots plus domain/range declarations and type assertions into
    /// a fixed datatype class of the selected map; entailment assigns the typed
    /// resources values.
    DatatypeSchema(LiteralRuleSelection),
}
impl SourceGrammar {
    fn allows(self, root: [Option<IriKind>; 3]) -> bool {
        if let Self::DatatypeSchema(selection) = self {
            let fixed = match root[2] {
                Some(IriKind::Datatype(_) | IriKind::LiteralClass) => true,
                Some(IriKind::Selected(id)) => selection.contains(id),
                _ => false,
            };
            return fixed
                && matches!(
                    root[..2],
                    [Some(Ordinary), Some(IriKind::Domain | IriKind::Range)] | [_, Some(Type)]
                )
                || Self::NumericSchema(selection).allows(root);
        }
        if let Self::NumericSchema(selection) = self {
            let selected = |id| selection.contains(id);
            let numeric = match root {
                // Only true value-space inclusions; the reverse edge has no model.
                [
                    Some(IriKind::Selected(a)),
                    Some(SubClass),
                    Some(IriKind::Selected(b)),
                ] => selected(a) && selected(b) && a.is_subset_of(b),
                [
                    Some(IriKind::Selected(a)),
                    Some(Type),
                    Some(IriKind::DatatypeClass),
                ]
                | [
                    Some(IriKind::Selected(a)),
                    Some(SubClass),
                    Some(IriKind::LiteralClass),
                ] => selected(a),
                _ => false,
            };
            return numeric || Self::OrdinarySchema.allows(root);
        }
        matches!(
            root,
            [Some(Ordinary), Some(Type), Some(Property)]
                | [Some(Resource), Some(SubClass), Some(Class)]
                | [Some(Proposition), Some(SubClass), Some(Property)]
        ) || matches!(self, Self::OrdinarySchema)
            && matches!(
                root,
                [
                    Some(Ordinary),
                    Some(SubClass | IriKind::SubProperty | IriKind::Domain | IriKind::Range),
                    Some(Ordinary)
                ] | [
                    _,
                    Some(Type),
                    Some(Ordinary | Class | IriKind::LegacyPropertyClass | IriKind::Statement)
                ] | [_, Some(IriKind::ReificationField | IriKind::Member), _]
                    | [Some(Type), Some(IriKind::Domain), Some(Ordinary)]
            )
    }
}

pub(super) enum Admission<T> {
    Accepted {
        count: u64,
        /// First target root with a standard predicate, except datatype typings.
        standard_constraint: Option<TermOccurrence<T>>,
        /// First target root typing a term by `rdfs:Literal` or a datatype.
        datatype_typing: Option<TermOccurrence<T>>,
        evidence: TargetEvidence<T>,
    },
    Unsupported {
        restriction: Rdfs12FragmentRestriction,
        occurrence: TermOccurrence<T>,
    },
}
impl Rdfs12FragmentEntailment {
    pub(super) async fn admit<S, A>(
        &self,
        graph: &S,
        access: &A,
        role: LiteralRole,
    ) -> Result<Admission<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        self.admit_grammar(graph, access, role, SourceGrammar::Restricted)
            .await
    }
    pub(super) async fn admit_grammar<S, A>(
        &self,
        graph: &S,
        access: &A,
        role: LiteralRole,
        grammar: SourceGrammar,
    ) -> Result<Admission<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        self.admit_inspected(graph, access, role, grammar, &mut RejectLiterals)
            .await
    }
    pub(super) async fn admit_inspected<S, A, I>(
        &self,
        graph: &S,
        access: &A,
        role: LiteralRole,
        grammar: SourceGrammar,
        inspection: &mut I,
    ) -> Result<Admission<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
        I: AdmissionInspection<A>,
    {
        Self::cancelled(access)?;
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(|error| Rdfs12FragmentError::Graph { role, error })?;
        Self::cancelled(access)?;
        let mut cursor = Rdf12OccurrenceCursor::new(roots, access, role, self.limits.traversal);
        let mut count = 0_u64;
        // bounded: retain only the first unresolved standard predicate appearance.
        let mut standard_constraint = None;
        let mut datatype_typing = None;
        // bounded: the current target root's predicate, when it is `rdf:type`.
        let mut type_predicate = None;
        let mut evidence = TargetEvidence::new();
        // bounded: three root IRI classifications and the first reserved appearance.
        let mut source_root = [None; 3];
        let mut reserved = None;
        while let Some(occurrence) = cursor
            .next()
            .await
            .map_err(Rdfs12FragmentError::Traversal)?
        {
            count = count
                .checked_add(1)
                .ok_or(Rdfs12FragmentError::CounterOverflow)?;
            let inspected = self
                .inspect_term(access, &occurrence, cursor.current_is_triple_term())
                .await?;
            Self::cancelled(access)?;
            evidence.observe(&occurrence, inspected.iri);
            let root_position = {
                let mut path = occurrence.path.positions();
                let first = *path.next().expect("nonempty occurrence path");
                path.next().is_none().then_some(first)
            };
            if root_position == Some(TermPosition::Object)
                && let Some(predicate) = type_predicate.take()
            {
                let first = match inspected.iri {
                    Some(IriKind::Datatype(_) | IriKind::Selected(_) | IriKind::LiteralClass) => {
                        &mut datatype_typing
                    }
                    _ => &mut standard_constraint,
                };
                first.get_or_insert(predicate);
            }
            if role == LiteralRole::Source
                && let Some(position) = root_position
            {
                let index = match position {
                    TermPosition::Subject => 0,
                    TermPosition::Predicate => 1,
                    TermPosition::Object => 2,
                };
                if index == 0 {
                    source_root = [None; 3];
                    reserved = None;
                }
                source_root[index] = inspected.iri;
                if inspected.restriction == Some(Rdfs12FragmentRestriction::UnsupportedSourceSchema)
                    && reserved.is_none()
                {
                    reserved = Some(occurrence.clone());
                }
                if index == 2 {
                    let allowed = grammar.allows(source_root);
                    if !allowed && let Some(occurrence) = reserved.take() {
                        return Ok(Admission::Unsupported {
                            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                            occurrence,
                        });
                    }
                }
                if inspected.restriction == Some(Rdfs12FragmentRestriction::UnsupportedSourceSchema)
                {
                    continue;
                }
            }
            let kind = inspected.iri;
            let inspected = inspection.inspect(access, &occurrence, inspected).await?;
            Self::cancelled(access)?;
            if let Some(restriction) = inspected.restriction {
                if restriction == Rdfs12FragmentRestriction::UnresolvedStandardConstraint {
                    // A type assertion is classified once its class is read.
                    if kind == Some(Type) {
                        type_predicate = Some(occurrence);
                    } else if standard_constraint.is_none() {
                        standard_constraint = Some(occurrence);
                    }
                    continue;
                }
                return Ok(Admission::Unsupported {
                    restriction,
                    occurrence,
                });
            }
        }
        Self::cancelled(access)?;
        Ok(Admission::Accepted {
            count,
            standard_constraint,
            datatype_typing,
            evidence,
        })
    }
    async fn inspect_term<A: IriTermAccess>(
        &self,
        access: &A,
        occurrence: &TermOccurrence<A::Term>,
        is_triple_term: bool,
    ) -> Result<Inspection, Rdfs12FragmentError<A::Term, A::Error>> {
        if is_triple_term {
            return Ok(Inspection::non_iri(
                (occurrence.path.positions().last() != Some(&TermPosition::Object))
                    .then_some(Rdfs12FragmentRestriction::GeneralizedPosition),
            ));
        }
        let iri = access
            .iri(&occurrence.term, self.limits.iri_bytes)
            .await
            .map_err(|error| Rdfs12FragmentError::Metadata {
                occurrence: occurrence.clone(),
                error,
            })?;
        Self::cancelled(access)?;
        if let Some(iri) = iri {
            let iri = iri.as_ref();
            if iri.len() > self.limits.iri_bytes.get() as usize {
                return Err(Rdfs12FragmentError::IriLimit {
                    occurrence: occurrence.clone(),
                });
            }
            let restriction = if !is_reserved_iri(iri) {
                None
            } else if occurrence.role == LiteralRole::Source
                && occurrence.path.positions().eq([&TermPosition::Predicate])
            {
                Some(Rdfs12FragmentRestriction::UnsupportedSourceSchema)
            } else if occurrence.path.positions().eq([&TermPosition::Predicate]) {
                Some(Rdfs12FragmentRestriction::UnresolvedStandardConstraint)
            } else {
                None
            };
            return Ok(Inspection {
                restriction,
                iri: Some(IriKind::inspect(iri)),
            });
        }
        let blank = access.is_blank(&occurrence.term).await.map_err(|error| {
            Rdfs12FragmentError::Metadata {
                occurrence: occurrence.clone(),
                error,
            }
        })?;
        Self::cancelled(access)?;
        Ok(Inspection::non_iri(if !blank {
            Some(Rdfs12FragmentRestriction::Literal)
        } else if occurrence.is_predicate() {
            Some(Rdfs12FragmentRestriction::GeneralizedPosition)
        } else {
            None
        }))
    }
}
