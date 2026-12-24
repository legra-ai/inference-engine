//! Classes of terms that cannot all be equal.
use super::{
    super::{Env, key::KeyRange, lexicon::Lexicon, relation::View},
    Edges, Pairs, Ranks,
    candidates::Candidates,
    exclusive::Exclusive,
    renames::Lookup,
    values::Values,
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, sync::Arc};

/// The representative of a class, and why one of its terms is different from another one.
/// These are the two terms, in both directions, or a list of different terms and the term.
pub(super) type ClassRow = [u64; 3];
/// An edge after the representative of its class.
pub(super) type ClassEdgeRow = [u64; 6];
pub(super) type Set = ColumnRun<[u64; 1], 1, Env>;

/// What contradicts the classes of one step.
pub(super) struct Violations {
    /// The representatives of the classes with a contradiction.
    pub classes: Set,
    pub enemies: ColumnRun<ClassRow, 3, Env>,
    /// Terms that are in one list of different terms with another one of their class.
    pub listed: ColumnRun<ClassRow, 3, Env>,
}
pub(super) struct Check<'a> {
    pub env: &'a Arc<Env>,
    pub ranks: &'a Ranks,
    pub lexicon: &'a Lexicon,
    pub different_from: u64,
    pub view: &'a View,
    pub facts: &'a Candidates,
    pub renames: &'a Pairs,
}
impl Check<'_> {
    pub async fn run(&self) -> io::Result<Violations> {
        let enemies = self.enemies().await?;
        let mut classes: ColumnSession<[u64; 1], 1, Env> = self.env.sort();
        let exclusive = Exclusive {
            facts: self.facts,
            renames: self.renames,
        };
        let listed = exclusive.members().await?;
        for rows in [&enemies, &listed] {
            let mut rows = rows.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let rows: Vec<_> = rows.iter().map(|[class, ..]| [*class]).collect();
                classes.extend(&rows).await?;
            }
        }
        self.fixed_meanings(&mut classes).await?;
        self.different_values(&mut classes).await?;
        Ok(Violations {
            classes: classes.finish().await?,
            enemies,
            listed,
        })
    }
    /// The classes with two terms of which RDF fixes the meaning, or one and a literal.
    async fn fixed_meanings(
        &self,
        classes: &mut ColumnSession<[u64; 1], 1, Env>,
    ) -> io::Result<()> {
        let mut rows = self.renames.cursor();
        while let Some(rows) = rows.next().await? {
            let lost = rows.iter();
            let lost = lost.filter(|[term, name]| self.ranks.is_lost(*term, *name));
            // bounded: one block of rows.
            let rows: Vec<_> = lost.map(|[_, name]| [*name]).collect();
            classes.extend(&rows).await?;
        }
        Ok(())
    }
    /// The classes with literals that are not known to have one value.
    async fn different_values(
        &self,
        classes: &mut ColumnSession<[u64; 1], 1, Env>,
    ) -> io::Result<()> {
        let mut literals: ColumnSession<[u64; 2], 2, Env> = self.env.sort_few();
        let mut rows = self.renames.cursor();
        while let Some(rows) = rows.next().await? {
            let literal = rows.iter().filter(|[term, _]| self.ranks.is_literal(*term));
            // bounded: one block of rows.
            let rows: Vec<_> = literal.map(|[term, name]| [*name, *term]).collect();
            literals.extend(&rows).await?;
        }
        let literals = literals.finish().await?;
        let mut values = Values::new(self.lexicon);
        let mut rows = literals.cursor();
        while let Some(rows) = rows.next().await? {
            for [name, term] in rows {
                if !values.agree(*name, *term).await? {
                    classes.extend(&[[*name]]).await?;
                }
            }
        }
        Ok(())
    }
    /// The terms of a class that are stated to be different.
    async fn enemies(&self) -> io::Result<ColumnRun<ClassRow, 3, Env>> {
        let mut found: ColumnSession<ClassRow, 3, Env> = self.env.sort_few();
        if self.renames.is_empty() {
            return Ok(found.finish().await?);
        }
        let by_first = self.statements().await?;
        if by_first.is_empty() {
            return Ok(found.finish().await?);
        }
        let mut names = Lookup::new(self.renames);
        let mut by_second: ColumnSession<ClassRow, 3, Env> = self.env.sort();
        let mut rows = by_first.cursor();
        while let Some(rows) = rows.next().await? {
            for [first, second] in rows {
                let name = names.of(*first).await?;
                by_second.extend(&[[*second, name, *first]]).await?;
            }
        }
        let by_second = by_second.finish().await?;
        let mut names = Lookup::new(self.renames);
        let mut rows = by_second.cursor();
        while let Some(rows) = rows.next().await? {
            for [second, class, first] in rows {
                if names.of(*second).await? == *class {
                    let both = [[*class, *first, *second], [*class, *second, *first]];
                    found.extend(&both).await?;
                }
            }
        }
        Ok(found.finish().await?)
    }
    /// All pairs of different terms that are stated to be different.
    async fn statements(&self) -> io::Result<Pairs> {
        let mut statements = self.env.sort();
        let range = KeyRange::prefix(&[self.different_from]);
        for run in self.view.runs() {
            let mut rows = run.keys.range(range);
            while let Some(rows) = rows.next().await? {
                let rows = rows.iter().map(|key| key.fields());
                let rows = rows.filter(|[_, o, s]| o != s).map(|[_, o, s]| [s, o]);
                // bounded: one block of rows.
                statements.extend(&rows.collect::<Vec<_>>()).await?;
            }
        }
        Ok(statements.finish().await?)
    }
}
impl Violations {
    /// Whether a class has a contradiction, for ascending classes.
    async fn has(
        classes: &mut sort_governor::ColumnCursor<[u64; 1], 1, Env>,
        class: u64,
    ) -> io::Result<bool> {
        let next = classes.seek(&[class]).await?;
        Ok(next.is_some_and(|rows| rows[0] == [class]))
    }
    /// The renames of the classes without a contradiction.
    pub async fn sound(&self, env: &Arc<Env>, renames: &Pairs) -> io::Result<Pairs> {
        let mut by_class: ColumnSession<[u64; 2], 2, Env> = env.sort();
        let mut rows = renames.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let rows: Vec<_> = rows.iter().map(|[term, name]| [*name, *term]).collect();
            by_class.extend(&rows).await?;
        }
        let by_class = by_class.finish().await?;
        let mut sound = env.sort();
        let mut classes = self.classes.cursor();
        let mut rows = by_class.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                if !Self::has(&mut classes, rows[0][0]).await? {
                    // bounded: one block of rows.
                    let rows: Vec<_> = rows.iter().map(|[name, term]| [*term, *name]).collect();
                    sound.extend(&rows).await?;
                }
            }
        }
        Ok(sound.finish().await?)
    }
    /// The edges of the classes with a contradiction.
    pub async fn edges(
        &self,
        env: &Arc<Env>,
        renames: &Pairs,
        edges: &Edges,
    ) -> io::Result<ColumnRun<ClassEdgeRow, 6, Env>> {
        let mut by_class: ColumnSession<ClassEdgeRow, 6, Env> = env.sort();
        let mut names = Lookup::new(renames);
        let mut rows = edges.cursor();
        while let Some(rows) = rows.next().await? {
            for [a, b, p, o, s] in rows {
                let class = names.of(*a).await?;
                by_class.extend(&[[class, *a, *b, *p, *o, *s]]).await?;
            }
        }
        let by_class = by_class.finish().await?;
        let mut kept: ColumnSession<ClassEdgeRow, 6, Env> = env.sort();
        let mut classes = self.classes.cursor();
        let mut rows = by_class.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                if Self::has(&mut classes, rows[0][0]).await? {
                    kept.extend(rows).await?;
                }
            }
        }
        Ok(kept.finish().await?)
    }
}
