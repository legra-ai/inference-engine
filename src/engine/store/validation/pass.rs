//! One graph while it is validated.
use super::{
    Hierarchy, Output, Plan,
    instances::Instances,
    node::Node,
    output::{Applied, FocusRow, Found, ResultSession, Rows},
    paths::{PairSession, Path, Values},
    plan::ShapeUse,
    reifiers::Reifiers,
};
use crate::{
    engine::{
        id::{GraphId, Id},
        store::{
            Env, Handle, View, equality::Classes, lexicon::Lexicon, run::Run, tasks::Tasks,
            texts::Texts,
        },
    },
    shacl::vocabulary as v,
};
use sort_governor::ColumnRow;
use std::{collections::HashSet, io, ops::Bound, sync::Arc};
use tokio::sync::Mutex;

pub(super) struct Pass {
    pub env: Arc<Env>,
    pub plan: Arc<Plan>,
    /// The number of the name, or 0.
    pub graph: u64,
    /// The statements.
    // bounded: the runs of a view.
    pub runs: Vec<Arc<Run>>,
    /// The shapes whose targets have to be decided about. If there are none of them, the results
    /// of all shapes are reported.
    // bounded: by the shapes.
    pub only: Option<HashSet<usize>>,
    pub instances: Arc<Instances>,
    pub reifiers: Reifiers,
    /// `rdf:type`.
    pub rdf_type: Id,
    pub texts: Arc<Texts>,
    pub output: Output,
}
/// What to validate, and how.
pub(super) struct Opening<'a> {
    pub storage: &'a Handle,
    pub plan: Arc<Plan>,
    pub graph: GraphId,
    pub statements: &'a View,
    pub hierarchy: &'a Hierarchy,
    /// If some terms have others as representatives in the statements.
    pub classes: Option<&'a Classes>,
    /// The shapes whose targets have to be decided about, if results are not wanted.
    pub only: Option<HashSet<usize>>,
    pub results: Arc<Mutex<ResultSession>>,
}
/// Where the rows of a task begin and end.
pub(super) type Range<const N: usize> = (Bound<[u64; N]>, Bound<[u64; N]>);
/// Some focus nodes of one shape.
struct Part {
    shape: ShapeUse,
    nodes: Rows<3>,
    range: Range<3>,
}
impl Pass {
    pub async fn open(opening: Opening<'_>) -> io::Result<Arc<Self>> {
        let Opening {
            storage,
            plan,
            graph,
            statements,
            hierarchy,
            classes,
            only,
            results,
        } = opening;
        let (env, lexicon) = (&storage.0.env, &storage.0.lexicon);
        let mut names = Self::names(lexicon).await?;
        if let Some(classes) = classes {
            for name in &mut names {
                *name = classes.representative(*name).await?;
            }
        }
        let runs = statements.runs();
        let instances = Instances::find(env, &runs, hierarchy, &plan, names).await?;
        let reifiers = Reifiers::find(env, lexicon, &runs, &plan, classes).await?;
        Ok(Arc::new(Self {
            env: env.clone(),
            reifiers,
            output: Output::new(env, &plan, &results),
            plan,
            graph: graph.name().map_or(0, Id::number),
            runs,
            only,
            instances: Arc::new(instances),
            rdf_type: names[0],
            texts: lexicon.texts().clone(),
        }))
    }
    /// `rdf:type` and `rdfs:subClassOf`, which get into the dictionary before any graph is handed
    /// out.
    pub async fn names(lexicon: &Lexicon) -> io::Result<[Id; 2]> {
        Ok([
            lexicon.resolve_iri(v::TYPE).await?,
            lexicon.resolve_iri(v::SUBCLASS).await?,
        ])
    }
    /// Find all results. Returns the focus nodes of the first layer if only some targets count, as
    /// for the conditions of rules.
    pub async fn run(self: &Arc<Self>) -> io::Result<Rows<3>> {
        self.aim().await?;
        let mut first = None;
        for layer in 0..self.plan.layers.len() {
            let nodes = Output::take(&self.output.focus[layer]).await?;
            self.check(layer, &nodes).await?;
            self.read_lists().await?;
            self.read_reifiers().await?;
            if self.only.is_some() {
                first.get_or_insert(nodes);
            }
        }
        self.test_classes().await?;
        self.test_values().await?;
        self.compare_sets().await?;
        self.compare_order().await?;
        self.count_languages().await?;
        self.test_closed().await?;
        self.decide().await?;
        match first {
            Some(nodes) => Ok(nodes),
            None => Ok(self.env.sort_all().finish().await?),
        }
    }
    pub fn found(&self) -> Found<'_> {
        Found::new(&self.plan, self.graph)
    }
    /// Rows that are worth a task of their own.
    const PART: u64 = 64 * 1024;

    /// Parts of the rows, each with all rows that have the same first fields.
    pub fn parts<const N: usize>(rows: &Rows<N>, together: usize) -> Vec<Range<N>>
    where
        [u64; N]: ColumnRow<N>,
    {
        // A task for nothing would still open its readers, which take memory.
        if rows.is_empty() {
            return Vec::new();
        }
        let parts = rows.split(.., Self::PART).into_iter();
        let before = |bound: Bound<[u64; N]>| {
            bound.map(|mut row| {
                row[together..].fill(0);
                row
            })
        };
        parts.map(|(from, to)| (before(from), before(to))).collect()
    }
    /// Check the shapes of one layer, and give those below their focus nodes.
    async fn check(self: &Arc<Self>, layer: usize, nodes: &Rows<3>) -> io::Result<()> {
        let parts = self.plan.layers[layer].iter().flat_map(|shape| {
            let number = shape.number();
            let range = [number, 0, 0]..[number + 1, 0, 0];
            // Most shapes of a large shapes graph are for nothing in the data.
            let is_used = nodes.estimate(range.clone()) > 0;
            let ranges = is_used.then(|| nodes.split(range, Self::PART));
            ranges.into_iter().flatten().map(|(from, to)| Part {
                shape: *shape,
                nodes: nodes.clone(),
                // The rows of one node stay together.
                range: (Self::before_node(from), Self::before_node(to)),
            })
        });
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |part| {
            self.clone().check_part(part)
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    fn before_node(bound: Bound<FocusRow>) -> Bound<FocusRow> {
        bound.map(|[shape, node, _]| [shape, node, 0])
    }
    async fn check_part(self: Arc<Self>, part: Part) -> io::Result<()> {
        let mut check = PartCheck::open(&self, &part).await?;
        let mut waiting = Applied::default();
        let mut is_target = false;
        let mut nodes = part.nodes.range(part.range);
        while let Some(rows) = nodes.next().await? {
            for [_, focus, times] in rows {
                // No term has the number 0.
                if waiting.focus != *focus {
                    let node = std::mem::take(&mut waiting);
                    check.node(node).await?;
                    waiting.focus = *focus;
                    is_target = false;
                }
                let once = u64::from(*times == 0 && !std::mem::replace(&mut is_target, true));
                waiting.times = waiting.times.saturating_add(*times).saturating_add(once);
            }
        }
        check.node(waiting).await?;
        check.found.finish(&self.output).await
    }
}

/// Reads the values of some focus nodes of one shape, in their order.
struct PartCheck<'p> {
    pass: &'p Pass,
    values: Values,
    /// Those of the other paths, with the places of the constraints that need them.
    // bounded: by the constraints of one shape.
    others: Vec<(u64, Values)>,
    node: Node<'p>,
    found: Found<'p>,
    // bounded: one block of rows.
    read: Vec<u64>,
}
impl<'p> PartCheck<'p> {
    async fn open(pass: &'p Pass, part: &Part) -> io::Result<Self> {
        let shape = pass.plan.shape(part.shape);
        let mut paths = shape.others.iter().map(|(_, path)| path);
        let is_route = |path: &Path| matches!(path, Path::Route(_));
        let nodes = if is_route(&shape.path) || paths.any(is_route) {
            let mut nodes: PairSession = pass.env.sort_few();
            let mut rows = part.nodes.range(part.range);
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let twice: Vec<_> = rows.iter().map(|[_, node, _]| [*node; 2]).collect();
                nodes.extend(&twice).await?;
            }
            Some(nodes.finish().await?)
        } else {
            None
        };
        let open = |path| Values::open(&pass.env, &pass.runs, path, nodes.as_ref());
        let mut others = Vec::with_capacity(shape.others.len());
        for (place, path) in &shape.others {
            others.push((*place as u64, open(path).await?));
        }
        Ok(Self {
            pass,
            values: open(&shape.path).await?,
            others,
            node: Node::new(&pass.plan, part.shape),
            found: pass.found(),
            read: Vec::new(),
        })
    }
    /// Check one node. There is nothing to do for the one before the first.
    async fn node(&mut self, applied: Applied) -> io::Result<()> {
        if applied.focus == 0 {
            return Ok(());
        }
        self.node.start(applied);
        self.values.find(applied.focus);
        while self.values.next(&mut self.read).await? {
            self.node.values(&self.read, &mut self.found);
            self.found.hand_over(&self.pass.output).await?;
        }
        for (place, values) in &mut self.others {
            values.find(applied.focus);
            while values.next(&mut self.read).await? {
                self.node.others(*place, &self.read, &mut self.found);
                self.found.hand_over(&self.pass.output).await?;
            }
        }
        self.node.end(&mut self.found);
        self.found.hand_over(&self.pass.output).await
    }
}
