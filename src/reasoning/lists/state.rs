//! The rules about lists during one run.
use super::{
    Axiom, Instances, MalformedList, Reader,
    reader::{Failure, Reading, Walk},
};
use crate::reasoning::{
    Limit, ReasoningError, ReasoningStore, RunLimits, RunReport, Staging, TripleCursor,
    TripleSource, engine::Round, join::Matches, program::Rule,
};
use rdf_reasoning::OwlListRuleId;
use std::sync::Arc;

type StoreError<S> = ReasoningError<<S as ReasoningStore>::Error>;

/// The list clauses of a selection.
#[derive(Clone, Debug)]
pub(in crate::reasoning) struct ListRules(
    // bounded: the list clauses of the shared catalogue.
    Arc<[OwlListRuleId]>,
);
/// The rules that the lists of a store give, as far as they were read.
pub(in crate::reasoning) struct Lists<T> {
    // bounded: one per property that has a list as its value.
    properties: Vec<Property<T>>,
    /// The names in the lists, once these were read.
    reader: Option<Reader<T>>,
    instances: Instances<T>,
    /// Rules with premises about other facts than the lists.
    // bounded: `Lists::MEMBERS` premises.
    rules: Vec<Rule<T>>,
    /// As `rules`, with more than `Lists::SHORT` premises each.
    // bounded: `Lists::MEMBERS` premises.
    long: Vec<Rule<T>>,
    /// The members of the lists that `rules` are about.
    members: usize,
    /// Whether something that should be a list was none.
    malformed: bool,
}
struct Property<T> {
    iri: &'static str,
    term: Option<T>,
    /// Clauses that conclude a fact about each member from the list alone.
    // bounded: the list clauses of the shared catalogue.
    each: Vec<OwlListRuleId>,
    /// Clauses with a premise for each member.
    // bounded: the list clauses of the shared catalogue.
    whole: Vec<OwlListRuleId>,
}

impl ListRules {
    pub fn new(clauses: impl Iterator<Item = OwlListRuleId>) -> Self {
        Self(clauses.collect())
    }
    /// The terms that name the parts of a list, and what has one.
    pub async fn constants<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<Vec<S::Term>, StoreError<S>> {
        let mut lists = self.start::<S::Term>();
        lists.resolve(store).await?;
        let reader = lists.reader().clone();
        let properties = lists.properties.into_iter().filter_map(|p| p.term);
        let parts = [reader.first, reader.rest, reader.nil, reader.same_as];
        Ok(properties.chain(parts).collect())
    }
    pub fn start<T: Clone + Eq>(&self) -> Lists<T> {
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
        Lists {
            properties,
            reader: None,
            instances: Instances::new(),
            rules: Vec::new(),
            long: Vec::new(),
            members: 0,
            malformed: false,
        }
    }
}
impl<T> Property<T> {
    fn is_chain(&self) -> bool {
        self.whole.contains(&OwlListRuleId::PrpSpo2)
    }
    fn add(&mut self, clause: OwlListRuleId) {
        use OwlListRuleId::{ClsInt1, ClsInt2, ClsOo, ClsUni, PrpSpo2, ScmInt, ScmUni};
        match clause {
            ScmInt | ScmUni | ClsOo => self.each.push(clause),
            ClsInt1 | PrpSpo2 => self.whole.push(clause),
            // They follow from the subclasses of scm-int and scm-uni by cax-sco.
            ClsInt2 | ClsUni => {}
            other => unreachable!("{} does not conclude such a fact", other.name()),
        }
    }
}

impl<T: Clone + Eq + Send + Sync> Lists<T> {
    /// Members of lists that are in memory at the same time. A clause that is about
    /// each member by itself reads a list of any length.
    const MEMBERS: usize = 1 << 20;
    /// Premises of a rule that is applied once for each of them, to its new rows only.
    /// This takes time with the square of their number, so a longer rule is applied to
    /// all rows.
    const SHORT: usize = 16;
    /// Properties of a chain. Every one can multiply the matches, and memory is needed
    /// for each.
    const CHAIN: usize = 32;

    /// Derive what follows from lists, as [`Round::derive`] does for other rules.
    pub async fn derive<S>(
        &mut self,
        store: &mut S,
        round: &Round<'_, S::Snapshot>,
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), StoreError<S>>
    where
        S: ReasoningStore<Term = T>,
    {
        let renamed = self.resolve(store).await?;
        let read = renamed || round.earlier.is_none() || self.changed(round).await?;
        if read {
            self.read(store, round.view, limits, staging, report)
                .await?;
            staging.settle(store).await?;
        }
        let earlier = round.earlier.filter(|_| !read);
        for (rules, earlier) in [(&self.rules, earlier), (&self.long, None)] {
            if !rules.is_empty() {
                // The other rules of this round have added facts, which must not be
                // added again.
                let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
                let round = Round {
                    view: &view,
                    earlier,
                };
                round.derive(store, rules, limits, staging, report).await?;
            }
        }
        Ok(())
    }
    /// Look up the names. The answer is whether one is another term than before.
    async fn resolve<S>(&mut self, store: &mut S) -> Result<bool, StoreError<S>>
    where
        S: ReasoningStore<Term = T>,
    {
        let reader = Some(Reader::resolve(store).await?);
        let mut renamed = reader != self.reader;
        self.reader = reader;
        for property in &mut self.properties {
            let term = store.resolve_iri(property.iri).await;
            let term = Some(term.map_err(ReasoningError::Storage)?);
            renamed |= term != property.term;
            property.term = term;
        }
        Ok(renamed)
    }
    /// Whether the round before added something to a list.
    async fn changed<P>(&self, round: &Round<'_, P>) -> Result<bool, ReasoningError<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        let (Some(reader), Some(earlier)) = (&self.reader, round.earlier) else {
            return Ok(true);
        };
        let properties = self.properties.iter().filter_map(|p| p.term.as_ref());
        // Terms that are equal now can make one list of several.
        let same_as = self.malformed.then_some(&reader.same_as);
        for predicate in [&reader.first, &reader.rest]
            .into_iter()
            .chain(properties)
            .chain(same_as)
        {
            let pattern = [None, Some(predicate.clone()), None];
            let added = round.view.scan_added(earlier, pattern).await;
            let Some(mut rows) = added.map_err(ReasoningError::Storage)? else {
                return Ok(true);
            };
            let row = rows.next().await.map_err(ReasoningError::Storage)?;
            if row.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Read every list again.
    async fn read<S>(
        &mut self,
        store: &mut S,
        view: &S::Snapshot,
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), StoreError<S>>
    where
        S: ReasoningStore<Term = T>,
    {
        // A name in a rule can also be another term than before.
        self.instances = Instances::new();
        self.rules.clear();
        self.long.clear();
        self.members = 0;
        self.malformed = false;
        let mut reading = Reading {
            view,
            examined: &mut report.matches,
            limit: limits.matches.get(),
        };
        for place in 0..self.properties.len() {
            let mut axioms = self.axioms(&reading, place).await?;
            while let Some(axiom) = reading.next(&mut axioms).await? {
                let used = self
                    .apply(store, &mut reading, place, &axiom, staging)
                    .await;
                match used {
                    Ok(()) => {}
                    Err(Failure::Malformed(_)) => self.malformed = true,
                    Err(Failure::Run(error)) => return Err(error),
                }
            }
        }
        Ok(())
    }
    async fn axioms<P>(
        &self,
        reading: &Reading<'_, P>,
        place: usize,
    ) -> Result<P::Cursor, ReasoningError<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        let property = self.properties[place].term.as_ref();
        reading.rows([None, property, None]).await
    }
    fn reader(&self) -> &Reader<T> {
        let reader = self.reader.as_ref();
        reader.unwrap_or_else(|| unreachable!("the names are looked up before a list is read"))
    }
    /// State what follows from one list, or remember the rules that it gives.
    async fn apply<S>(
        &mut self,
        store: &mut S,
        reading: &mut Reading<'_, S::Snapshot>,
        place: usize,
        axiom: &Axiom<T>,
        staging: &mut Staging,
    ) -> Result<(), Failure<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        // Nothing may follow from the start of something that is no list.
        let length = self.length(reading, place, axiom).await?;
        if length == 0 {
            return Ok(());
        }
        if !self.properties[place].each.is_empty() {
            let mut walk = Walk::new(&axiom[2]);
            while let Some(member) = self.reader().next(reading, &mut walk).await? {
                self.state(store, place, axiom, &member, staging).await?;
            }
        }
        if self.properties[place].whole.is_empty() {
            return Ok(());
        }
        self.members += length;
        if self.members > Self::MEMBERS {
            return Err(ReasoningError::LimitExceeded(Limit::ListMembers).into());
        }
        let mut members = Vec::with_capacity(length);
        let mut walk = Walk::new(&axiom[2]);
        while let Some(member) = self.reader().next(reading, &mut walk).await? {
            members.push(member);
        }
        for clause in &self.properties[place].whole {
            let rule = self.instances.of(store, *clause, axiom, &members).await?;
            let rules = if rule.premises.len() > Self::SHORT {
                &mut self.long
            } else {
                &mut self.rules
            };
            rules.push(rule);
        }
        Ok(())
    }
    /// The number of members of a list, or why it is none.
    async fn length<P>(
        &self,
        reading: &mut Reading<'_, P>,
        place: usize,
        axiom: &Axiom<T>,
    ) -> Result<usize, Failure<P::Error>>
    where
        P: TripleSource<Term = T>,
    {
        let mut walk = Walk::new(&axiom[2]);
        while self.reader().next(reading, &mut walk).await?.is_some() {}
        if self.properties[place].is_chain() && walk.length() > Self::CHAIN {
            return Err(Failure::Malformed(MalformedList::TooLong));
        }
        Ok(walk.length())
    }
    /// State what a list alone says about one member.
    async fn state<S>(
        &mut self,
        store: &mut S,
        place: usize,
        axiom: &Axiom<T>,
        member: &T,
        staging: &mut Staging,
    ) -> Result<(), StoreError<S>>
    where
        S: ReasoningStore<Term = T>,
    {
        for clause in &self.properties[place].each {
            let member = std::slice::from_ref(member);
            let fact = self.instances.of(store, *clause, axiom, member).await?;
            staging.found(store, &fact, fact.unbound()).await?;
        }
        Ok(())
    }
    /// Whether something that should be a list was none when the lists were last read.
    pub const fn is_malformed(&self) -> bool {
        self.malformed
    }
    /// Tell the store about everything that should be a list and is none.
    pub async fn report<S>(
        mut self,
        store: &mut S,
        limits: RunLimits,
        report: &mut RunReport,
    ) -> Result<(), StoreError<S>>
    where
        S: ReasoningStore<Term = T>,
    {
        self.resolve(store).await?;
        let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let mut reading = Reading {
            view: &view,
            examined: &mut report.matches,
            limit: limits.matches.get(),
        };
        for place in 0..self.properties.len() {
            let mut axioms = self.axioms(&reading, place).await?;
            while let Some(axiom) = reading.next(&mut axioms).await? {
                match self.length(&mut reading, place, &axiom).await {
                    Ok(_) => {}
                    Err(Failure::Malformed(reason)) => {
                        let told = store.malformed_list(axiom, reason).await;
                        told.map_err(ReasoningError::Storage)?;
                    }
                    Err(Failure::Run(error)) => return Err(error),
                }
            }
        }
        Ok(())
    }
}
