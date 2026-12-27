use super::{
    super::{Env, run::Run},
    joined::Joined,
    route::{Path, Step},
    walk::{Pair, PairSession, Pairs, Walk},
};
use sort_governor::ColumnCursor;
use std::{io, sync::Arc};

/// Reads the values of a path for one focus node after the other, in their order.
pub(in crate::engine::store) enum Values {
    Itself(Option<u64>),
    Nothing,
    Property {
        step: Step,
        joined: Joined,
        /// Whether the node can have values.
        is_open: bool,
    },
    Pairs {
        /// The focus nodes and the values.
        rows: ColumnCursor<Pair, 2, Env>,
        focus: u64,
    },
}
impl Values {
    /// `nodes` has each focus node twice.
    pub async fn open(
        env: &Arc<Env>,
        runs: &[Arc<Run>],
        path: &Path,
        nodes: Option<&Pairs>,
    ) -> io::Result<Self> {
        Ok(match (path, nodes) {
            (Path::Itself, _) => Self::Itself(None),
            (Path::Property(step), _) => Self::Property {
                step: *step,
                joined: step.open(env, runs).await?,
                is_open: false,
            },
            (Path::Route(route), Some(nodes)) => {
                let reached = Walk { env, runs }.follow(route, nodes.clone()).await?;
                let mut turned: PairSession = env.sort_few();
                let mut rows = reached.cursor();
                while let Some(rows) = rows.next().await? {
                    // bounded: one block of rows.
                    let pairs: Vec<_> =
                        rows.iter().map(|[value, focus]| [*focus, *value]).collect();
                    turned.extend(&pairs).await?;
                }
                Self::Pairs {
                    rows: turned.finish().await?.cursor(),
                    focus: 0,
                }
            }
            (Path::Nothing | Path::Route(_), _) => Self::Nothing,
        })
    }
    /// Those of some pairs of a focus node and a value.
    pub fn pairs(pairs: &Pairs) -> Self {
        Self::Pairs {
            rows: pairs.cursor(),
            focus: 0,
        }
    }
    pub fn find(&mut self, node: u64) {
        match self {
            Self::Itself(next) => *next = Some(node),
            Self::Nothing => {}
            Self::Property {
                step,
                joined,
                is_open,
            } => {
                *is_open = step.can_start_at(node);
                joined.find(node);
            }
            Self::Pairs { focus, .. } => *focus = node,
        }
    }
    /// Replace `found` with some values. `false` at the end.
    pub async fn next(&mut self, found: &mut Vec<u64>) -> io::Result<bool> {
        found.clear();
        match self {
            Self::Itself(next) => found.extend(next.take()),
            Self::Nothing | Self::Property { is_open: false, .. } => {}
            Self::Property { joined, .. } => return joined.next(found).await,
            Self::Pairs { rows, focus } => {
                let same = rows.seek(&[*focus, 0]).await?.unwrap_or_default();
                let count = same.partition_point(|[node, _]| node <= focus);
                found.extend(same[..count].iter().map(|[_, value]| *value));
                if count > 0 {
                    rows.consume(count);
                }
            }
        }
        Ok(!found.is_empty())
    }
}
