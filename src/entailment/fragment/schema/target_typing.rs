use super::super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, evidence::IriKind, property::root_occurrence,
};
use crate::{
    entailment::{EntailmentError, IriTermAccess, matcher::State},
    reasoning::{
        LiteralRole, LiteralRuleSelection, Rdf12OccurrenceCursor, TermPosition, TripleCursor,
        TripleSource,
    },
};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet};

/// The target's typings into `rdfs:Literal` and datatype classes.
///
/// A target blank with such typings and no ordinary triple is *isolated*: every
/// value of its datatypes satisfies them, whether or not a source term denotes
/// one. Its typings hold in every model when the datatypes share a value, and in
/// none otherwise. Every other typing is matched like an ordinary triple.
pub(super) struct TargetTypings<T> {
    selection: LiteralRuleSelection,
    present: bool,
    /// Whether a typing uses `rdfs:Literal`, which contains every datatype.
    pub literal_class: bool,
    // bounded: the matcher's cap on retained target blanks.
    isolated: Vec<(T, RdfMappedDatatypeSet)>,
}
impl<T: Clone + Eq + Send + Sync> TargetTypings<T> {
    /// A target without datatype typings.
    pub const fn none(selection: LiteralRuleSelection) -> Self {
        Self {
            selection,
            present: false,
            literal_class: false,
            isolated: Vec::new(),
        }
    }

    pub async fn read<E, A>(
        fragment: &Rdfs12FragmentEntailment,
        selection: LiteralRuleSelection,
        target: &E,
        access: &A,
        work: &mut State,
    ) -> Result<Self, Rdfs12FragmentError<T, E::Error>>
    where
        E: TripleSource<Term = T>,
        A: IriTermAccess<Term = T, Error = E::Error>,
    {
        let mut typings = Self {
            present: true,
            ..Self::none(selection)
        };
        let mut rows =
            target
                .scan([None, None, None])
                .await
                .map_err(|error| Rdfs12FragmentError::Graph {
                    role: LiteralRole::TargetContext,
                    error,
                })?;
        while let Some(root) = rows
            .next()
            .await
            .map_err(|error| Rdfs12FragmentError::Search(EntailmentError::Storage(error)))?
        {
            if fragment
                .root_iri(access, &root, TermPosition::Predicate, work)
                .await?
                != Some(IriKind::Type)
            {
                continue;
            }
            let class = fragment
                .root_iri(access, &root, TermPosition::Object, work)
                .await?;
            typings.literal_class |= class == Some(IriKind::LiteralClass);
            let Some(datatype) = typings.value_class(class) else {
                continue;
            };
            let [subject, _, _] = root;
            if !access
                .is_blank(&subject)
                .await
                .map_err(|error| Rdfs12FragmentError::Search(EntailmentError::Storage(error)))?
            {
                continue;
            }
            let known = typings.isolated.iter().position(|(t, _)| *t == subject);
            let index = match known {
                Some(index) => index,
                None => {
                    if Self::is_constrained(fragment, target, access, &subject, work).await? {
                        continue;
                    }
                    if typings.isolated.len() == fragment.limits.search.bindings.get() as usize {
                        return Err(Rdfs12FragmentError::Search(EntailmentError::BindingLimit));
                    }
                    typings
                        .isolated
                        .push((subject, RdfMappedDatatypeSet::EMPTY));
                    typings.isolated.len() - 1
                }
            };
            if let ValueClass::Datatype(datatype) = datatype {
                typings.isolated[index].1.insert(datatype);
            }
        }
        Ok(typings)
    }

    /// Whether the target has any datatype typing.
    pub const fn is_present(&self) -> bool {
        self.present
    }

    /// Whether an isolated blank's datatypes share no value: no model satisfies
    /// the target.
    pub fn is_unsatisfiable(&self) -> bool {
        self.isolated
            .iter()
            .any(|(_, typing)| !typing.has_common_value())
    }

    /// Whether a target typing of `subject` into `class` must be matched.
    pub fn is_matched(&self, subject: &T, class: Option<IriKind>) -> bool {
        matches!(
            class,
            Some(IriKind::Datatype(_) | IriKind::Selected(_) | IriKind::LiteralClass)
        ) && !(self.value_class(class).is_some()
            && self.isolated.iter().any(|(term, _)| term == subject))
    }

    // An unmapped datatype IRI has no value space and no member in the model.
    fn value_class(&self, class: Option<IriKind>) -> Option<ValueClass> {
        match class {
            Some(IriKind::LiteralClass) => Some(ValueClass::Literal),
            Some(IriKind::Datatype(d)) => Some(ValueClass::Datatype(RdfMappedDatatype::Default(d))),
            Some(IriKind::Selected(d)) if self.selection.contains(d) => {
                Some(ValueClass::Datatype(RdfMappedDatatype::Selected(d)))
            }
            _ => None,
        }
    }

    // Whether the blank occurs in a root with an ordinary predicate, nested
    // triple terms included.
    async fn is_constrained<E, A>(
        fragment: &Rdfs12FragmentEntailment,
        target: &E,
        access: &A,
        blank: &T,
        work: &mut State,
    ) -> Result<bool, Rdfs12FragmentError<T, E::Error>>
    where
        E: TripleSource<Term = T>,
        A: IriTermAccess<Term = T, Error = E::Error>,
    {
        let role = LiteralRole::TargetContext;
        let roots = target
            .scan([None, None, None])
            .await
            .map_err(|error| Rdfs12FragmentError::Graph { role, error })?;
        let mut cursor = Rdf12OccurrenceCursor::new(roots, access, role, fragment.limits.traversal);
        while let Some(occurrence) = cursor
            .next()
            .await
            .map_err(Rdfs12FragmentError::Traversal)?
        {
            work.step(access)
                .await
                .map_err(Rdfs12FragmentError::Search)?;
            if occurrence.term != *blank {
                continue;
            }
            let predicate = root_occurrence(&occurrence.root, TermPosition::Predicate);
            if fragment.occurrence_iri(access, &predicate, work).await? == Some(IriKind::Ordinary) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// A class of literal values in the selected map.
enum ValueClass {
    Literal,
    Datatype(RdfMappedDatatype),
}
