//! The constraints about the lists that values are.
use super::{
    Check, Output,
    output::{Applied, Asked, Found, Rows},
    pass::{Pass, Range},
    paths::{Joined, PairSession},
    plan::ListTest,
    shape_use::ShapeUse,
};
use crate::engine::{
    id::Id,
    store::{key::Order, tasks::Tasks},
};
use std::{io, sync::Arc};

/// What the statements of a list are called.
#[derive(Clone, Copy, Debug)]
pub(super) struct ListTerms {
    pub first: Id,
    pub rest: Id,
    pub nil: Id,
}
/// A list that was read to its end.
struct List {
    length: u64,
    members: Members,
}
/// The members of a list, each once.
enum Members {
    // bounded: `Lists::FEW`.
    Few(Vec<u64>),
    /// Each member is there as both fields.
    Many(Rows<2>),
}
impl Members {
    fn count(&self) -> u64 {
        match self {
            Self::Few(members) => members.len() as u64,
            Self::Many(rows) => rows.rows(),
        }
    }
}
/// Reads lists cell by cell.
struct Lists<'p> {
    pass: &'p Pass,
    terms: ListTerms,
    first: Joined,
    rest: Joined,
    last: u64,
    /// Whether `rdf:nil` has a member or a rest, so that no list is well-formed.
    is_nil_wrong: bool,
    // bounded: one block of rows.
    read: Vec<u64>,
}
impl<'p> Lists<'p> {
    /// Members that are kept in memory.
    const FEW: usize = 1024;

    async fn open(pass: &'p Pass, terms: ListTerms) -> io::Result<Self> {
        let open =
            |property: Id| Joined::open(&pass.env, &pass.runs, Order::Pso, property.number());
        let mut lists = Self {
            pass,
            terms,
            first: open(terms.first).await?,
            rest: open(terms.rest).await?,
            last: 0,
            is_nil_wrong: false,
            read: Vec::new(),
        };
        lists.turn_to(terms.nil.number());
        lists.is_nil_wrong =
            lists.first.next(&mut lists.read).await? || lists.rest.next(&mut lists.read).await?;
        Ok(lists)
    }
    fn turn_to(&mut self, cell: u64) {
        for joined in [&mut self.first, &mut self.rest] {
            // The cells of a list are in any order.
            if cell <= self.last {
                joined.restart();
            }
            joined.find(cell);
        }
        self.last = cell;
    }
    /// The only value of a cell. `None` if it has none or several.
    async fn only(joined: &mut Joined, read: &mut Vec<u64>) -> io::Result<Option<u64>> {
        let mut only = None;
        while joined.next(read).await? {
            for value in &*read {
                if only.replace(*value).is_some_and(|known| known != *value) {
                    return Ok(None);
                }
            }
        }
        Ok(only)
    }
    /// The list that starts with a cell. `None` if there is no complete one.
    async fn read(&mut self, head: u64) -> io::Result<Option<List>> {
        let nil = self.terms.nil.number();
        let mut cell = head;
        // By Brent's method a list that comes back to a cell reaches this one again.
        let (mut mark, mut next_mark) = (head, 1);
        let mut length = 0;
        // bounded: `FEW`.
        let mut few = Vec::new();
        let mut many: Option<PairSession> = None;
        while cell != nil {
            if Id::from_number(cell).class().is_literal() {
                return Ok(None);
            }
            self.turn_to(cell);
            let member = Self::only(&mut self.first, &mut self.read).await?;
            let rest = Self::only(&mut self.rest, &mut self.read).await?;
            let (Some(member), Some(rest)) = (member, rest) else {
                return Ok(None);
            };
            few.push(member);
            if few.len() == Self::FEW {
                Self::sort(&mut few);
                // Many equal members take no room.
                if few.len() > Self::FEW / 2 {
                    let session = many.get_or_insert_with(|| self.pass.env.sort_few());
                    Self::keep(session, &mut few).await?;
                }
            }
            length += 1;
            if rest == mark {
                return Ok(None);
            }
            if length == next_mark {
                (mark, next_mark) = (rest, 2 * next_mark);
            }
            cell = rest;
        }
        if self.is_nil_wrong {
            return Ok(None);
        }
        let members = if let Some(mut session) = many {
            Self::keep(&mut session, &mut few).await?;
            Members::Many(session.finish().await?)
        } else {
            Self::sort(&mut few);
            Members::Few(few)
        };
        Ok(Some(List { length, members }))
    }
    fn sort(members: &mut Vec<u64>) {
        members.sort_unstable();
        members.dedup();
    }
    async fn keep(session: &mut PairSession, members: &mut Vec<u64>) -> io::Result<()> {
        // bounded: `FEW`.
        let pairs: Vec<_> = members.drain(..).map(|member| [member; 2]).collect();
        Ok(session.extend(&pairs).await?)
    }
}
impl Pass {
    /// Read the lists that the shapes of one layer ask for. Their members can be focus nodes of
    /// later layers.
    pub async fn read_lists(self: &Arc<Self>) -> io::Result<()> {
        let Some(terms) = self.plan.lists else {
            return Ok(());
        };
        let values = Output::take(&self.output.lists).await?;
        let parts = Self::parts(&values, 1).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone().read_some_lists(terms, values.clone(), range)
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn read_some_lists(
        self: Arc<Self>,
        terms: ListTerms,
        values: Rows<5>,
        range: Range<5>,
    ) -> io::Result<()> {
        let mut found = self.found();
        let mut lists = Lists::open(&self, terms).await?;
        let mut rows = values.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let list = lists.read(rows[0][0]).await?;
                for [value, shape, place, focus, times] in rows {
                    let asked = Asked {
                        shape: ShapeUse::from_number(*shape),
                        place: *place,
                        node: Applied {
                            focus: *focus,
                            times: *times,
                        },
                    };
                    self.test_list(asked, *value, list.as_ref(), &mut found)
                        .await?;
                    found.hand_over(&self.output).await?;
                }
            }
        }
        found.finish(&self.output).await
    }
    async fn test_list(
        &self,
        asked: Asked,
        value: u64,
        list: Option<&List>,
        found: &mut Found<'_>,
    ) -> io::Result<()> {
        let Check::List(test) = &self.plan.shape(asked.shape).checks[asked.place as usize] else {
            return Ok(());
        };
        let holds = match (list, test) {
            (None, _) => false,
            (Some(list), ListTest::AtLeast(least)) => least.is_reached_by(list.length),
            (Some(list), ListTest::AtMost(most)) => !most.is_exceeded_by(list.length),
            (Some(list), ListTest::Unique(is_on)) => !is_on || list.members.count() == list.length,
            // Every node conforms to a deactivated shape.
            (Some(_), ListTest::Members(None)) => true,
            (Some(list), ListTest::Members(Some(shape))) => {
                match &list.members {
                    Members::Few(members) => {
                        for member in members {
                            found.ask(*shape, asked, value, *member);
                        }
                    }
                    Members::Many(rows) => {
                        let mut rows = rows.cursor();
                        while let Some(rows) = rows.next().await? {
                            for [member, _] in rows {
                                found.ask(*shape, asked, value, *member);
                            }
                            found.hand_over(&self.output).await?;
                        }
                    }
                }
                true
            }
        };
        if !holds {
            found.violated(asked, value);
        }
        Ok(())
    }
}
