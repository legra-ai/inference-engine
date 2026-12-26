//! The nodes that property paths lead to.
//!
//! A path is followed from many nodes together. Each step is one join of sorted pairs, of the
//! node that was reached and the one where it started.
use super::{joined::Joined, output::Output};
use crate::engine::{
    id::Id,
    store::{Env, key::Order, run::Run, tiers::Tiers},
};
use iri_rfc3987::Iri;
use shacl_structural_model::ShaclPath;
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{io, pin::Pin, sync::Arc};

/// Two nodes: the one that was reached and the one where it started, or the other way round.
pub(super) type Pair = [u64; 2];
type Pairs = ColumnRun<Pair, 2, Env>;
pub(super) type PairSession = ColumnSession<Pair, 2, Env>;

/// What the values of a shape are.
#[derive(Debug)]
pub(super) enum Path {
    /// The focus node itself.
    Itself,
    /// Values of a property that no statement has.
    Nothing,
    Property(Step),
    Route(Route),
}
/// From the subjects of a property to the objects, or back.
#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    property: Id,
    inverse: bool,
}
/// A path whose inverse parts are single steps.
#[derive(Debug)]
pub(super) enum Route {
    /// `None` for a property that no statement has.
    Step(Option<Step>),
    // bounded: by the statements of the shapes graph, as is the other one.
    Sequence(Vec<Route>),
    Alternative(Vec<Route>),
    Repeated {
        route: Box<Route>,
        /// Whether it has to be followed once at least.
        once: bool,
    },
    Optional(Box<Route>),
}
impl From<Route> for Path {
    fn from(route: Route) -> Self {
        match route {
            Route::Step(None) => Self::Nothing,
            Route::Step(Some(step)) => Self::Property(step),
            route => Self::Route(route),
        }
    }
}
impl Step {
    pub const fn property(self) -> Id {
        self.property
    }
    pub const fn order(self) -> Order {
        if self.inverse { Order::Pos } else { Order::Pso }
    }
    /// Inferred tuples can have a literal as subject, and facts of RDF cannot.
    fn can_start_at(self, node: u64) -> bool {
        self.inverse || !Id::from_number(node).class().is_literal()
    }
    async fn open(self, env: &Arc<Env>, runs: &[Arc<Run>]) -> io::Result<Joined> {
        Joined::open(env, runs, self.order(), self.property.number()).await
    }
}
impl Route {
    pub fn new(path: &ShaclPath, inverse: bool, id: &dyn Fn(&Iri<String>) -> Option<Id>) -> Self {
        let inner = |path: &ShaclPath| Box::new(Self::new(path, inverse, id));
        let all = |paths: &[ShaclPath]| {
            let paths = paths.iter();
            paths.map(|path| Self::new(path, inverse, id)).collect()
        };
        match path {
            ShaclPath::Predicate(iri) => {
                Self::Step(id(iri).map(|property| Step { property, inverse }))
            }
            ShaclPath::Sequence(paths) => {
                let mut parts: Vec<_> = all(paths);
                if inverse {
                    parts.reverse();
                }
                Self::Sequence(parts)
            }
            ShaclPath::Alternative(paths) => Self::Alternative(all(paths)),
            ShaclPath::Inverse(path) => Self::new(path, !inverse, id),
            ShaclPath::ZeroOrMore(path) => Self::Repeated {
                route: inner(path),
                once: false,
            },
            ShaclPath::OneOrMore(path) => Self::Repeated {
                route: inner(path),
                once: true,
            },
            ShaclPath::ZeroOrOne(path) => Self::Optional(inner(path)),
        }
    }
}

/// Follows paths through the statements of a graph.
#[derive(Clone, Copy)]
struct Walk<'a> {
    env: &'a Arc<Env>,
    runs: &'a [Arc<Run>],
}
impl<'a> Walk<'a> {
    /// The nodes that a route leads to from others, each with where it started.
    // The calls are nested as deep as the path, which has a limit.
    fn follow<'f>(
        self,
        route: &'f Route,
        from: Pairs,
    ) -> Pin<Box<dyn Future<Output = io::Result<Pairs>> + Send + 'f>>
    where
        'a: 'f,
    {
        Box::pin(async move {
            match route {
                Route::Step(None) => Ok(self.env.sort_few().finish().await?),
                Route::Step(Some(step)) => self.step(*step, &from).await,
                Route::Sequence(parts) => {
                    let mut reached = from;
                    for part in parts {
                        reached = self.follow(part, reached).await?;
                    }
                    Ok(reached)
                }
                Route::Alternative(parts) => {
                    let mut all: PairSession = self.env.sort_few();
                    for part in parts {
                        all.push_run(self.follow(part, from.clone()).await?);
                    }
                    Ok(all.finish().await?)
                }
                Route::Optional(route) => {
                    let mut all: PairSession = self.env.sort_few();
                    all.push_run(from.clone());
                    all.push_run(self.follow(route, from).await?);
                    Ok(all.finish().await?)
                }
                Route::Repeated { route, once } => self.repeat(route, *once, from).await,
            }
        })
    }
    async fn repeat(self, route: &Route, once: bool, from: Pairs) -> io::Result<Pairs> {
        let mut latest = if once {
            self.follow(route, from).await?
        } else {
            from
        };
        let mut known = Tiers::default();
        while !latest.is_empty() {
            known.push(self.env, latest.clone()).await?;
            let mut next: PairSession = self.env.sort_few();
            for run in known.runs() {
                next = next.without(run.clone());
            }
            next.push_run(self.follow(route, latest).await?);
            latest = next.finish().await?;
        }
        match known.single(self.env).await? {
            Some(all) => Ok(all.clone()),
            None => Ok(self.env.sort_few().finish().await?),
        }
    }
    async fn step(self, step: Step, from: &Pairs) -> io::Result<Pairs> {
        let mut joined = step.open(self.env, self.runs).await?;
        let mut reached: PairSession = self.env.sort_few();
        // bounded: one block of rows each, and `Output::TOGETHER`.
        let (mut values, mut waiting) = (Vec::new(), Vec::new());
        let mut last = None;
        let mut rows = from.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let at = rows[0][0];
                if !step.can_start_at(at) {
                    continue;
                }
                // The rows of a node can go on in the next block.
                if last.replace(at) == Some(at) {
                    joined.restart();
                }
                joined.find(at);
                while joined.next(&mut values).await? {
                    for value in &values {
                        waiting.extend(rows.iter().map(|[_, start]| [*value, *start]));
                        if waiting.len() >= Output::TOGETHER {
                            reached.extend(&waiting).await?;
                            waiting.clear();
                        }
                    }
                }
            }
        }
        reached.extend(&waiting).await?;
        Ok(reached.finish().await?)
    }
}

/// Reads the values of a path for one focus node after the other, in their order.
pub(super) enum Values {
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
