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
    values::{SAME_VALUE, Values},
    violations::{ClassEdgeRow, ClassRow, Violations},
};
use crate::{
    engine::id::Id,
    reasoning::{EqualityConflict, EqualityConflictReason},
};
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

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
/// The conflict that a row stands for. That two literals have one value is stated as the
/// equality that follows from it.
pub(super) fn conflict(
    [a, b, p, o, s, code, x, y]: ConflictRow,
    same_as: Id,
) -> EqualityConflict<Id> {
    let terms = [x, y].map(Id::from_number);
    let predicate = if p == SAME_VALUE { same_as.number() } else { p };
    EqualityConflict {
        terms: [a, b].map(Id::from_number),
        statement: [s, predicate, o].map(Id::from_number),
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
/// different terms equal is left out, and reported. Those between literals with one value
/// come first, so that a fact is left out rather than a value.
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
    /// For each representative the lists of different terms with one of its members, and
    /// that member. There is never a second one.
    // bounded: `limit` lists, checked while they are read.
    listed: IdMap<BTreeMap<u64, u64>>,
    values: Values,
}
impl Repair<'_> {
    pub async fn run(
        &self,
        edges: &ColumnRun<ClassEdgeRow, 6, Env>,
        violations: &Violations,
    ) -> io::Result<Repaired> {
        let mut renames: ColumnSession<[u64; 2], 2, Env> = self.env.sort();
        let mut conflicts: ColumnSession<ConflictRow, 8, Env> = self.env.sort_few();
        let mut refused: KeySession = self.env.sort_few();
        let mut enemies = violations.enemies.cursor();
        let mut listed = violations.listed.cursor();
        let mut rows = edges.cursor();
        while let Some(found) = rows.fill().await? {
            let [name, first @ ..] = found[0];
            let class = self.class(name, &mut enemies, &mut listed).await?;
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
        for of_values in [true, false] {
            rows.restart([name, 0, 0, 0, 0, 0]..);
            while let Some(found) = rows.fill().await? {
                let mine = found.partition_point(|[class, ..]| *class == name);
                for [_, edge @ ..] in &found[..mine] {
                    if (edge[2] == SAME_VALUE) != of_values {
                        continue;
                    }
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
        enemies: &mut ColumnCursor<ClassRow, 3, Env>,
        listed: &mut ColumnCursor<ClassRow, 3, Env>,
    ) -> io::Result<Option<Class<'_>>> {
        let mut class = Class {
            forest: Forest::new(self.ranks, self.limit),
            enemies: IdMap::default(),
            listed: IdMap::default(),
            values: Values::new(self.lexicon),
        };
        let stated = Self::about(name, enemies, self.limit, |term, other| {
            let pairs = class.enemies.entry(term).or_default();
            pairs.insert([term, other]);
        });
        let Some(left) = stated.await? else {
            return Ok(None);
        };
        let listed = Self::about(name, listed, left, |list, term| {
            class.listed.entry(term).or_default().insert(list, term);
        });
        Ok(listed.await?.map(|_| class))
    }
    /// Read the rows of a class. The answer is how many more there is room for, or `None`
    /// if there were too many.
    async fn about(
        name: u64,
        rows: &mut ColumnCursor<ClassRow, 3, Env>,
        limit: usize,
        mut add: impl FnMut(u64, u64),
    ) -> io::Result<Option<usize>> {
        let mut left = limit;
        rows.seek(&[name, 0, 0]).await?;
        while let Some(found) = rows.fill().await? {
            let mine = found.partition_point(|[class, ..]| *class == name);
            let Some(fewer) = left.checked_sub(mine) else {
                return Ok(None);
            };
            left = fewer;
            for [_, first, second] in &found[..mine] {
                add(*first, *second);
            }
            let ended = mine < found.len();
            rows.consume(mine);
            if ended {
                break;
            }
        }
        Ok(Some(left))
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
        if let Some(terms) = self.stated(roots).or_else(|| self.in_one_list(roots)) {
            return Ok(Err(Reason::Stated(terms)));
        }
        if roots.iter().all(|root| ranks.is_literal(*root))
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
        if let Some(moved) = self.listed.remove(&other) {
            let known = self.listed.entry(root).or_default();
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
    /// The members of two classes in the first list of different terms that has one of each.
    fn in_one_list(&self, [a, b]: [u64; 2]) -> Option<[u64; 2]> {
        let (own, other) = (self.listed.get(&a)?, self.listed.get(&b)?);
        let turned = other.len() < own.len();
        let (fewer, more) = if turned { (other, own) } else { (own, other) };
        let mut shared = fewer.iter();
        let [mine, enemy] = shared.find_map(|(list, term)| Some([*term, *more.get(list)?]))?;
        Some(if turned { [enemy, mine] } else { [mine, enemy] })
    }
    fn renames(&mut self) -> Vec<[u64; 2]> {
        // bounded: `limit` terms.
        self.forest.renames().collect()
    }
}
