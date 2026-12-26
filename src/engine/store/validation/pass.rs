//! One graph while it is validated.
use super::{
    Check, Hierarchy, Output, Path, Plan,
    instances::Instances,
    joined::Joined,
    output::{Applied, FocusRow, Found},
};
use crate::engine::{
    id::Id,
    store::{Env, key::Order, lexicon::Lexicon, run::Run, tasks::Tasks, texts::Texts},
};
use sort_governor::ColumnRun;
use std::{collections::HashSet, io, ops::Bound, sync::Arc};

pub(super) struct Pass {
    pub env: Arc<Env>,
    pub plan: Arc<Plan>,
    /// The number of the name, or 0.
    pub graph: u64,
    /// The statements.
    // bounded: the runs of a view.
    pub runs: Vec<Arc<Run>>,
    /// The shapes whose targets count, if not all do.
    // bounded: by the shapes.
    pub only: Option<HashSet<usize>>,
    pub output: Output,
}
/// Some focus nodes of one shape.
struct Part {
    shape: usize,
    nodes: ColumnRun<FocusRow, 3, Env>,
    range: (Bound<FocusRow>, Bound<FocusRow>),
}
impl Pass {
    /// `rdf:type` and `rdfs:subClassOf`.
    pub async fn names(lexicon: &Lexicon) -> io::Result<[Id; 2]> {
        const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
        Ok([
            lexicon.resolve_iri(TYPE).await?,
            lexicon.resolve_iri(SUBCLASS).await?,
        ])
    }
    /// Find all results.
    pub async fn run(
        self: &Arc<Self>,
        hierarchy: &Hierarchy,
        names: [Id; 2],
        texts: &Arc<Texts>,
    ) -> io::Result<()> {
        let instances =
            Instances::find(&self.env, &self.runs, hierarchy, &self.plan, names).await?;
        self.aim(&instances).await?;
        for layer in 0..self.plan.layers.len() {
            self.check(layer).await?;
        }
        self.test_classes(&instances).await?;
        self.test_values(texts).await
    }
    /// Focus nodes that are worth a task of their own.
    const PART: u64 = 64 * 1024;

    /// Check the shapes of one layer, and give those below their focus nodes.
    async fn check(self: &Arc<Self>, layer: usize) -> io::Result<()> {
        let nodes = {
            let mut session = self.output.focus[layer].lock().await;
            let empty = session.fork();
            std::mem::replace(&mut *session, empty).finish().await?
        };
        let parts = self.plan.layers[layer].iter().flat_map(|shape| {
            let range = [*shape as u64, 0, 0]..[*shape as u64 + 1, 0, 0];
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
        let mut check = PartCheck::open(&self, part.shape).await?;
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
    path: Path,
    joined: Option<Joined>,
    node: Node<'p>,
    found: Found,
    // bounded: one block of rows.
    values: Vec<u64>,
}
impl<'p> PartCheck<'p> {
    async fn open(pass: &'p Pass, shape: usize) -> io::Result<Self> {
        let path = pass.plan.shapes[shape].path;
        let joined = match path {
            Path::Predicate(property) => {
                let property = property.number();
                Some(Joined::open(&pass.env, &pass.runs, Order::Pso, property).await?)
            }
            Path::Itself | Path::Nothing => None,
        };
        Ok(Self {
            pass,
            path,
            joined,
            node: Node::new(&pass.plan, shape),
            found: Found::new(pass.graph),
            values: Vec::new(),
        })
    }
    /// Check one node. There is nothing to do for the one before the first.
    async fn node(&mut self, applied: Applied) -> io::Result<()> {
        if applied.focus == 0 {
            return Ok(());
        }
        self.node.start(applied);
        if Id::from_number(applied.focus).class().is_literal() {
            // Inferred tuples can have a literal as subject, and facts of RDF cannot.
            if matches!(self.path, Path::Itself) {
                self.node.values(&[applied.focus], &mut self.found);
            }
        } else if let Some(joined) = &mut self.joined {
            joined.find(applied.focus);
            while joined.next(&mut self.values).await? {
                self.node.values(&self.values, &mut self.found);
                self.found.hand_over(&self.pass.output).await?;
            }
        } else if matches!(self.path, Path::Itself) {
            self.node.values(&[applied.focus], &mut self.found);
        }
        self.node.end(&mut self.found);
        self.found.hand_over(&self.pass.output).await
    }
}

/// One focus node of a shape, while its values are read.
struct Node<'p> {
    plan: &'p Plan,
    shape: usize,
    node: Applied,
    count: u64,
    /// Whether the value of each `sh:hasValue` was found, by the place of the constraint.
    // bounded: the constraints of one shape.
    has: Vec<bool>,
}
impl<'p> Node<'p> {
    fn new(plan: &'p Plan, shape: usize) -> Self {
        Self {
            plan,
            shape,
            node: Applied::default(),
            count: 0,
            has: vec![false; plan.shapes[shape].checks.len()],
        }
    }
    fn start(&mut self, node: Applied) {
        self.node = node;
        self.count = 0;
        self.has.fill(false);
    }
    fn values(&mut self, values: &[u64], found: &mut Found) {
        let (plan, node, number) = (self.plan, self.node, self.shape as u64);
        let Applied { focus, times } = node;
        let shape = &plan.shapes[self.shape];
        self.count += values.len() as u64;
        for (place, check) in shape.checks.iter().enumerate() {
            let result = [number, place as u64];
            match check {
                Check::MinCount(_) | Check::MaxCount(_) => {}
                Check::HasValue(wanted) => {
                    let wanted = wanted.map(Id::number);
                    self.has[place] |= values.iter().any(|value| Some(*value) == wanted);
                }
                Check::In(members) => {
                    for value in values {
                        if !members.contains(&Id::from_number(*value)) {
                            found.result(result, node, *value);
                        }
                    }
                }
                Check::Class(set) => {
                    for value in values {
                        if Id::from_number(*value).class().is_literal() {
                            found.result(result, node, *value);
                        } else {
                            let row = [u64::from(*set), *value, number, place as u64, focus, times];
                            found.classes.push(row);
                        }
                    }
                }
                Check::Value(test) => {
                    for value in values {
                        match test.quickly(Id::from_number(*value)) {
                            Some(true) => {}
                            Some(false) => found.result(result, node, *value),
                            None => found
                                .tests
                                .push([*value, number, place as u64, focus, times]),
                        }
                    }
                }
            }
        }
        for property in &shape.properties {
            let layer = plan.shapes[*property].layer;
            let rows = values
                .iter()
                .map(|value| (layer, [*property as u64, *value, times]));
            found.focus.extend(rows);
            if plan.traces {
                let traces = values.iter();
                let traces = traces.map(|value| [*property as u64, *value, number, focus]);
                found.traces.extend(traces);
            }
        }
    }
    /// What only all values together tell.
    fn end(&self, found: &mut Found) {
        let checks = self.plan.shapes[self.shape].checks.iter();
        for (place, check) in checks.enumerate() {
            let holds = match check {
                Check::MinCount(least) => least.is_reached_by(self.count),
                Check::MaxCount(most) => !most.is_exceeded_by(self.count),
                Check::HasValue(_) => self.has[place],
                _ => true,
            };
            if !holds {
                found.result([self.shape as u64, place as u64], self.node, 0);
            }
        }
    }
}
