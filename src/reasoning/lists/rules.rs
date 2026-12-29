//! Which rules about lists a run has, and the properties that name their lists.
use super::{Lists, reader::PROPERTIES};
use crate::reasoning::{ReasoningError, ReasoningStore};
use rdf_reasoning::OwlListRuleId;
use std::sync::Arc;

type StoreError<S> = ReasoningError<<S as ReasoningStore>::Error>;

/// The list clauses of a selection.
#[derive(Clone, Debug)]
pub(in crate::reasoning) struct ListRules(
    // bounded: the list clauses of the shared catalogue.
    Arc<[OwlListRuleId]>,
);
/// A property that has lists as its values.
pub(super) struct Property<T> {
    pub iri: &'static str,
    pub term: Option<T>,
    /// Clauses that conclude a fact about each member from the list alone.
    // bounded: the list clauses of the shared catalogue.
    pub each: Vec<OwlListRuleId>,
    /// Clauses with a premise for each member.
    // bounded: the list clauses of the shared catalogue.
    pub whole: Vec<OwlListRuleId>,
}

impl ListRules {
    /// `None` if there is no clause.
    pub fn new(clauses: impl Iterator<Item = OwlListRuleId>) -> Option<Self> {
        let clauses: Arc<[_]> = clauses.collect();
        (!clauses.is_empty()).then_some(Self(clauses))
    }
    /// The clause for keys, which makes terms equal.
    pub fn keys(&self) -> Option<Self> {
        let clauses = self.0.iter().copied();
        Self::new(clauses.filter(|clause| *clause == OwlListRuleId::PrpKey))
    }
    /// The clauses that derive other facts.
    pub fn without_keys(&self) -> Option<Self> {
        let clauses = self.0.iter().copied();
        Self::new(clauses.filter(|clause| *clause != OwlListRuleId::PrpKey))
    }
    /// The terms that name the parts of a list, and what has one.
    pub async fn constants<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<Vec<S::Term>, StoreError<S>> {
        self.start().constants(store).await
    }
    pub fn start<T: Clone + Eq + Send + Sync>(&self) -> Lists<T> {
        // bounded: the list clauses of the shared catalogue.
        let mut properties: Vec<Property<T>> = Vec::new();
        for clause in self.0.iter().copied() {
            let iri = clause.list_property();
            let known = properties.iter().position(|property| property.iri == iri);
            let place = known.unwrap_or_else(|| {
                properties.push(Property {
                    iri,
                    term: None,
                    each: Vec::new(),
                    whole: Vec::new(),
                });
                properties.len() - 1
            });
            properties[place].add(clause);
        }
        Lists::new(properties)
    }
}
impl<T> Property<T> {
    /// Whether the members of its lists are properties.
    pub fn has_properties(&self) -> bool {
        let of_properties = [OwlListRuleId::PrpSpo2, OwlListRuleId::PrpKey];
        self.whole
            .iter()
            .any(|clause| of_properties.contains(clause))
    }
    /// How many members its lists can have. A key can have any number in a store that compares
    /// the members of a class itself.
    pub fn most(&self, has_long_keys: bool) -> usize {
        let is_limited = self.whole.iter().any(|clause| match clause {
            OwlListRuleId::PrpSpo2 => true,
            OwlListRuleId::PrpKey => !has_long_keys,
            _ => false,
        });
        if is_limited { PROPERTIES } else { usize::MAX }
    }
    fn add(&mut self, clause: OwlListRuleId) {
        use OwlListRuleId::{ClsInt1, ClsInt2, ClsOo, ClsUni, PrpKey, PrpSpo2, ScmInt, ScmUni};
        match clause {
            ScmInt | ScmUni | ClsOo => self.each.push(clause),
            ClsInt1 | PrpSpo2 | PrpKey => self.whole.push(clause),
            // They follow from the subclasses of scm-int and scm-uni by cax-sco.
            ClsInt2 | ClsUni => {}
            other => unreachable!("{} does not conclude such a fact", other.name()),
        }
    }
}
