//! Compares the members of lists that exclude each other, for all lists together.
//!
//! What each member of a list stands for is sorted by the list, by what it is about, and
//! by the place in the list. What two members have in common is then side by side, so no
//! pairs of members are made ([`shared`]). It takes as many rows as there are facts about
//! the members of a list, for each list.
mod gather;
mod shared;
use super::{Env, relation::View};
use crate::{
    engine::id::Id,
    reasoning::{OwlPairRule, PairLists, PairRound, TripleSource},
};
use gather::Gather;
pub(crate) use shared::Shared;
use sort_governor::ColumnRun;
use std::{io, sync::Arc};

use super::graph::{AsView, Graph};

/// What is about a member of a list: the rule, the first cell of the list, what the row is
/// about in two columns, the place in the list, and the member.
///
/// For equal terms the second of the two tells the rows of the members themselves, with 0,
/// from those of what is equal to one, with 1.
type Row = [u64; 6];
type Rows = ColumnRun<Row, 6, Env>;
/// A rule, the first cell of a list, and something that has the list.
type Axioms = ColumnRun<[u64; 3], 3, Env>;
/// A rule, a member of a list, the first cell and the place in the list.
type Listed = ColumnRun<[u64; 4], 4, Env>;

/// The lists of a graph.
struct Lists {
    axioms: Axioms,
    listed: Listed,
}
impl Lists {
    async fn read<P>(graph: &Graph, round: &PairRound<'_, P>) -> io::Result<Self>
    where
        P: TripleSource<Term = Id, Error = io::Error>,
    {
        let handle = &graph.handle;
        let env = &handle.0.env;
        let mut axioms = env.sort_few();
        let mut listed = env.sort();
        let mut lists = PairLists::new(round.view, round.names, round.rules);
        while let Some(list) = lists.next().await? {
            let [_, has_list] = list.axioms;
            let mut members = match list.members {
                Ok(members) => members,
                Err(reason) => {
                    handle.leave_out_list(graph.name, has_list, reason).await?;
                    continue;
                }
            };
            // Two members are needed to exclude each other.
            if members.length() < 2 {
                continue;
            }
            let [node, _, head] = has_list.map(Id::number);
            let rule = list.rule as u64;
            axioms.extend(&[[rule, head, node]]).await?;
            let mut place = 0;
            while let Some(member) = lists.member(&mut members).await? {
                place += 1;
                listed
                    .extend(&[[rule, member.number(), head, place]])
                    .await?;
            }
        }
        Ok(Self {
            axioms: axioms.finish().await?,
            listed: listed.finish().await?,
        })
    }
}
/// The rule that a column stands for.
fn rule(number: u64) -> OwlPairRule {
    let known = OwlPairRule::ALL.into_iter();
    let mut found = known.filter(|rule| *rule as u64 == number);
    found
        .next()
        .unwrap_or_else(|| unreachable!("only rules are stored"))
}

impl Graph {
    /// Look for what the members of lists have in common.
    pub async fn compare_members<P>(&self, round: &PairRound<'_, P>) -> io::Result<Shared>
    where
        P: AsView + TripleSource<Term = Id, Error = io::Error>,
    {
        let lists = Lists::read(self, round).await?;
        let gather = Gather {
            env: self.env(),
            view: round.view.as_view(),
            names: *round.names,
            hidden: round.hidden.clone(),
        };
        let (rows, matches) = gather.rows(&lists.listed).await?;
        Ok(Shared::new(*round.names, &rows, &lists.axioms, matches))
    }
}
