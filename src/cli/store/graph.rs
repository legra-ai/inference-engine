//! One graph while it is reasoned over.
use super::{
    derive::{Derivation, Event, Reservations},
    equality::{Classes, Expansion},
    key::{Key, Order},
    pattern::PatternCursor,
    relation::{Relation, View},
    run::Keys,
    service::Handle,
};
use crate::{
    cli::{
        datatypes::Mentions,
        id::{GraphId, Id, TermClass},
    },
    reasoning::{Inference, bulk::RuleRound},
};
use std::{io, sync::Arc};

/// What the inferred rows of a graph are for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Purpose {
    /// The output.
    Output,
    /// To know what holds in every graph: the graph is empty.
    Axioms,
    /// Only for the rows themselves.
    Base,
}

/// The rows of one graph. Other graphs have nothing to do with it.
pub(in crate::cli) struct Graph {
    pub(super) handle: Handle,
    pub name: GraphId,
    /// The datatypes that its rows mention.
    pub mentions: Mentions,
    pub(super) relation: Relation,
    /// What its triple terms are made of, once a program asks for that.
    pub(super) structures: Option<Relation>,
    purpose: Purpose,
    /// Inferred rows that are not written yet.
    waiting: u64,
    /// The representatives of equal terms, if equality is reasoned over.
    classes: Option<Classes>,
}
/// The closure of the empty graph, of which no row belongs in the output.
#[derive(Clone)]
pub(in crate::cli) struct Base(Keys);

impl Handle {
    /// The next graph with statements of the input. It is handed out once.
    pub async fn next_graph(&self, after: Option<GraphId>) -> io::Result<Option<Graph>> {
        let env = &self.0.env;
        let mut loaded = self.0.loaded.lock().await;
        let mentions = loaded.default_mentions;
        if after.is_none() && !loaded.default.is_empty() {
            let relation = std::mem::take(&mut loaded.default);
            let graph = self.graph(GraphId::DEFAULT, mentions, relation, Purpose::Output);
            return Ok(Some(graph));
        }
        let Some(quads) = loaded.quads.single(env).await?.cloned() else {
            return Ok(None);
        };
        let last = after.and_then(GraphId::name).map_or(0, Id::number);
        let mut rows = quads.range([last + 1, 0, 0, 0]..);
        let Some([name, ..]) = rows.fill().await?.map(|rows| rows[0]) else {
            return Ok(None);
        };
        let datatypes = &loaded.datatypes;
        let mut taken = Taken::default();
        let mut session = env.sort();
        rows.restart([name, 0, 0, 0]..[name + 1, 0, 0, 0]);
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut keys = Vec::with_capacity(rows.len());
            for [_, p, o, s] in rows {
                taken.look(&self.0.lexicon, datatypes, [*p, *o, *s]).await?;
                keys.push(Key::pack([*p, *o, *s]));
            }
            session.extend(&keys).await?;
        }
        let mut relation = Relation::default();
        relation.push(env, session.finish().await?).await?;
        let name = GraphId::named(Id::from_number(name));
        Ok(Some(self.graph(
            name,
            taken.mentions,
            relation,
            Purpose::Output,
        )))
    }
    fn graph(
        &self,
        name: GraphId,
        mentions: Mentions,
        relation: Relation,
        purpose: Purpose,
    ) -> Graph {
        let equality = self.0.equality();
        let classes = equality.then(|| {
            let asserted = relation.runs().map(|(_, keys)| keys);
            Classes::new(asserted.collect())
        });
        Graph {
            classes,
            structures: None,
            waiting: 0,
            handle: self.clone(),
            name,
            mentions,
            relation,
            purpose,
        }
    }
    /// Whether the input has no statement.
    pub async fn is_empty(&self) -> bool {
        let loaded = self.0.loaded.lock().await;
        loaded.default.is_empty() && loaded.quads.runs().is_empty()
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
/// What the rows of a named graph mention.
#[derive(Default)]
struct Taken {
    mentions: Mentions,
    /// The terms of the last row, which are often those of the next one.
    last: [u64; 3],
}
impl Taken {
    async fn look(
        &mut self,
        lexicon: &super::lexicon::Lexicon,
        datatypes: &std::collections::HashMap<Id, Mentions>,
        row: [u64; 3],
    ) -> io::Result<()> {
        let last = std::mem::replace(&mut self.last, row);
        for (number, _) in row.iter().zip(last).filter(|(new, old)| *new != old) {
            let id = Id::from_number(*number);
            let mentions = match id.class() {
                TermClass::Triple => Mentions::of(&lexicon.triple(id).await?.into()),
                TermClass::Iri => datatypes.get(&id).copied().unwrap_or_default(),
                class => match class.datatype() {
                    Some(datatype) => Mentions([datatype].into_iter().collect()),
                    None => continue,
                },
            };
            self.mentions = self.mentions.with(mentions);
        }
        Ok(())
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
        let shared = &self.handle.0;
        match self.purpose {
            // The rows are of representatives; see `complete`.
            Purpose::Output if self.classes.is_some() => {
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
            Purpose::Base => {}
        }
        Ok(rows)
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
    pub(super) const fn classes_mut(&mut self) -> Option<&mut Classes> {
        self.classes.as_mut()
    }
    /// Write what was inferred, if that was not done yet: each row stands for the rows
    /// with every combination of the terms that its terms represent.
    pub async fn complete(&mut self) -> io::Result<()> {
        self.settle().await?;
        let Some(mut classes) = self.classes.take() else {
            return Ok(());
        };
        if self.purpose != Purpose::Output || !self.handle.0.writes_facts() {
            return Ok(());
        }
        if let Some(names) = classes.take_caused().await? {
            self.count_combined(&classes, &names).await?;
        }
        let view = self.relation.view();
        let expansion = Expansion::new(self.handle.clone(), self.name, &classes).await?;
        expansion.write(&view, &classes).await
    }
    /// Store the rows that wait, and return how many are new since the last time.
    pub async fn settle(&mut self) -> io::Result<u64> {
        let env = self.env().clone();
        let Some((keys, reported)) = self.relation.gather(&env).await? else {
            return Ok(0);
        };
        Ok(self.infer(keys).await? - reported)
    }
    /// Add an inferred row without asking whether it is new. The result counts new
    /// rows, of this call or earlier ones.
    pub async fn offer(&mut self, triple: [Id; 3]) -> io::Result<u64> {
        let waiting = self.relation.wait(Key::new(Order::Pos, triple));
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
    /// The rows in runs, with what the triple terms are made of.
    pub(super) fn current(&mut self) -> View {
        let view = self.relation.view();
        match &mut self.structures {
            Some(structures) => view.with_structures(structures.view()),
            None => view,
        }
    }
    /// Whether this is a graph of the input, and not the empty one that is closed to know
    /// what holds in every graph.
    pub fn is_output(&self) -> bool {
        self.purpose == Purpose::Output
    }
    /// Start to apply rules to a view on every worker.
    pub async fn derive(&self, round: &RuleRound<'_, impl AsView>) -> io::Result<Derivation> {
        let reservations = Reservations {
            hidden: round.hidden.clone(),
            review: round.review.clone(),
            reports: round.reports,
        };
        let earlier = round.earlier.map(AsView::as_view);
        Derivation::start(
            self.env(),
            round.rules,
            round.view.as_view(),
            earlier,
            reservations,
        )
        .await
    }
    /// The next tuple to review, or the number of new rows and of examined ones.
    pub async fn advance(
        &mut self,
        derivation: &mut Derivation,
    ) -> io::Result<Result<Inference<Id>, [u64; 2]>> {
        match derivation.next().await? {
            Event::Review(inference) => Ok(Ok(inference)),
            Event::Done(keys, matches) => Ok(Err([self.infer(keys).await?, matches])),
        }
    }
    /// Write all rows to the output, whatever their origin.
    pub async fn publish(&mut self) -> io::Result<()> {
        for run in self.view().await?.0.runs() {
            let shared = &self.handle.0;
            shared.publish(&run.keys, self.name.name()).await?;
        }
        Ok(())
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
        if self.purpose == Purpose::Output && self.classes.is_none() {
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
pub(in crate::cli) trait AsView: crate::reasoning::TripleSource<Term = Id> {
    fn as_view(&self) -> &View;
}
