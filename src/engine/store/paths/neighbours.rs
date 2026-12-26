use super::{
    super::{Env, key::Order, run::Run},
    joined::Joined,
    lookup::Lookup,
    route::Step,
};
use crate::engine::id::Id;
use std::{io, sync::Arc};

/// Finds what one statement leads to from one node after the other, in their order.
pub(super) enum Neighbours<'p> {
    Property {
        step: Step,
        joined: Joined,
    },
    /// By any property that is not among these.
    Others {
        properties: &'p [Id],
        inverse: bool,
        lookup: Lookup,
        // bounded: one block of rows.
        found: Vec<[Id; 3]>,
    },
}
impl<'p> Neighbours<'p> {
    pub async fn through(step: Step, env: &Arc<Env>, runs: &[Arc<Run>]) -> io::Result<Self> {
        Ok(Self::Property {
            step,
            joined: step.open(env, runs).await?,
        })
    }
    pub async fn others(
        properties: &'p [Id],
        inverse: bool,
        env: &Arc<Env>,
        runs: &[Arc<Run>],
    ) -> io::Result<Self> {
        let order = if inverse { Order::Osp } else { Order::Spo };
        Ok(Self::Others {
            properties,
            inverse,
            lookup: Lookup::open(env, runs, order, None).await?,
            found: Vec::new(),
        })
    }
    /// `false` if the node leads nowhere. `is_same` if it is the last one again.
    pub fn find(&mut self, node: u64, is_same: bool) -> bool {
        match self {
            Self::Property { step, joined } => {
                if !step.can_start_at(node) {
                    return false;
                }
                if is_same {
                    joined.restart();
                }
                joined.find(node);
            }
            Self::Others { lookup, .. } if is_same => lookup.find_again(&[node]),
            Self::Others { lookup, .. } => lookup.find(&[node]),
        }
        true
    }
    /// Replace `values` with some of the nodes. `false` at the end.
    pub async fn next(&mut self, values: &mut Vec<u64>) -> io::Result<bool> {
        match self {
            Self::Property { joined, .. } => joined.next(values).await,
            Self::Others {
                properties,
                inverse,
                lookup,
                found,
            } => {
                values.clear();
                let field = if *inverse { 0 } else { 2 };
                while values.is_empty() {
                    if !lookup.next(found).await? {
                        return Ok(false);
                    }
                    let others = found.iter().filter(|row| !properties.contains(&row[1]));
                    values.extend(others.map(|row| row[field].number()));
                }
                Ok(true)
            }
        }
    }
}
