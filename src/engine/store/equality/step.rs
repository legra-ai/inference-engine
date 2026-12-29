//! One step: the equalities that follow from the facts since the last one.
use super::{
    super::{
        Env,
        graph::{AsView, Graph},
        key::{Key, KeyRange, Order},
        relation::View,
        run::{KeySession, Keys, Run},
        tasks::Tasks,
    },
    Edges, Pairs, Ranks,
    candidates::Candidates,
    causes::Causes,
    components::Components,
    repair::{ConflictRow, Conflicts, Repair, Repaired, conflict, reflexive},
    violations::Check,
};
use crate::{
    engine::id::Id,
    reasoning::{
        EqualityRound, EqualityVocabulary, Evidence, Inference, Premises, Review, RoundStep,
        SingleName, TripleSource,
    },
};
use rdf_reasoning::RuleId;
use sort_governor::{ColumnCursor, ColumnSession};
use std::{io, sync::Arc};

/// What a step has for the caller.
pub(crate) struct Equated {
    conflicts: ColumnCursor<ConflictRow, 8, Env>,
    /// Changed facts that were not added, because the caller decides about them.
    reviews: ColumnCursor<Key, 5, Env>,
    /// Facts that were added since the caller last asked, but for changed ones.
    pub novel: u64,
    same_as: Id,
    /// Rows that were looked at.
    matches: u64,
}
impl Equated {
    pub async fn next(&mut self) -> io::Result<RoundStep<Id>> {
        if let Some(rows) = self.conflicts.fill().await? {
            let row = rows[0];
            self.conflicts.consume(1);
            return Ok(RoundStep::Conflict(conflict(row, self.same_as)));
        }
        if let Some(rows) = self.reviews.fill().await? {
            let triple = rows[0].triple(Order::Pos);
            self.reviews.consume(1);
            return Ok(RoundStep::Review(Inference {
                triple,
                // This store keeps no evidence, and the facts that were replaced are
                // gone.
                evidence: Evidence::Rule {
                    rule: RuleId::EqRepS.into(),
                    premises: Premises::new(Vec::new()),
                },
            }));
        }
        Ok(RoundStep::Done {
            matches: self.matches,
        })
    }
}

impl Graph {
    /// Make terms equal that the added facts say are equal, until no more are.
    pub async fn equate<S>(&mut self, round: &EqualityRound<'_, S>) -> io::Result<Equated>
    where
        S: AsView + TripleSource<Term = Id>,
    {
        let env = self.handle.0.env.clone();
        let limit = Ranks::table_limit(&env);
        let mut novel = self.settle().await?;
        let mut matches = 0;
        let mut conflicts: ColumnSession<ConflictRow, 8, Env> = env.sort_few();
        let mut reviews: Keys = env.sort_few().finish().await?;
        let mut vocabulary = round.vocabulary;
        let mut earlier = round.earlier.map(|earlier| earlier.as_view().clone());
        loop {
            let view = self.current();
            let added = match &earlier {
                Some(earlier) => view.added(earlier),
                None => view.runs(),
            };
            let reflexive = self.reflexive(&env, vocabulary.same_as, &added).await?;
            novel += self.infer_reflexive(reflexive).await?;
            conflicts.push_run(Self::unequal(&env, &added, vocabulary.different_from).await?);
            let candidates = Arc::new(Candidates {
                handle: self.handle.clone(),
                vocabulary,
                values: self.equal_values(&view).await?,
                all: view.runs(),
                added,
            });
            let (edges, caused) = candidates.find().await?;
            let found = self.classify(&view, &candidates, &edges).await?;
            matches += edges.rows() + found.renames.rows();
            let blocked = found.blocked(&env, vocabulary.same_as).await?;
            self.relation.remove(&env, &blocked).await?;
            if let Some(input) = &mut self.input {
                input.remove(&env, &blocked).await?;
            }
            if let Some(classes) = self.classes_mut() {
                classes.contradicted |= !blocked.is_empty();
            }
            if caused {
                self.remember_causes(&env, &vocabulary, &edges, &found.renames)
                    .await?;
            }
            conflicts.push_run(found.conflicts);
            if found.renames.is_empty() {
                break;
            }
            let renames = &found.renames;
            let moved = self.relation.rename(&env, renames, reviews, limit).await?;
            for beside in [&mut self.structures, &mut self.input]
                .into_iter()
                .flatten()
            {
                beside.rename_beside(&env, renames, limit).await?;
            }
            if let Some(classes) = self.classes_mut() {
                classes.add(&env, renames, limit).await?;
            }
            reviews = Self::reviews(&env, round.review.as_ref(), &moved).await?;
            let mut others = env.sort().without(reviews.clone());
            others.push_run(moved);
            self.relation.push(&env, others.finish().await?).await?;
            let now = self.represented(&vocabulary).await?;
            // With another meaning every fact is as good as new.
            earlier = (now == vocabulary).then_some(view);
            vocabulary = now;
        }
        if let Some(classes) = self.classes_mut() {
            classes.vocabulary = Some(vocabulary);
        }
        Ok(Equated {
            conflicts: conflicts.finish().await?.cursor(),
            reviews: reviews.cursor(),
            novel,
            same_as: vocabulary.same_as,
            matches,
        })
    }
    /// Remember which names a property made equal in this step.
    async fn remember_causes(
        &mut self,
        env: &Arc<Env>,
        vocabulary: &EqualityVocabulary<Id>,
        edges: &Edges,
        renames: &Pairs,
    ) -> io::Result<()> {
        let ranks = self.handle.ranks().await?;
        let causes = Causes {
            env,
            ranks: &ranks,
            limit: Ranks::table_limit(env),
            same_as: vocabulary.same_as.number(),
            has_key: vocabulary.single[SingleName::HasKey].number(),
        };
        let names = causes.of(edges, renames).await?;
        if let Some(classes) = self.classes_mut() {
            classes.add_caused(env, names);
        }
        Ok(())
    }
    async fn reviews(
        env: &Arc<Env>,
        review: Option<&Review<Id>>,
        moved: &Keys,
    ) -> io::Result<Keys> {
        match review {
            Some(review) => review.of(env, moved).await,
            None => Ok(env.sort_few().finish().await?),
        }
    }
    async fn represented(
        &self,
        vocabulary: &EqualityVocabulary<Id>,
    ) -> io::Result<EqualityVocabulary<Id>> {
        Ok(EqualityVocabulary {
            rdf_type: self.representative(vocabulary.rdf_type).await?,
            same_as: self.representative(vocabulary.same_as).await?,
            different_from: self.representative(vocabulary.different_from).await?,
            functional: self.representative(vocabulary.functional).await?,
            inverse_functional: self.representative(vocabulary.inverse_functional).await?,
            single: {
                let mut single = vocabulary.single;
                for name in &mut single.0 {
                    *name = self.representative(*name).await?;
                }
                single
            },
            pairs: match vocabulary.pairs {
                Some(mut pairs) => {
                    for name in &mut pairs.0 {
                        *name = self.representative(*name).await?;
                    }
                    Some(pairs)
                }
                None => None,
            },
        })
    }
    /// The terms that some runs state to be different from themselves.
    async fn unequal(
        env: &Arc<Env>,
        added: &[Arc<Run>],
        different_from: Id,
    ) -> io::Result<Conflicts> {
        let mut unequal = env.sort_few();
        for run in added {
            let range = KeyRange::prefix(&[different_from.number()]);
            let mut rows = run.keys.range(range);
            while let Some(rows) = rows.next().await? {
                let rows = rows.iter().map(|key| key.fields());
                let rows = rows.filter(|[_, o, s]| o == s);
                // bounded: one block of rows.
                let rows: Vec<_> = rows.map(|[p, term, _]| reflexive(term, p)).collect();
                unequal.extend(&rows).await?;
            }
        }
        Ok(unequal.finish().await?)
    }
    /// Which terms the edges make equal, and which edges cannot be.
    pub(super) async fn classify(
        &self,
        view: &View,
        facts: &Candidates,
        edges: &Edges,
    ) -> io::Result<Repaired> {
        let vocabulary = &facts.vocabulary;
        let shared = &self.handle.0;
        let env = &shared.env;
        if edges.is_empty() {
            return Repaired::sound(env, env.sort_few().finish().await?).await;
        }
        let ranks = self.handle.ranks().await?;
        let limit = Ranks::table_limit(env);
        let components = Components {
            env,
            ranks: &ranks,
            limit,
        };
        let renames = components.of(edges).await?;
        let check = Check {
            env,
            ranks: &ranks,
            lexicon: &shared.lexicon,
            different_from: vocabulary.different_from.number(),
            view,
            facts,
            renames: &renames,
        };
        let violations = check.run().await?;
        if violations.classes.is_empty() {
            return Repaired::sound(env, renames).await;
        }
        let contradicting = violations.edges(env, &renames, edges).await?;
        let repair = Repair {
            env,
            ranks: &ranks,
            lexicon: &shared.lexicon,
            limit,
            same_as: vocabulary.same_as.number(),
        };
        let mut repaired = repair.run(&contradicting, &violations).await?;
        let mut all = env.sort();
        all.push_run(violations.sound(env, &renames).await?);
        all.push_run(repaired.renames);
        repaired.renames = all.finish().await?;
        Ok(repaired)
    }
    /// The facts that each term of some runs equals itself, without the known ones.
    async fn reflexive(&self, env: &Arc<Env>, same_as: Id, added: &[Arc<Run>]) -> io::Result<Keys> {
        /// Rows that one task reads.
        const PART: u64 = 256 * 1024;
        let sort = KeySession::with_storage(env.budget.plan(), env.clone()).distinct();
        let mut facts = self.relation.others(sort);
        let empty = facts.fork();
        let parts = added.iter().flat_map(|run| {
            let parts = run.keys.split(.., PART).into_iter();
            parts.map(|part| (&run.keys, part))
        });
        let mut tasks = Tasks::new(env.budget.workers(), parts, |(run, part)| {
            Reflexive::new(same_as, empty.fork()).read(run.range(part))
        });
        while let Some(part) = tasks.next().await? {
            facts.join(part).await?;
        }
        drop(tasks);
        let facts = facts.with_workers(env.budget.workers());
        Ok(facts.finish().await?)
    }
}

/// Collects the terms of rows.
struct Reflexive {
    same_as: u64,
    facts: KeySession,
    /// The terms of the last row, which are often those of the next one.
    last: [u64; 3],
}
impl Reflexive {
    const fn new(same_as: Id, facts: KeySession) -> Self {
        Self {
            same_as: same_as.number(),
            facts,
            last: [0; 3],
        }
    }
    async fn read(mut self, mut rows: ColumnCursor<Key, 5, Env>) -> io::Result<KeySession> {
        self.extend(&[self.same_as]).await?;
        // bounded: three for each row of one block.
        let mut terms = Vec::new();
        while let Some(rows) = rows.next().await? {
            for key in rows {
                let fields = key.fields();
                let last = std::mem::replace(&mut self.last, fields);
                let new = fields.into_iter().zip(last).filter(|(new, old)| new != old);
                terms.extend(new.map(|(term, _)| term));
            }
            self.extend(&terms).await?;
            terms.clear();
        }
        self.facts.flush().await?;
        Ok(self.facts)
    }
    async fn extend(&mut self, terms: &[u64]) -> io::Result<()> {
        let facts = terms
            .iter()
            .map(|term| Key::pack([self.same_as, *term, *term]));
        // bounded: three for each row of one block.
        self.facts.extend(&facts.collect::<Vec<_>>()).await?;
        Ok(())
    }
}

impl Repaired {
    /// There was nothing to repair.
    async fn sound(env: &Arc<Env>, renames: Pairs) -> io::Result<Self> {
        Ok(Self {
            renames,
            conflicts: env.sort_few().finish().await?,
            refused: env.sort_few().finish().await?,
        })
    }
    /// The facts `owl:sameAs` that are not true. Rules do not read them.
    async fn blocked(&self, env: &Arc<Env>, same_as: Id) -> io::Result<Keys> {
        let mut blocked: KeySession = env.sort_few();
        blocked.push_run(self.refused.clone());
        let mut rows = self.conflicts.cursor();
        while let Some(rows) = rows.next().await? {
            for [a, b, p, o, s, ..] in rows {
                if *p == same_as.number() && [a, b] == [o.min(s), o.max(s)] {
                    blocked.extend(&[Key::pack([*p, *o, *s])]).await?;
                }
            }
        }
        Ok(blocked.finish().await?)
    }
}
