use super::{
    super::{
        bag::Bag,
        evaluation::Evaluation,
        frame::Frame,
        plan::Node,
        rows::RowSession,
        slot::{Slot, Slots},
    },
    sequence::Position,
};
use crate::{
    engine::{
        id::Id,
        store::{
            Env,
            key::Order,
            paths::{Lookup, PairSession, Pairs, Route, Step, Walk},
        },
    },
    sparql_syntax::Path,
};
use iri_rfc3987::Iri;
use sort_governor::ColumnSession;
use std::{collections::HashMap, io};

type NodeSession = ColumnSession<[u64; 1], 1, Env>;

impl Route {
    /// The route of a path in a query, whose properties all have identifiers.
    fn of(path: &Path, inverse: bool, ids: &HashMap<Iri<String>, Id>) -> Self {
        let inner = |path: &Path| Box::new(Self::of(path, inverse, ids));
        let all = |paths: &[Path]| {
            paths
                .iter()
                .map(|path| Self::of(path, inverse, ids))
                .collect()
        };
        match path {
            Path::Predicate(iri) => {
                Self::Step(ids.get(iri).map(|property| Step::new(*property, inverse)))
            }
            Path::Inverse(path) => Self::of(path, !inverse, ids),
            Path::Sequence(parts) => {
                let mut parts: Vec<_> = all(parts);
                if inverse {
                    parts.reverse();
                }
                Self::Sequence(parts)
            }
            Path::Alternative(parts) => Self::Alternative(all(parts)),
            Path::Repeated(path, repetition) if repetition.has_many() => Self::Repeated {
                route: inner(path),
                once: !repetition.has_zero(),
            },
            Path::Repeated(path, _) => Self::Optional(inner(path)),
            Path::Negated(set) => {
                let others = |properties: &Option<Vec<Iri<String>>>, inverse| {
                    let properties = properties.as_ref()?;
                    let properties = properties.iter().filter_map(|iri| ids.get(iri).copied());
                    Some(Self::Others {
                        properties: properties.collect(),
                        inverse,
                    })
                };
                let both = [
                    others(&set.forwards, inverse),
                    others(&set.backwards, !inverse),
                ];
                Self::Alternative(both.into_iter().flatten().collect())
            }
        }
    }
    /// Whether a term leads to itself that the graph does not have, if the query names it at
    /// these ends. Between two variables "t in nodes(G)" (SPARQL 1.2, 18.5), and there is one
    /// between two steps.
    fn stays(&self, is_named: [bool; 2]) -> bool {
        let [first, last] = is_named;
        match self {
            Self::Step(_) | Self::Others { .. } => false,
            Self::Sequence(parts) => parts.iter().enumerate().all(|(place, part)| {
                let is_last = place + 1 == parts.len();
                part.stays([first && place == 0, last && is_last])
            }),
            Self::Alternative(parts) => parts.iter().any(|part| part.stays(is_named)),
            // It goes from the named end to a variable, whatever the other end is.
            Self::Repeated { route, once: true } => {
                (first || last) && route.stays([first, last && !first])
            }
            Self::Repeated { .. } | Self::Optional(_) => first || last,
        }
    }
    /// Whether a node leads to itself without a statement.
    fn can_stay(&self) -> bool {
        match self {
            Self::Step(_) | Self::Others { .. } => false,
            Self::Sequence(parts) => parts.iter().all(Self::can_stay),
            Self::Alternative(parts) => parts.iter().any(Self::can_stay),
            Self::Repeated { route, once } => !once || route.can_stay(),
            Self::Optional(_) => true,
        }
    }
}
impl Evaluation {
    /// The pairs of nodes that a path has between them, as far as some solutions need them.
    pub(super) async fn walked(
        &self,
        frame: &Frame,
        rows: &Bag,
        ends: [Node; 2],
        path: &Path,
    ) -> io::Result<Bag> {
        let bound = rows.slots();
        let positions = ends.map(|end| self.position(frame, end, &bound));
        // Start where it is known.
        let from = usize::from(positions[0].is_open() && !positions[1].is_open());
        let route = Route::of(path, from == 1, &self.properties);
        let mut starts: NodeSession = self.env.sort_few();
        match positions[from] {
            Position::Value(value) => starts.extend(&[[value]]).await?,
            Position::Open(_) => self.nodes(&mut starts).await?,
            Position::Bound(slot) => {
                let place = rows.place(slot).unwrap_or_default();
                let mut rows = rows.rows.cursor();
                while let Some(block) = rows.next().await? {
                    // bounded: one block of rows.
                    let values: Vec<_> = block.column(place).map(|value| [value]).collect();
                    starts.extend(&values).await?;
                }
            }
        }
        let mut starts = starts.finish().await?;
        // Other terms have no statement to follow.
        let is_named = [from, 1 - from].map(|end| !matches!(ends[end], Node::Slot(_)));
        if route.can_stay() && !route.stays(is_named) && !positions[from].is_open() {
            starts = self.in_graph(&starts).await?;
        }
        let mut from_itself: PairSession = self.env.sort_few();
        let mut nodes = starts.cursor();
        while let Some(nodes) = nodes.next().await? {
            // bounded: one block of rows.
            let pairs: Vec<_> = nodes.iter().map(|[node]| [*node, *node]).collect();
            from_itself.extend(&pairs).await?;
        }
        let walk = Walk {
            env: &self.env,
            runs: &self.runs,
        };
        let pairs = walk.follow(&route, from_itself.finish().await?).await?;
        self.ends(positions, from, &pairs).await
    }
    /// Pairs of the node that was reached and the one where it started, as solutions.
    async fn ends(&self, ends: [Position; 2], from: usize, pairs: &Pairs) -> io::Result<Bag> {
        let slot = |end| match end {
            Position::Value(_) => None,
            Position::Bound(slot) | Position::Open(slot) => Some(slot),
        };
        let slots = ends.map(slot);
        let is_loop = slots[0].is_some() && slots[0] == slots[1];
        let columns: Slots = slots.into_iter().flatten().collect();
        let columns: Vec<Slot> = columns.into_iter().collect();
        let mut session = RowSession::new(&self.env, columns.len());
        let mut pairs = pairs.cursor();
        while let Some(rows) = pairs.next().await? {
            for [reached, start] in rows {
                let nodes = if from == 0 {
                    [*start, *reached]
                } else {
                    [*reached, *start]
                };
                let mut both = ends.iter().zip(nodes);
                let fits = both.all(|(end, node)| match end {
                    Position::Value(value) => *value == node,
                    _ => true,
                });
                if fits && (!is_loop || nodes[0] == nodes[1]) {
                    session.push(columns.iter().map(|column| {
                        let place = usize::from(slots[0] != Some(*column));
                        nodes[place]
                    }));
                }
            }
            session.settle().await?;
        }
        Bag::finish(session, columns).await
    }
    /// Every subject and object of the graph.
    async fn nodes(&self, found: &mut NodeSession) -> io::Result<()> {
        for run in &self.runs {
            let mut rows = run.keys.cursor();
            while let Some(keys) = rows.next().await? {
                let triples = keys.iter().map(|key| key.triple(Order::Pos));
                let triples = triples.filter(Id::are_rdf);
                // bounded: one block of rows.
                let nodes: Vec<_> = triples
                    .flat_map(|[s, _, o]| [[s.number()], [o.number()]])
                    .collect();
                found.extend(&nodes).await?;
            }
        }
        Ok(())
    }
    /// Those of some nodes that are the subject or object of a statement.
    async fn in_graph(
        &self,
        nodes: &sort_governor::ColumnRun<[u64; 1], 1, Env>,
    ) -> io::Result<sort_governor::ColumnRun<[u64; 1], 1, Env>> {
        let mut found: NodeSession = self.env.sort_few();
        for order in [Order::Spo, Order::Osp] {
            let mut lookup = Lookup::open(&self.env, &self.runs, order, None).await?;
            // bounded: one block of rows each.
            let (mut triples, mut known) = (Vec::new(), Vec::new());
            let mut nodes = nodes.cursor();
            while let Some(nodes) = nodes.next().await? {
                known.clear();
                for node in nodes {
                    lookup.find(node);
                    if lookup.next(&mut triples).await? {
                        known.push(*node);
                    }
                }
                found.extend(&known).await?;
            }
        }
        Ok(found.finish().await?)
    }
}
