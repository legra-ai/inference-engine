//! The one term of each class that a linked or compact output shows.
use super::{
    super::{Env, service::Handle},
    Classes, Pairs,
    choice::Choice,
};
use crate::engine::id::Id;
use sort_governor::ColumnCursor;
use std::io;

/// The terms to write for each representative that stands for several.
pub(super) struct Shown {
    pub members: Pairs,
    /// The term that is written of a class, and each other one.
    pub links: Pairs,
    /// Each literal of which the output shows only one spelling, and that one.
    pub spellings: Pairs,
    /// Each term of a class with a name, and the name. It is empty without `spellings`,
    /// and if the output shows the input as it is.
    pub renamed: Pairs,
}
impl Shown {
    /// The term that is written of the class with this representative, if it has one.
    pub async fn name(&self, class: u64) -> io::Result<u64> {
        let mut rows = self.members.range([class, 0]..=[class, u64::MAX]);
        Ok(rows.fill().await?.map_or(class, |rows| rows[0][1]))
    }
    /// Every member.
    pub async fn all(handle: &Handle, classes: &Classes) -> io::Result<Self> {
        let env = &handle.0.env;
        Ok(Self {
            members: classes
                .members_without(env, &classes.asked().absent())
                .await?,
            links: env.sort_few().finish().await?,
            spellings: env.sort_few().finish().await?,
            renamed: env.sort_few().finish().await?,
        })
    }
    /// One name for each class. A class of only literals and triple terms has none, since
    /// these cannot be a subject. It keeps its triple terms and one of its literals.
    ///
    /// A class with a name has a link to each other member. If the output shows the input as
    /// it is, one of the literals is enough. A compact output has the others only there.
    pub async fn names(handle: &Handle, classes: &Classes, compact: bool) -> io::Result<Self> {
        let env = &handle.0.env;
        let absent = classes.asked().absent();
        let all = classes.members(env).await?;
        let of_graph = classes.members_without(env, &absent).await?;
        let best = Choice::best(handle, &of_graph).await?;
        let linked = match compact {
            true => env.sort_few().finish().await?,
            false => Self::linked(handle, &of_graph, &best).await?,
        };
        let (mut members, mut links) = (env.sort(), env.sort());
        let (mut spellings, mut renamed) = (env.sort(), env.sort());
        let (mut best, mut linked) = (best.cursor(), linked.cursor());
        let mut rows = all.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: two for each row of one block.
            let (mut kept, mut others, mut spelled) = (Vec::new(), Vec::new(), Vec::new());
            for [class, term] in rows {
                let is_absent = absent.contains(term);
                let Some(name) = Self::of(&mut best, *class).await? else {
                    kept.push([*class, *term]);
                    continue;
                };
                let is_named = !Self::is_literal(name);
                let written = match Self::is_literal(*term) {
                    true if !is_named => Some(name),
                    true => Self::of(&mut linked, *class).await?,
                    false => None,
                };
                let written = written.unwrap_or(*term);
                if written != *term {
                    spelled.extend([[*term, written], [written; 2]]);
                } else if is_absent {
                    // Neither it nor a link to it is written.
                } else if name == *term || !is_named {
                    kept.push([*class, *term]);
                } else {
                    others.push([name, *term]);
                }
            }
            members.extend(&kept).await?;
            links.extend(&others).await?;
            spellings.extend(&spelled).await?;
        }
        let spellings = spellings.finish().await?;
        if compact && !spellings.is_empty() {
            best.restart(..);
            let mut rows = all.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let mut named = Vec::new();
                for [class, term] in rows {
                    let name = Self::of(&mut best, *class).await?;
                    let name = name.filter(|name| !Self::is_literal(*name));
                    named.extend(name.map(|name| [*term, name]));
                }
                renamed.extend(&named).await?;
            }
        }
        Ok(Self {
            members: members.finish().await?,
            links: links.finish().await?,
            spellings,
            renamed: renamed.finish().await?,
        })
    }
    /// The literal to link to in each class that has a name as well.
    async fn linked(handle: &Handle, all: &Pairs, best: &Pairs) -> io::Result<Pairs> {
        let mut literals = handle.0.env.sort_few();
        let mut best = best.cursor();
        let mut rows = all.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut found = Vec::new();
            for [class, term] in rows {
                if Self::is_literal(*term)
                    && let Some(name) = Self::of(&mut best, *class).await?
                    && !Self::is_literal(name)
                {
                    found.push([*class, *term]);
                }
            }
            literals.extend(&found).await?;
        }
        Choice::best(handle, &literals.finish().await?).await
    }
    fn is_literal(term: u64) -> bool {
        Id::from_number(term).class().is_literal()
    }
    /// The term with a class that is not smaller than the last one.
    async fn of(rows: &mut ColumnCursor<[u64; 2], 2, Env>, class: u64) -> io::Result<Option<u64>> {
        let found = rows.seek(&[class, 0]).await?;
        Ok(found.and_then(|rows| (rows[0][0] == class).then_some(rows[0][1])))
    }
}
