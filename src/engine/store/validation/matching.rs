//! Whether nodes conform to shapes that say what others are for: the values of `sh:condition` and
//! `sh:targetWhere`.
//!
//! This has to be known before the other shapes get their focus nodes, so it is a pass of its own.
use super::{
    Check, Output,
    focus::Ends,
    known::Decision,
    output::{FocusRow, Rows},
    pass::{Decided, Pass},
    paths::Path,
    plan::Planned,
    shape_use::ShapeUse,
};
use crate::engine::store::Env;
use sort_governor::{ColumnCursor, ColumnSession};
use std::{collections::BTreeSet, io, pin::Pin, sync::Arc};
use tokio::sync::Mutex;

type FocusSession = ColumnSession<FocusRow, 3, Env>;
type NodeSession = ColumnSession<[u64; 2], 2, Env>;

/// The nodes that conform to some shapes. `None` is a deactivated shape.
pub(super) struct Matching(Rows<2>);
impl Matching {
    fn number(shape: Option<usize>) -> u64 {
        shape.map_or(u64::MAX, |place| ShapeUse::deciding(place).number())
    }
    pub fn of(&self, shape: Option<usize>) -> ColumnCursor<[u64; 2], 2, Env> {
        let number = Self::number(shape);
        self.0.range([number, 0]..=[number, u64::MAX])
    }
}
/// Which nodes can conform to a shape.
#[derive(Clone, Copy)]
enum Candidates {
    Any,
    /// The members of a set of classes.
    Class(u32),
    /// Those with a value for the path of the shape at this place.
    WithValue(usize),
}
impl Pass {
    /// Have shapes decide about nodes. The rows have the use of the shape and the node.
    // The calls are nested as deep as conditions are, which has a limit.
    fn deciding<'a>(
        self: &'a Arc<Self>,
        asked: Rows<3>,
        depth: usize,
    ) -> Pin<Box<dyn Future<Output = io::Result<Decided>> + Send + 'a>> {
        Box::pin(async move {
            let results = Arc::new(Mutex::new(self.env.sort_few()));
            let pass = Arc::new(Self {
                env: self.env.clone(),
                output: Output::new(&self.env, &self.plan, &results, None),
                plan: self.plan.clone(),
                graph: self.graph,
                runs: self.runs.clone(),
                instances: self.instances.clone(),
                reifiers: self.reifiers.clone(),
                rdf_type: self.rdf_type,
                texts: self.texts.clone(),
                statements: self.statements.clone(),
                storage: self.storage.clone(),
                depth,
                known: self.known.clone(),
            });
            let mut found = pass.found();
            let mut rows = asked.cursor();
            while let Some(rows) = rows.next().await? {
                for [shape, node, _] in rows {
                    found.focus_on(ShapeUse::from_number(*shape), *node);
                }
                found.hand_over(&pass.output).await?;
            }
            found.finish(&pass.output).await?;
            drop(found);
            pass.decided().await
        })
    }
    /// Have shapes decide about nodes, unless another pass did. What it returns has more than what is
    /// asked, if some of it was known.
    pub async fn decided_about(
        self: &Arc<Self>,
        asked: Rows<3>,
        depth: usize,
    ) -> io::Result<Vec<Arc<Decision>>> {
        let Some(known) = &self.known else {
            let Decided { failing, .. } = self.deciding(asked.clone(), depth).await?;
            return Ok(vec![Arc::new(Decision { asked, failing })]);
        };
        let mut all = known.all().await;
        let asked = if all.is_empty() {
            asked
        } else {
            let mut new: FocusSession = self.env.sort_few();
            for decision in &all {
                new = new.without(decision.asked.clone());
            }
            new.push_run(asked);
            new.finish().await?
        };
        if !asked.is_empty() {
            let Decided { failing, .. } = self.deciding(asked.clone(), depth).await?;
            known.add(&self.env, Decision { asked, failing }).await?;
            // The passes below have added theirs, which nobody needs here.
            all = known.all().await;
        }
        Ok(all)
    }
    /// The focus nodes in a layer that do not meet the conditions of their shapes. `None` if there
    /// are no conditions.
    pub async fn unmet(
        self: &Arc<Self>,
        layer: usize,
        nodes: &Rows<3>,
    ) -> io::Result<Option<Rows<2>>> {
        let of = |shape: ShapeUse| [shape.number(), 0, 0]..[shape.number() + 1, 0, 0];
        let shapes = self.plan.layers[layer].iter().copied();
        // bounded: by the shapes.
        let shapes: Vec<_> = shapes
            .filter(|shape| !self.plan.shape(*shape).conditions.is_empty())
            .filter(|shape| nodes.estimate(of(*shape)) > 0)
            .collect();
        if shapes.is_empty() {
            return Ok(None);
        }
        let mut asked: FocusSession = self.env.sort_few();
        for shape in &shapes {
            for condition in &self.plan.shape(*shape).conditions {
                let condition = ShapeUse::deciding(*condition).number();
                let mut rows = nodes.range(of(*shape));
                while let Some(rows) = rows.next().await? {
                    let rows = rows.iter().map(|[_, node, _]| [condition, *node, 0]);
                    // bounded: one block of rows.
                    asked.extend(&rows.collect::<Vec<_>>()).await?;
                }
            }
        }
        let asked = asked.finish().await?;
        let decided = self.decided_about(asked, self.depth).await?;
        let mut unmet: NodeSession = self.env.sort_few();
        for shape in shapes {
            for condition in &self.plan.shape(shape).conditions {
                for decision in &decided {
                    let condition = ShapeUse::deciding(*condition);
                    let mut failing = decision.failing_of(&self.plan, condition);
                    while let Some(rows) = failing.next().await? {
                        let rows = rows.iter().map(|[_, node]| [shape.number(), *node]);
                        // bounded: one block of rows.
                        unmet.extend(&rows.collect::<Vec<_>>()).await?;
                    }
                }
            }
        }
        Ok(Some(unmet.finish().await?))
    }
    /// The nodes of the graph that conform to shapes.
    pub async fn matching(
        self: &Arc<Self>,
        shapes: &BTreeSet<Option<usize>>,
    ) -> io::Result<Matching> {
        if shapes.is_empty() {
            return Ok(Matching(self.env.sort_few().finish().await?));
        }
        let mut asked: FocusSession = self.env.sort_few();
        let mut nodes: Option<Rows<2>> = None;
        for shape in shapes {
            let number = Matching::number(*shape);
            let candidates = shape.map_or(Candidates::Any, |shape| self.candidates(shape));
            // bounded: one block of rows.
            let mut waiting = Vec::new();
            match candidates {
                Candidates::Class(set) => {
                    let set = u64::from(set);
                    let mut rows = self.instances.0.range([set, 0]..[set + 1, 0]);
                    while let Some(rows) = rows.next().await? {
                        waiting.extend(rows.iter().map(|[_, node]| [number, *node, 0]));
                        asked.extend(&waiting).await?;
                        waiting.clear();
                    }
                }
                Candidates::WithValue(place) => {
                    if let Path::Property(step) = &self.plan.at(place).path {
                        let mut ends = Ends::of(self, step.property(), step.order());
                        while ends.next(|node| waiting.push([number, node, 0])).await? {
                            asked.extend(&waiting).await?;
                            waiting.clear();
                        }
                    }
                }
                Candidates::Any => {
                    let all = match nodes.take() {
                        Some(all) => all,
                        None => self.nodes().await?,
                    };
                    let mut rows = nodes.insert(all).cursor();
                    while let Some(rows) = rows.next().await? {
                        waiting.extend(rows.iter().map(|[node, _]| [number, *node, 0]));
                        asked.extend(&waiting).await?;
                        waiting.clear();
                    }
                }
            }
        }
        let asked = asked.finish().await?;
        // Every node conforms to a deactivated shape.
        let decidable = asked.range(..[u64::MAX, 0, 0]);
        let decided = self
            .deciding(self.only_focus(decidable).await?, self.depth)
            .await?;
        let mut left: NodeSession = self.env.sort_few();
        for failing in decided.failing {
            left = left.without(failing);
        }
        let mut rows = asked.cursor();
        while let Some(rows) = rows.next().await? {
            let rows = rows.iter().map(|[shape, node, _]| [*shape, *node]);
            // bounded: one block of rows.
            left.extend(&rows.collect::<Vec<_>>()).await?;
        }
        Ok(Matching(left.finish().await?))
    }
    async fn only_focus(&self, mut rows: ColumnCursor<FocusRow, 3, Env>) -> io::Result<Rows<3>> {
        let mut kept: FocusSession = self.env.sort_few();
        while let Some(rows) = rows.next().await? {
            kept.extend(rows).await?;
        }
        Ok(kept.finish().await?)
    }
    /// Every subject and object, twice in its row.
    async fn nodes(&self) -> io::Result<Rows<2>> {
        let mut nodes: NodeSession = self.env.sort_few();
        for run in &self.runs {
            let mut rows = run.keys.cursor();
            while let Some(keys) = rows.next().await? {
                let terms = keys.iter().flat_map(|key| {
                    let [_, object, subject] = key.fields();
                    [object, subject]
                });
                // bounded: two for each row of a block.
                let mut terms: Vec<_> = terms.map(|term| [term; 2]).collect();
                terms.sort_unstable();
                terms.dedup();
                nodes.extend(&terms).await?;
            }
        }
        Ok(nodes.finish().await?)
    }
    /// A constraint of the shape can save a look at all nodes of the graph.
    fn candidates(&self, shape: usize) -> Candidates {
        let planned = self.plan.at(shape);
        if planned.is_optional {
            return Candidates::Any;
        }
        if !planned.is_of_node() {
            return if planned.needs_value() {
                Candidates::WithValue(shape)
            } else {
                Candidates::Any
            };
        }
        let mut checks = planned.checks.iter().zip(&planned.matters);
        let class = checks.find_map(|(check, matters)| match check {
            Check::Class(set) if *matters => Some(*set),
            _ => None,
        });
        if let Some(class) = class {
            return Candidates::Class(class);
        }
        let mut properties = planned.properties.iter();
        let with_value = properties.find(|place| self.plan.at(**place).needs_value());
        with_value.map_or(Candidates::Any, |place| Candidates::WithValue(*place))
    }
}
impl Planned {
    /// Whether no node conforms without a value for the path, which is one step.
    fn needs_value(&self) -> bool {
        let mut checks = self.checks.iter().zip(&self.matters);
        !self.is_optional
            && matches!(self.path, Path::Property(_) | Path::Nothing)
            && checks.any(|(check, matters)| {
                *matters
                    && match check {
                        Check::MinCount(least) => !least.is_reached_by(0),
                        Check::HasValue(_) => true,
                        _ => false,
                    }
            })
    }
}
