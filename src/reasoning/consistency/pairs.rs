//! Lists of which no two members may have something in common.
use super::super::lists::{ListNames, ListReader, ListedMembers, MalformedList};
use crate::reasoning::{ReasoningError, ReasoningStore, TripleCursor, TripleSource};
use rdf_reasoning::OwlListRuleId;
use serde::{Deserialize, Serialize};
use std::{fmt, sync::Arc};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// An inconsistency rule of OWL 2 RL about any two members of a list.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[non_exhaustive]
pub enum OwlPairRule {
    /// Two members of `owl:members` of an `owl:AllDifferent` are equal.
    #[serde(rename = "eq-diff2")]
    EqDiff2,
    /// The same for `owl:distinctMembers`.
    #[serde(rename = "eq-diff3")]
    EqDiff3,
    /// Two properties of an `owl:AllDisjointProperties` relate the same terms.
    #[serde(rename = "prp-adp")]
    PrpAdp,
    /// Two classes of an `owl:AllDisjointClasses` have the same member.
    #[serde(rename = "cax-adc")]
    CaxAdc,
}
impl OwlPairRule {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::EqDiff2, Self::EqDiff3, Self::PrpAdp, Self::CaxAdc];
    /// The rules about terms that are not equal.
    #[cfg(feature = "engine")]
    pub(crate) const DIFFERENT: [Self; 2] = [Self::EqDiff2, Self::EqDiff3];

    /// The clause of the shared catalogue.
    #[must_use]
    pub const fn clause(self) -> OwlListRuleId {
        match self {
            Self::EqDiff2 => OwlListRuleId::EqDiff2,
            Self::EqDiff3 => OwlListRuleId::EqDiff3,
            Self::PrpAdp => OwlListRuleId::PrpAdp,
            Self::CaxAdc => OwlListRuleId::CaxAdc,
        }
    }
    /// The name that the standard gives it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.clause().name()
    }
    pub(super) fn of(clause: OwlListRuleId) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.clause() == clause)
    }
    /// The class of what has the list, and the property that has it as its value.
    pub(crate) const fn axiom(self) -> [PairName; 2] {
        match self {
            Self::EqDiff2 => [PairName::AllDifferent, PairName::Members],
            Self::EqDiff3 => [PairName::AllDifferent, PairName::DistinctMembers],
            Self::PrpAdp => [PairName::AllDisjointProperties, PairName::Members],
            Self::CaxAdc => [PairName::AllDisjointClasses, PairName::Members],
        }
    }
}
impl fmt::Display for OwlPairRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The terms that these rules name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PairName {
    Type,
    First,
    Rest,
    Nil,
    SameAs,
    AllDifferent,
    AllDisjointProperties,
    AllDisjointClasses,
    Members,
    DistinctMembers,
}
impl PairName {
    const ALL: [Self; 10] = [
        Self::Type,
        Self::First,
        Self::Rest,
        Self::Nil,
        Self::SameAs,
        Self::AllDifferent,
        Self::AllDisjointProperties,
        Self::AllDisjointClasses,
        Self::Members,
        Self::DistinctMembers,
    ];
    const fn iri(self) -> [&'static str; 2] {
        match self {
            Self::Type => [RDF, "type"],
            Self::First => [RDF, "first"],
            Self::Rest => [RDF, "rest"],
            Self::Nil => [RDF, "nil"],
            Self::SameAs => [OWL, "sameAs"],
            Self::AllDifferent => [OWL, "AllDifferent"],
            Self::AllDisjointProperties => [OWL, "AllDisjointProperties"],
            Self::AllDisjointClasses => [OWL, "AllDisjointClasses"],
            Self::Members => [OWL, "members"],
            Self::DistinctMembers => [OWL, "distinctMembers"],
        }
    }
}
/// A term for each [`PairName`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PairNames<T>(pub [T; PairName::ALL.len()]);
impl<T> std::ops::Index<PairName> for PairNames<T> {
    type Output = T;
    fn index(&self, name: PairName) -> &T {
        &self.0[name as usize]
    }
}
impl<T: Clone> PairNames<T> {
    pub async fn resolve<S>(store: &mut S) -> Result<Self, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        // bounded: the names of `PairName`.
        let mut terms = Vec::with_capacity(PairName::ALL.len());
        for name in PairName::ALL {
            let term = store.resolve_iri(&name.iri().concat()).await;
            terms.push(term.map_err(ReasoningError::Storage)?);
        }
        Ok(Self(std::array::from_fn(|place| terms[place].clone())))
    }
    fn of_lists(&self) -> ListNames<T> {
        let term = |name| self[name].clone();
        ListNames {
            first: term(PairName::First),
            rest: term(PairName::Rest),
            nil: term(PairName::Nil),
            same_as: term(PairName::SameAs),
        }
    }
}

/// Something with a list that a rule is about.
pub(crate) struct PairList<T> {
    pub rule: OwlPairRule,
    /// That it is of the class of the rule, and that it has the list.
    pub axioms: [[T; 3]; 2],
    pub members: Result<ListedMembers<T>, MalformedList>,
}
/// Reads the lists of some rules, one after the other.
pub(crate) struct PairLists<'a, P: TripleSource> {
    view: &'a P,
    names: &'a PairNames<P::Term>,
    reader: ListReader<'a, P>,
    // bounded: `OwlPairRule::ALL`.
    rules: std::slice::Iter<'a, OwlPairRule>,
    rows: Option<(OwlPairRule, P::Cursor)>,
    examined: u64,
}
impl<'a, P: TripleSource> PairLists<'a, P> {
    pub fn new(view: &'a P, names: &'a PairNames<P::Term>, rules: &'a [OwlPairRule]) -> Self {
        Self {
            view,
            names,
            reader: ListReader::new(view, names.of_lists()),
            rules: rules.iter(),
            rows: None,
            examined: 0,
        }
    }
    /// Rows that were read.
    pub const fn examined(&self) -> u64 {
        self.examined + self.reader.examined()
    }
    /// The next list, or what should be one. The same one comes again for another rule.
    pub async fn next(&mut self) -> Result<Option<PairList<P::Term>>, ReasoningError<P::Error>> {
        loop {
            let Some((rule, rows)) = &mut self.rows else {
                let Some(rule) = self.rules.next() else {
                    return Ok(None);
                };
                let [_, property] = rule.axiom().map(|name| self.names[name].clone());
                let rows = self.view.scan([None, Some(property), None]).await;
                self.rows = Some((*rule, rows.map_err(ReasoningError::Storage)?));
                continue;
            };
            let rule = *rule;
            let Some(listed) = rows.next().await.map_err(ReasoningError::Storage)? else {
                self.rows = None;
                continue;
            };
            self.examined += 1;
            let [class, _] = rule.axiom().map(|name| self.names[name].clone());
            let typed = [listed[0].clone(), self.names[PairName::Type].clone(), class];
            if self.holds(&typed).await? {
                return Ok(Some(PairList {
                    rule,
                    members: self.reader.members(&listed[2]).await?,
                    axioms: [typed, listed],
                }));
            }
        }
    }
    /// The next member of a list.
    pub async fn member(
        &mut self,
        members: &mut ListedMembers<P::Term>,
    ) -> Result<Option<P::Term>, ReasoningError<P::Error>> {
        self.reader.next(members).await
    }
    async fn holds(&mut self, fact: &[P::Term; 3]) -> Result<bool, ReasoningError<P::Error>> {
        self.examined += 1;
        let rows = self.view.scan(fact.clone().map(Some)).await;
        let mut rows = rows.map_err(ReasoningError::Storage)?;
        let row = rows.next().await.map_err(ReasoningError::Storage)?;
        Ok(row.is_some())
    }
}

/// Lists whose members a store is to compare.
pub struct PairRound<'a, P: TripleSource> {
    /// The finished result of the other rules.
    pub(crate) view: &'a P,
    pub(crate) names: &'a PairNames<P::Term>,
    pub(crate) rules: &'a [OwlPairRule],
    /// Facts that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    #[cfg_attr(
        not(feature = "engine"),
        expect(dead_code, reason = "only the command compares members in bulk")
    )]
    pub(crate) hidden: Arc<[[P::Term; 3]]>,
}
