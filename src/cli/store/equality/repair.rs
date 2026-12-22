//! Makes the terms of a class with a contradiction equal as far as possible.
use super::{
    super::{
        Env,
        key::Key,
        lexicon::Lexicon,
        run::{KeySession, Keys},
    },
    EdgeRow, Pairs, Ranks,
    forest::{Forest, IdMap},
    values::Values,
    violations::{ClassEdgeRow, EnemyRow},
};
use crate::{
    cli::id::Id,
    reasoning::{EqualityConflict, EqualityConflictReason},
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{collections::BTreeSet, io, sync::Arc};

/// An edge that was not followed, why, and the two terms that are different.
pub(super) type ConflictRow = [u64; 8];
pub(super) type Conflicts = ColumnRun<ConflictRow, 8, Env>;

/// Why two classes stay apart.
#[derive(Clone, Copy)]
enum Reason {
    Stated([u64; 2]),
    Values([u64; 2]),
    Fixed([u64; 2]),
    /// There is no room for the terms.
    TooMany([u64; 2]),
}
impl Reason {
    fn conflict(self, [a, b, p, o, s]: EdgeRow) -> ConflictRow {
        let (code, [x, y]) = match self {
            Self::Stated(terms) => (0, terms),
            Self::Values(terms) => (1, terms),
            Self::Fixed(terms) => (2, terms),
            Self::TooMany(terms) => (3, terms),
        };
        [a, b, p, o, s, code, x, y]
    }
}
/// The conflict that a row stands for.
pub(super) fn conflict([a, b, p, o, s, code, x, y]: ConflictRow) -> EqualityConflict<Id> {
    let terms = [x, y].map(Id::from_number);
    EqualityConflict {
        terms: [a, b].map(Id::from_number),
        statement: [s, p, o].map(Id::from_number),
        reason: match code {
            0 => EqualityConflictReason::DeclaredDifferent(terms),
            1 => EqualityConflictReason::DifferentValues(terms),
            2 => EqualityConflictReason::FixedMeanings(terms),
            _ => EqualityConflictReason::TooManyTerms(terms),
        },
    }
}
/// A term that is stated to be different from itself.
pub(super) fn reflexive(term: u64, predicate: u64) -> ConflictRow {
    Reason::Stated([term; 2]).conflict([term, term, predicate, term, term])
}

/// What is left of classes with a contradiction.
pub(super) struct Repaired {
    pub renames: Pairs,
    pub conflicts: Conflicts,
    /// The facts `owl:sameAs` of the classes that are not made equal at all.
    pub refused: Keys,
}

/// Follows the edges of one class after the other, in their order. An edge that makes
/// different terms equal is left out, and reported.
///
/// The order is that of the identifiers, so the result does not depend on workers or
/// the order in which facts were found. A class with more terms than there is room for
/// is not made equal at all, and reported once.
pub(super) struct Repair<'a> {
    pub env: &'a Arc<Env>,
    pub ranks: &'a Ranks,
    pub lexicon: &'a Lexicon,
    pub limit: usize,
    pub same_as: u64,
}
/// One class.
struct Class<'a> {
    forest: Forest<'a>,
    /// For each representative the pairs of its members and terms that differ.
    // bounded: `limit` pairs, checked while they are read.
    enemies: IdMap<BTreeSet<[u64; 2]>>,
    values: Values,
}
impl Repair<'_> {
    pub async fn run(
        &self,
        edges: &ColumnRun<ClassEdgeRow, 6, Env>,
        enemies: &ColumnRun<EnemyRow, 3, Env>,
    ) -> io::Result<Repaired> {
        let mut renames: ColumnSession<[u64; 2], 2, Env> = self.env.sort();
        let mut conflicts: ColumnSession<ConflictRow, 8, Env> = self.env.sort_few();
        let mut refused: KeySession = self.env.sort_few();
        let mut enemies = enemies.cursor();
        let mut rows = edges.cursor();
        while let Some(found) = rows.fill().await? {
            let [name, first @ ..] = found[0];
            let class = self.class(name, &mut enemies).await?;
            let followed = match class {
                Some(class) => self.follow(name, class, &mut rows, &mut conflicts).await?,
                None => None,
            };
            if let Some(new) = followed {
                renames.extend(&new).await?;
            } else {
                let [a, b, ..] = first;
                let reason = Reason::TooMany([a, b]);
                conflicts.extend(&[reason.conflict(first)]).await?;
                self.refuse(name, edges, &mut refused).await?;
                rows.restart([name + 1, 0, 0, 0, 0, 0]..);
            }
        }
        Ok(Repaired {
            renames: renames.finish().await?,
            conflicts: conflicts.finish().await?,
            refused: refused.finish().await?,
        })
    }
    /// The renames of one class. `None` if there is no room for its terms.
    async fn follow(
        &self,
        name: u64,
        mut class: Class<'_>,
        rows: &mut ColumnCursor<ClassEdgeRow, 6, Env>,
        conflicts: &mut ColumnSession<ConflictRow, 8, Env>,
    ) -> io::Result<Option<Vec<[u64; 2]>>> {
        while let Some(found) = rows.fill().await? {
            let mine = found.partition_point(|[class, ..]| *class == name);
            for [_, edge @ ..] in &found[..mine] {
                match class.follow(edge, self.ranks).await? {
                    Ok(true) => {}
                    Ok(false) => return Ok(None),
                    Err(reason) => conflicts.extend(&[reason.conflict(*edge)]).await?,
                }
            }
            let ended = mine < found.len();
            rows.consume(mine);
            if ended {
                break;
            }
        }
        Ok(Some(class.renames()))
    }
    /// Collect the facts that the rules may not read, since their terms stay apart.
    async fn refuse(
        &self,
        name: u64,
        edges: &ColumnRun<ClassEdgeRow, 6, Env>,
        refused: &mut KeySession,
    ) -> io::Result<()> {
        let mut rows = edges.range([name, 0, 0, 0, 0, 0]..[name + 1, 0, 0, 0, 0, 0]);
        while let Some(rows) = rows.next().await? {
            let stated = rows.iter().filter(|[.., p, _, _]| *p == self.same_as);
            // bounded: one block of rows.
            let facts: Vec<_> = stated
                .map(|[.., p, o, s]| Key::pack([*p, *o, *s]))
                .collect();
            refused.extend(&facts).await?;
        }
        Ok(())
    }
    /// A class of which no edge was followed. `None` if there is no room.
    async fn class(
        &self,
        name: u64,
        rows: &mut ColumnCursor<EnemyRow, 3, Env>,
    ) -> io::Result<Option<Class<'_>>> {
        let mut enemies = IdMap::<BTreeSet<_>>::default();
        let mut count = 0;
        rows.seek(&[name, 0, 0]).await?;
        while let Some(found) = rows.fill().await? {
            let mine = found.partition_point(|[class, ..]| *class == name);
            for [_, term, other] in &found[..mine] {
                enemies.entry(*term).or_default().insert([*term, *other]);
            }
            let ended = mine < found.len();
            rows.consume(mine);
            count += mine;
            if count > self.limit {
                return Ok(None);
            }
            if ended {
                break;
            }
        }
        Ok(Some(Class {
            forest: Forest::new(self.ranks, self.limit),
            enemies,
            values: Values::new(self.lexicon),
        }))
    }
}
impl Class<'_> {
    /// Make the terms of an edge equal. `Ok(false)` if there is no room for them.
    async fn follow(
        &mut self,
        [a, b, ..]: &EdgeRow,
        ranks: &Ranks,
    ) -> io::Result<Result<bool, Reason>> {
        let roots = [self.forest.find(*a), self.forest.find(*b)];
        if roots[0] == roots[1] {
            return Ok(Ok(true));
        }
        if let Some(terms) = self.stated(roots) {
            return Ok(Err(Reason::Stated(terms)));
        }
        if roots.iter().all(|root| Ranks::is_literal(*root))
            && !self.values.agree(roots[0], roots[1]).await?
        {
            return Ok(Err(Reason::Values(roots)));
        }
        let [root, other] = ranks.first(roots[0], roots[1]);
        if ranks.is_lost(other, root) {
            return Ok(Err(Reason::Fixed(roots)));
        }
        if let Some(moved) = self.enemies.remove(&other) {
            let known = self.enemies.entry(root).or_default();
            let (mut more, mut fewer) = (std::mem::take(known), moved);
            if more.len() < fewer.len() {
                std::mem::swap(&mut more, &mut fewer);
            }
            more.extend(fewer);
            *known = more;
        }
        Ok(Ok(self.forest.join(*a, *b)))
    }
    /// The first two terms of two classes that are stated to be different.
    fn stated(&mut self, [a, b]: [u64; 2]) -> Option<[u64; 2]> {
        let count = |class| self.enemies.get(class).map_or(0, BTreeSet::len);
        let turned = count(&b) < count(&a);
        let (own, other) = if turned { (b, a) } else { (a, b) };
        let pairs = self.enemies.get(&own)?;
        let forest = &mut self.forest;
        let mut found = pairs
            .iter()
            .filter(|[_, enemy]| forest.find(*enemy) == other);
        let [mine, enemy] = *found.next()?;
        Some(if turned { [enemy, mine] } else { [mine, enemy] })
    }
    fn renames(&mut self) -> Vec<[u64; 2]> {
        // bounded: `limit` terms.
        self.forest.renames().collect()
    }
}
