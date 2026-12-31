//! A copy of a graph that keeps apart what the rules of a program conclude.
use super::{
    super::{
        Env,
        equality::{Drafted, DraftedRun, Pairs, WrittenTo},
        graph::{Graph, Purpose},
        key::{Key, Order},
        relation::Relation,
        run::Keys,
        stated::Stated,
    },
    taken_back::TakingBack,
};
use crate::{engine::id::Id, reasoning::Conclusions};
use std::{io, sync::Arc};

/// What a draft has beside its rows.
pub(in super::super) struct Draft {
    pub stated: Stated,
    /// What rules concluded, with the names that the terms had then. Some of it can also be a
    /// conclusion of the named rules, or an expected fact.
    lasting: Relation,
    /// The expected facts that nothing else had concluded before.
    expected: Relation,
    /// Conclusions that no graph with a model has.
    refused: Relation,
    /// The literals that rules name in lasting conclusions.
    written: Arc<Drafted>,
    /// What the rules conclude that run now. `None` for the named rules.
    now: Option<Conclusions>,
}
/// What the rules concluded on drafts of one graph, and the input does not state.
#[derive(Default)]
pub(crate) struct Concluded {
    facts: Option<Keys>,
    /// Those that no graph with a model has.
    refused: Option<Keys>,
    /// The terms that had representatives. The facts can have these names.
    names: Vec<Pairs>,
    /// The literals that rules wrote on each draft.
    // bounded: one for each layer of a finite program.
    written: Vec<DraftedRun>,
}

impl Draft {
    /// What the conclusions of now are compared with, to find the new ones. `None` for the rows
    /// of the graph.
    pub fn known(&self) -> Option<&Relation> {
        (self.now == Some(Conclusions::Lasting)).then_some(&self.lasting)
    }
    pub const fn keeps_all(&self) -> bool {
        matches!(self.now, Some(Conclusions::Lasting))
    }
    pub const fn record(&mut self, now: Option<Conclusions>) {
        self.now = now;
    }
    /// Take in a conclusion that is not sorted yet. Returns how many wait.
    pub fn wait(&mut self, key: Key) -> usize {
        match self.now {
            Some(Conclusions::Lasting) => self.lasting.wait(key),
            _ => 0,
        }
    }
    pub fn refuse(&mut self, key: Key) -> usize {
        match self.now {
            Some(Conclusions::Lasting) => self.refused.wait(key),
            _ => 0,
        }
    }
    /// Sort what waits.
    pub async fn settle(&mut self, env: &Arc<Env>) -> io::Result<()> {
        for relation in [&mut self.lasting, &mut self.refused] {
            if let Some((keys, _)) = relation.gather(env).await? {
                relation.push(env, keys).await?;
            }
        }
        Ok(())
    }
    /// Take in new conclusions of a round. Returns those that the graph does not have yet.
    pub async fn take(
        &mut self,
        env: &Arc<Env>,
        graph: &Relation,
        found: Keys,
    ) -> io::Result<Keys> {
        if !self.keeps_all() {
            return Ok(found);
        }
        self.lasting.push(env, found.clone()).await?;
        let mut new = graph.others(env.sort());
        new.push_run(found);
        Ok(new.finish().await?)
    }
    /// Remember new rows of the graph, if they are expected facts.
    pub async fn expect(&mut self, env: &Arc<Env>, new: &Keys) -> io::Result<()> {
        if self.now == Some(Conclusions::Expected) {
            self.expected.push(env, new.clone()).await?;
        }
        Ok(())
    }
}
impl Relation {
    /// All rows as one run, without those of some others.
    async fn beside(&self, env: &Arc<Env>, others: &[Keys]) -> io::Result<Keys> {
        let mut session = env.sort();
        for keys in others {
            session = session.without(keys.clone());
        }
        for (_, keys) in self.runs() {
            session.push_run(keys);
        }
        Ok(session.finish().await?)
    }
}
impl Graph {
    /// A draft of this graph, from which nothing is derived yet, with what earlier drafts
    /// concluded. `merges` is whether equal terms get representatives.
    pub async fn draft(&self, earlier: &Concluded, merges: bool) -> io::Result<Self> {
        let env = self.env().clone();
        let mut graph = self.copy_for(Purpose::Draft { merges }).await?;
        let mut draft = Draft {
            stated: self.stated(),
            lasting: Relation::default(),
            expected: Relation::default(),
            refused: Relation::default(),
            written: Drafted::new(&env),
            now: None,
        };
        if let Some(facts) = &earlier.facts {
            draft.lasting.push(&env, facts.clone()).await?;
            graph.relation.push(&env, facts.clone()).await?;
        }
        if let Some(refused) = &earlier.refused {
            draft.refused.push(&env, refused.clone()).await?;
        }
        if let (Some(classes), Some(own)) = (&mut graph.classes, &self.classes) {
            classes.share_asked(own.asked().clone());
        }
        graph.draft = Some(draft);
        Ok(graph)
    }
    /// Say what the rules conclude that run next.
    pub fn record(&mut self, conclusions: Option<Conclusions>) {
        if let Some(draft) = &mut self.draft {
            draft.record(conclusions);
        }
    }
    pub const fn is_draft(&self) -> bool {
        self.draft.is_some()
    }
    /// Whether a conclusion counts that the graph has already.
    pub fn keeps_all(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::keeps_all)
    }
    /// What gets to know the literals that the rules write that run now. An expected fact does
    /// not stay, so nobody asks for its literals.
    pub(in super::super) fn written_to(&self) -> Option<WrittenTo> {
        let classes = self.classes()?;
        match &self.draft {
            None => Some(WrittenTo::Graph(classes.asked().clone())),
            Some(draft) if draft.keeps_all() => Some(WrittenTo::Draft(draft.written.clone())),
            Some(_) => None,
        }
    }
    /// Remember a conclusion that no graph with a model has, in place of storing it.
    pub async fn refuse(&mut self, triple: [Id; 3]) -> io::Result<()> {
        let limit = Relation::waiting_limit(self.env());
        let env = self.env().clone();
        if let Some(draft) = &mut self.draft
            && draft.refuse(Key::new(Order::Pos, triple)) >= limit
        {
            draft.settle(&env).await?;
        }
        Ok(())
    }
    /// End a draft: add what was concluded to `earlier`, without the annotations of the expected
    /// facts that are gone now. After the last draft, the temporary facts go too.
    pub async fn conclude(
        mut self,
        mut earlier: Concluded,
        is_last: bool,
    ) -> io::Result<Concluded> {
        self.settle().await?;
        self.handle.find_in_draft(false);
        let env = self.env().clone();
        let draft = self.draft.take();
        let draft = draft.ok_or_else(|| io::Error::other("the graph is no draft"))?;
        let mut taking = TakingBack {
            env: &env,
            handle: &self.handle,
            classes: self.classes(),
            facts: draft.lasting.beside(&env, &draft.stated.runs).await?,
            refused: draft.refused.beside(&env, &[]).await?,
        };
        if !draft.expected.is_empty() {
            let expected = draft.expected.beside(&env, &[]).await?;
            taking.forget_expected(&expected).await?;
        }
        if is_last {
            taking.forget_temporary().await?;
            self.handle.settle_findings(&taking.refused).await?;
        }
        earlier.written.push(draft.written.finish(&env).await?);
        if is_last && let Some(classes) = self.classes() {
            let asked = classes.asked();
            asked
                .settle(&earlier.written, &taking.facts, &draft.stated)
                .await?;
        }
        earlier.facts = Some(taking.facts);
        earlier.refused = Some(taking.refused);
        earlier
            .names
            .extend(self.classes().and_then(|c| c.renames()).cloned());
        Ok(earlier)
    }
    /// Start with what the drafts of this graph concluded. A strict run also takes what no graph
    /// with a model has, and then says so.
    pub async fn adopt(&mut self, concluded: Concluded, is_strict: bool) -> io::Result<()> {
        let mut new = self.relation.others(self.env().sort());
        if let Some(facts) = concluded.facts {
            new.push_run(facts);
        }
        if let Some(refused) = concluded.refused.filter(|_| is_strict) {
            new.push_run(refused);
        }
        self.names_of_drafts = concluded.names;
        let new = new.finish().await?;
        self.infer(new).await?;
        Ok(())
    }
    /// Refuse a result with names that only a draft had for its terms.
    pub(in super::super) async fn check_names(&self) -> io::Result<()> {
        for names in &self.names_of_drafts {
            let mut rows = names.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: two for each row of one block.
                let mut terms = rows.as_flattened().to_vec();
                if let Some(classes) = self.classes() {
                    classes.rename_all(&mut terms).await?;
                }
                let (pairs, _) = terms.as_chunks::<2>();
                if pairs.iter().any(|[term, name]| term != name) {
                    return Err(io::Error::other(
                        "expected or temporary facts of SHACL rules make two terms equal, which \
                         is not supported yet",
                    ));
                }
            }
        }
        Ok(())
    }
}
