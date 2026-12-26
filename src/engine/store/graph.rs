//! One graph while it is reasoned over.
use super::{
    derive::UsedRow,
    drafts::Draft,
    equality::{Classes, Pairs},
    key::{Key, Order},
    pattern::PatternCursor,
    relation::{Relation, View},
    run::Keys,
    service::Handle,
    stated::Stated,
    subclasses::Subclasses,
    tiers::Tiers,
};
use crate::engine::{
    datatypes::Mentions,
    id::{GraphId, Id},
};
use std::{io, sync::Arc};

/// What the inferred rows of a graph are for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Purpose {
    /// The output.
    Output,
    /// To know what holds in every graph: the graph is empty.
    Axioms,
    /// Only for the rows themselves.
    Base,
    /// A graph of the input to look at, of which nothing is written.
    Copy,
    /// To learn what the rules of a program conclude. Nothing is written or counted.
    Draft {
        /// Whether equal terms get representatives.
        merges: bool,
    },
}

/// The rows of one graph. Other graphs have nothing to do with it.
pub(crate) struct Graph {
    pub(super) handle: Handle,
    pub name: GraphId,
    /// The datatypes that its rows mention.
    pub mentions: Mentions,
    pub(super) relation: Relation,
    /// What its triple terms are made of, once a program asks for that.
    pub(super) structures: Option<Relation>,
    /// The facts of the input alone, if a rule asks for them.
    pub(super) input: Option<Relation>,
    /// How many rows the relations of groups have.
    pub(super) groups: u64,
    /// Whether the relations of paths have rows that nobody has asked for.
    pub(super) has_new_paths: bool,
    /// What its relations of classes with their subclasses have.
    pub(super) subclasses: Subclasses,
    /// The rows of the relations that only the program knows.
    pub(super) own: Relation,
    /// What rules required to be absent, for a check at the end.
    pub(super) used: Tiers<UsedRow, 5>,
    pub(super) purpose: Purpose,
    /// Inferred rows that are not written yet.
    waiting: u64,
    /// The representatives of equal terms, if equality is reasoned over.
    pub(super) classes: Option<Classes>,
    /// The statements of the input, if inferred rows are held back until the graph is
    /// complete. Representatives hold them back anyway.
    pub(super) held_back_from: Option<Stated>,
    /// What a draft has beside its rows.
    pub(super) draft: Option<Draft>,
    /// The names that terms had in the drafts of this graph.
    // bounded: one for each draft.
    pub(super) names_of_drafts: Vec<Pairs>,
}
/// The closure of the empty graph, of which no row belongs in the output.
#[derive(Clone)]
pub(crate) struct Base(Keys);

impl Handle {
    pub(super) fn graph(
        &self,
        name: GraphId,
        mentions: Mentions,
        relation: Relation,
        purpose: Purpose,
    ) -> Graph {
        let equality = self.0.equality();
        let holds_back = !equality && self.0.holds_back() && purpose == Purpose::Output;
        let merges = match purpose {
            Purpose::Copy => false,
            Purpose::Draft { merges } => merges,
            Purpose::Output | Purpose::Axioms | Purpose::Base => true,
        };
        let classes = (equality && merges).then(|| {
            let asserted = relation.runs().map(|(_, keys)| keys);
            Classes::new(asserted.collect())
        });
        let mut graph = Graph {
            classes,
            held_back_from: None,
            draft: None,
            names_of_drafts: Vec::new(),
            structures: None,
            input: None,
            groups: 0,
            has_new_paths: false,
            subclasses: Subclasses::default(),
            own: Relation::default(),
            used: Tiers::default(),
            waiting: 0,
            handle: self.clone(),
            name,
            mentions,
            relation,
            purpose,
        };
        graph.held_back_from = holds_back.then(|| graph.stated());
        graph
    }
    /// The empty default graph.
    pub fn empty_graph(&self) -> Graph {
        let (name, none) = (GraphId::DEFAULT, Mentions::default());
        self.graph(name, none, Relation::default(), Purpose::Output)
    }
    /// The empty graph, closed to learn what holds in every graph.
    pub fn axioms(&self, mentions: Mentions) -> Graph {
        self.graph(
            GraphId::EMPTY,
            mentions,
            Relation::default(),
            Purpose::Axioms,
        )
    }
    /// The empty graph, closed to start other graphs from.
    pub fn base(&self, mentions: Mentions) -> Graph {
        self.graph(GraphId::EMPTY, mentions, Relation::default(), Purpose::Base)
    }
}
impl Graph {
    pub(super) fn env(&self) -> &Arc<super::Env> {
        &self.handle.0.env
    }
    /// Take in new inferred rows, which no run has. Returns how many there are.
    pub(super) async fn infer(&mut self, keys: Keys) -> io::Result<u64> {
        let rows = keys.rows();
        if rows == 0 {
            return Ok(0);
        }
        let env = self.env().clone();
        self.relation.push(&env, keys.clone()).await?;
        self.open_new_triple_terms(&keys).await?;
        let shared = &self.handle.0;
        match self.purpose {
            // The rows are of representatives; see `complete`.
            Purpose::Output if self.waits() => {
                self.waiting = self.waiting.saturating_add(rows);
                shared.check_inferred(self.waiting)?;
            }
            Purpose::Output => {
                shared.count_inferred(rows, 0)?;
                shared.emit_inferred(&keys, self.name.name()).await?;
            }
            Purpose::Axioms => {
                shared.count_inferred(rows, rows)?;
                let mut axioms = (*shared.axioms()).clone();
                let mut rows = keys.cursor();
                while let Some(keys) = rows.next().await? {
                    for key in keys {
                        axioms.learn(key.triple(Order::Pos))?;
                    }
                }
                shared.learn(axioms);
            }
            // A program that never ends has to end here, too.
            Purpose::Draft { .. } => {
                self.waiting = self.waiting.saturating_add(rows);
                shared.check_inferred(self.waiting)?;
            }
            Purpose::Base | Purpose::Copy => {}
        }
        Ok(rows)
    }
    /// Whether inferred rows are written when the graph is complete.
    const fn waits(&self) -> bool {
        self.classes.is_some() || self.held_back_from.is_some()
    }
    /// Take in the facts that terms equal themselves. They only count if the output has
    /// them.
    pub(super) async fn infer_reflexive(&mut self, keys: Keys) -> io::Result<u64> {
        if self.handle.0.expands() || self.purpose != Purpose::Output {
            return self.infer(keys).await;
        }
        let rows = keys.rows();
        let env = self.env().clone();
        self.relation.push(&env, keys).await?;
        Ok(rows)
    }
    /// The term that stands for this one in the rows.
    pub async fn representative(&self, term: Id) -> io::Result<Id> {
        match &self.classes {
            Some(classes) => classes.representative(term).await,
            None => Ok(term),
        }
    }
    pub(super) const fn classes(&self) -> Option<&Classes> {
        self.classes.as_ref()
    }
    pub(super) const fn classes_mut(&mut self) -> Option<&mut Classes> {
        self.classes.as_mut()
    }
    /// Store the rows that wait, and return how many are new since the last time.
    pub async fn settle(&mut self) -> io::Result<u64> {
        let env = self.env().clone();
        if let Some(draft) = &mut self.draft {
            draft.settle(&env).await?;
        }
        let Some((keys, reported)) = self.relation.gather(&env).await? else {
            return Ok(0);
        };
        self.refuse_failures(&keys).await?;
        if let Some(draft) = &mut self.draft {
            draft.expect(&env, &keys).await?;
        }
        Ok(self.infer(keys).await? - reported)
    }
    /// Add an inferred row without asking whether it is new. The result counts new
    /// rows, of this call or earlier ones.
    pub async fn offer(&mut self, triple: [Id; 3]) -> io::Result<u64> {
        let key = Key::new(Order::Pos, triple);
        let kept = self.draft.as_mut().map_or(0, |draft| draft.wait(key));
        let waiting = self.relation.wait(key).max(kept);
        if waiting < Relation::waiting_limit(self.env()) {
            return Ok(0);
        }
        self.settle().await
    }
    /// Add an inferred row, and answer whether it is new. The second number counts
    /// other new rows, as for [`Self::offer`].
    pub async fn insert(&mut self, triple: [Id; 3]) -> io::Result<(bool, u64)> {
        let key = Key::new(Order::Pos, triple);
        if self.relation.contains(key).await? {
            return Ok((false, 0));
        }
        self.relation.report();
        if self.relation.wait(key) < Relation::waiting_limit(self.env()) {
            return Ok((true, 0));
        }
        Ok((true, self.settle().await?))
    }
    pub async fn contains(&self, triple: [Id; 3]) -> io::Result<bool> {
        self.relation.contains(Key::new(Order::Pos, triple)).await
    }
    /// The rows now, and how many of them are new since the last count.
    pub async fn view(&mut self) -> io::Result<(View, u64)> {
        let novel = self.settle().await?;
        Ok((self.current(), novel))
    }
    /// The rows in runs, with what the triple terms are made of and the facts of the input.
    pub(super) fn current(&mut self) -> View {
        let mut view = self.relation.view();
        if let Some(structures) = &mut self.structures {
            view = view.with_structures(structures.view());
        }
        if let Some(input) = &mut self.input {
            view = view.with_input(input.view());
        }
        view
    }
    /// The same statements in a graph of its own, before anything is derived. Nothing that it
    /// infers is written or counted, and equal terms have no representatives.
    pub async fn copy(&self) -> io::Result<Self> {
        self.copy_for(Purpose::Copy).await
    }
    /// The same statements once more, before anything is derived, to derive something else.
    pub async fn again(&self) -> io::Result<Self> {
        self.copy_for(self.purpose).await
    }
    pub(super) async fn copy_for(&self, purpose: Purpose) -> io::Result<Self> {
        let env = self.env().clone();
        // Runs do not change, so these are the same ones and take no space.
        let mut relation = Relation::default();
        for keys in self.stated().runs.iter() {
            relation.push(&env, keys.clone()).await?;
        }
        let (name, mentions) = (self.name, self.mentions);
        Ok(self.handle.graph(name, mentions, relation, purpose))
    }
    /// The rows of the input, before anything is derived.
    pub fn stated_view(&mut self) -> View {
        self.relation.view()
    }
    /// Whether this is a graph of the input or a draft of one, and not the empty one that is
    /// closed to know what holds in every graph.
    pub fn is_output(&self) -> bool {
        matches!(self.purpose, Purpose::Output | Purpose::Draft { .. })
    }
    /// The rows of this graph to start others from. `None` if the output has to show
    /// some of them.
    pub async fn into_base(mut self) -> io::Result<Option<Base>> {
        let env = self.env().clone();
        self.settle().await?;
        let mut session = env.sort();
        for run in self.relation.view().runs() {
            session.push_run(run.keys.clone());
        }
        let keys: Keys = session.finish().await?;
        let axioms = self.handle.0.axioms();
        let mut rows = keys.cursor();
        while let Some(keys) = rows.next().await? {
            let mut triples = keys.iter().map(|key| key.triple(Order::Pos));
            if !triples.all(|triple| axioms.hides(&triple)) {
                return Ok(None);
            }
        }
        Ok(Some(Base(keys)))
    }
    /// Add the rows of the closed empty graph, and return a view of only those that
    /// the input lacks. No rule derives anything new from them alone.
    pub async fn start_from(&mut self, Base(keys): &Base) -> io::Result<View> {
        let env = self.env().clone();
        let mut session = self.relation.others(env.sort());
        session.push_run(keys.clone());
        let keys = session.finish().await?;
        if self.purpose == Purpose::Output && !self.waits() {
            self.handle.0.count_inferred(keys.rows(), keys.rows())?;
        }
        let asserted = std::mem::take(&mut self.relation);
        let (relation, view) = asserted.on(&env, keys).await?;
        self.relation = relation;
        Ok(view)
    }
}
impl View {
    pub fn scan(&self, handle: &Handle, pattern: [Option<Id>; 3]) -> PatternCursor {
        PatternCursor::new(&handle.0.env, self.runs(), pattern)
    }
    /// The same, with a cursor of this view that is not needed any more.
    pub async fn scan_again(
        &self,
        previous: PatternCursor,
        pattern: [Option<Id>; 3],
    ) -> io::Result<PatternCursor> {
        previous.again(self.runs(), pattern).await
    }
    pub fn scan_added(
        &self,
        handle: &Handle,
        earlier: &Self,
        pattern: [Option<Id>; 3],
    ) -> PatternCursor {
        PatternCursor::new(&handle.0.env, self.added(earlier), pattern)
    }
}
/// Something that has the rows of a graph at one moment.
pub(crate) trait AsView: crate::reasoning::TripleSource<Term = Id> {
    fn as_view(&self) -> &View;
}
