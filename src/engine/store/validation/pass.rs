//! One graph while it is validated.
use super::{
    Hierarchy, Output, Plan,
    calculated::Added,
    failure::Cause,
    focus::{Aim, Aims},
    instances::Instances,
    known::Known,
    node::Node,
    output::{Applied, FocusRow, Found, ResultSession, Rows},
    paths::{PairSession, Path, Values},
    reifiers::Reifiers,
    shape_use::ShapeUse,
    switches::Exempt,
};
use crate::{
    engine::{
        id::{GraphId, Id},
        store::{
            Env, Handle, View,
            equality::{Classes, ReportSpellings},
            lexicon::Lexicon,
            run::Run,
            solutions::Statements,
            tasks::{Running, Tasks},
            texts::Texts,
        },
    },
    shacl::{Switched, vocabulary as v},
};
use sort_governor::{ColumnCursor, ColumnRow, ColumnRun};
use std::{io, ops::Bound, sync::Arc};
use tokio::sync::Mutex;

pub(super) struct Pass {
    pub env: Arc<Env>,
    pub plan: Arc<Plan>,
    /// The number of the name, or 0.
    pub graph: u64,
    /// The statements.
    // bounded: the runs of a view.
    pub runs: Vec<Arc<Run>>,
    pub instances: Arc<Instances>,
    pub reifiers: Reifiers,
    /// `rdf:type`.
    pub rdf_type: Id,
    pub texts: Arc<Texts>,
    pub output: Output,
    /// `None` if no shape has a query or calculates values.
    pub statements: Option<Arc<Statements>>,
    pub storage: Handle,
    /// How many passes there are above this one because expressions give shapes.
    pub depth: usize,
    /// What other passes found out, if expressions give shapes.
    pub known: Option<Arc<Known>>,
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
    pub results: Arc<Mutex<ResultSession>>,
    /// For the queries of the shapes, if they have some.
    pub queried: Option<Statements>,
    /// For the terms of the results.
    pub spellings: Option<ReportSpellings>,
}
/// What a pass without results found out.
pub(super) struct Decided {
    /// The focus nodes of the first layer.
    pub first: Rows<3>,
    /// The nodes that do not conform, by the layer of the shape.
    // bounded: as deep as shapes are nested.
    pub failing: Vec<Rows<2>>,
}
/// Where the rows of a task begin and end.
pub(super) type Range<const N: usize> = (Bound<[u64; N]>, Bound<[u64; N]>);
/// Some focus nodes of one shape.
struct Part {
    shape: ShapeUse,
    nodes: Rows<3>,
    range: Range<3>,
    exempt: Exempt,
    /// The values that the shape calculates, if it does.
    added: Option<Rows<2>>,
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
            results,
            queried,
            spellings,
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
        let known = plan.keeps_decisions.then(Arc::default);
        Ok(Arc::new(Self {
            env: env.clone(),
            reifiers,
            output: Output::new(env, &plan, &results, spellings),
            plan,
            graph: graph.name().map_or(0, Id::number),
            runs,
            instances: Arc::new(instances),
            rdf_type: names[0],
            texts: lexicon.texts().clone(),
            statements: queried.map(Arc::new),
            storage: storage.clone(),
            depth: 0,
            known,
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
    /// Find all results.
    pub async fn report(self: &Arc<Self>) -> io::Result<()> {
        let mut aims = Aims::default();
        for place in 0..self.plan.len() {
            aims.add(place, Aim::Check(ShapeUse::reporting(place)));
        }
        self.aim(&aims).await?;
        self.look(false).await?;
        Ok(())
    }
    /// Decide about the target nodes of some shapes.
    pub async fn decide_targets(
        self: &Arc<Self>,
        shapes: impl Iterator<Item = usize>,
    ) -> io::Result<Decided> {
        let mut aims = Aims::default();
        for place in shapes {
            aims.add(place, Aim::Check(ShapeUse::deciding(place)));
        }
        self.aim(&aims).await?;
        self.decided().await
    }
    /// Decide about all focus nodes that were handed over.
    pub async fn decided(self: &Arc<Self>) -> io::Result<Decided> {
        let (first, failing) = self.look(true).await?;
        let first = match first {
            Some(nodes) => nodes,
            None => self.env.sort_all().finish().await?,
        };
        Ok(Decided { first, failing })
    }
    /// Check all focus nodes, and then decide which of them conform. If it `keeps` them, it
    /// returns those of the first layer, and those that do not conform by layer.
    async fn look(self: &Arc<Self>, keeps: bool) -> io::Result<(Option<Rows<3>>, Vec<Rows<2>>)> {
        let pass = self.clone();
        // As a task of its own it starts with an empty stack. Passes can be nested deeply, and
        // threads of a program that uses the library can have a small one.
        let looking = tokio::spawn(async move {
            let first = pass.check_all(keeps).await?;
            Ok((first, pass.decide(keeps).await?))
        });
        Running(looking).end().await
    }
    /// Look at all focus nodes and their values. Returns the focus nodes of the first layer, if
    /// they are to be kept.
    async fn check_all(self: &Arc<Self>, keeps: bool) -> io::Result<Option<Rows<3>>> {
        let mut first = None;
        for layer in 0..self.plan.layers.len() {
            let nodes = Output::take(&self.output.focus[layer]).await?;
            if !nodes.is_empty() {
                // bounded: the shapes of the layer that have nodes.
                let shapes: Vec<_> = Self::numbers(&nodes).await?;
                let shapes: Vec<_> = shapes.into_iter().map(ShapeUse::from_number).collect();
                let exempt = self.exempt(&shapes, &nodes).await?;
                let added = self.calculate(&shapes, &nodes, exempt.nodes.as_ref());
                let added = added.await?;
                self.check(&shapes, &nodes, &exempt, &added).await?;
                self.read_lists().await?;
                self.read_reifiers().await?;
            }
            if keeps {
                first.get_or_insert(nodes);
            }
        }
        self.test_classes().await?;
        self.test_values().await?;
        self.compare_sets().await?;
        self.compare_order().await?;
        self.count_languages().await?;
        self.compare_nodes().await?;
        self.answer_queries().await?;
        self.test_closed().await?;
        Ok(first)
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
    /// Check the shapes of one layer that have nodes, and give those below their focus nodes.
    async fn check(
        self: &Arc<Self>,
        shapes: &[ShapeUse],
        nodes: &Rows<3>,
        exempt: &Exempt,
        added: &Added,
    ) -> io::Result<()> {
        let parts = shapes.iter().flat_map(|shape| {
            let number = shape.number();
            let range = [number, 0, 0]..[number + 1, 0, 0];
            let ranges = nodes.split(range, Self::PART).into_iter();
            let added = added.get(&number).cloned();
            ranges.map(move |(from, to)| Part {
                shape: *shape,
                nodes: nodes.clone(),
                exempt: exempt.clone(),
                added: added.clone(),
                // The rows of one node stay together.
                range: (Self::before_node(from), Self::before_node(to)),
            })
        });
        // bounded: by the shapes, and by the size of a part.
        let parts = parts.collect::<Vec<_>>().into_iter();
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
        #[cfg(test)]
        self.env
            .checks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    /// Those that the shape calculates, and the data does not have.
    added: Option<Values>,
    /// Those of the other paths, with the places of the constraints that need them.
    // bounded: by the constraints of one shape.
    others: Vec<(u64, Values)>,
    node: Node<'p>,
    shape: ShapeUse,
    unmet: Option<ColumnCursor<[u64; 2], 2, Env>>,
    /// The parts of the shape that some nodes are not checked with.
    parts: Option<ColumnCursor<[u64; 3], 3, Env>>,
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
            added: part.added.as_ref().map(Values::pairs),
            others,
            node: Node::new(&pass.plan, part.shape),
            shape: part.shape,
            unmet: part.exempt.nodes.as_ref().map(ColumnRun::cursor),
            parts: part.exempt.parts.as_ref().map(ColumnRun::cursor),
            found: pass.found(),
            read: Vec::new(),
        })
    }
    /// Check one node. There is nothing to do for the one before the first.
    async fn node(&mut self, applied: Applied) -> io::Result<()> {
        if applied.focus == 0 {
            return Ok(());
        }
        if let Some(unmet) = &mut self.unmet {
            let node = [self.shape.number(), applied.focus];
            let next = unmet.seek(&node).await?;
            if next.is_some_and(|rows| rows[0] == node) {
                return Ok(());
            }
        }
        let place = self.shape.place();
        if self.pass.plan.unusable.incomplete.contains(&place) {
            let failure = self.pass.failure(place, Cause::Incomplete, applied.focus);
            return Err(failure.await);
        }
        self.node.start(applied);
        if let Some(parts) = &mut self.parts {
            let node = [self.shape.number(), applied.focus];
            while let Some(rows) = parts.seek(&[node[0], node[1], 0]).await?
                && rows[0][..2] == node
            {
                self.node.leave_out(Switched::from_part(rows[0][2]));
                parts.consume(1);
            }
        }
        self.values.find(applied.focus);
        while self.values.next(&mut self.read).await? {
            self.node.values(&self.read, &mut self.found);
            self.found.hand_over(&self.pass.output).await?;
        }
        if let Some(added) = &mut self.added {
            added.find(applied.focus);
            while added.next(&mut self.read).await? {
                self.node.values(&self.read, &mut self.found);
                self.found.hand_over(&self.pass.output).await?;
            }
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
