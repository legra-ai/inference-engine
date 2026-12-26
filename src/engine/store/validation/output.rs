//! Where the rows of a validation go: those of a worker, and those of all.
use super::Plan;
use crate::engine::store::Env;
use sort_governor::ColumnSession;
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// A shape, a node that it is for, and how often: 0 for a target, which counts once however many
/// there are, and else as often as the shape above was applied to the node with this value.
/// There can be equal rows, which add up.
pub(super) type FocusRow = [u64; 3];
/// A value whose text has to be read, the shape, the place of the constraint, the focus
/// node, and how often the shape is applied to it.
pub(super) type TestRow = [u64; 5];
/// A set of classes, a value that has to be an instance of one, and the rest as before.
pub(super) type ClassRow = [u64; 6];
/// A nested shape, a value that is checked with it, the shape that refers to it, and the node
/// whose value it is.
pub(super) type TraceRow = [u64; 4];
/// The shape, the place of the constraint, the graph or 0, the focus node, the value or 0, and
/// how often the shape is applied to the node. The rest is there once.
pub(super) type ResultRow = [u64; 6];
pub(super) type ResultSession = ColumnSession<ResultRow, 6, Env>;

/// The rows of one graph that all workers find.
pub(super) struct Output {
    /// The focus nodes of the shapes of each layer.
    // bounded: as deep as shapes are nested.
    pub focus: Vec<Mutex<ColumnSession<FocusRow, 3, Env>>>,
    pub tests: Mutex<ColumnSession<TestRow, 5, Env>>,
    pub classes: Mutex<ColumnSession<ClassRow, 6, Env>>,
    pub results: Arc<Mutex<ResultSession>>,
    pub traces: Mutex<ColumnSession<TraceRow, 4, Env>>,
}
impl Output {
    /// Rows that a worker collects before it hands them over.
    pub const TOGETHER: usize = 4096;

    pub fn new(env: &Arc<Env>, plan: &Plan, results: &Arc<Mutex<ResultSession>>) -> Self {
        let layers = plan.layers.iter();
        Self {
            focus: layers.map(|_| Mutex::new(env.sort_all())).collect(),
            tests: Mutex::new(env.sort_few()),
            classes: Mutex::new(env.sort_few()),
            results: results.clone(),
            traces: Mutex::new(env.sort_few()),
        }
    }
}

/// A focus node, and how often a shape is applied to it. More than once if several values above
/// it are the same node.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Applied {
    pub focus: u64,
    pub times: u64,
}

/// Rows of one worker.
pub(super) struct Found {
    pub graph: u64,
    // bounded: about `Output::TOGETHER` rows, as all below.
    pub focus: Vec<(usize, FocusRow)>,
    pub tests: Vec<TestRow>,
    pub classes: Vec<ClassRow>,
    pub results: Vec<ResultRow>,
    pub traces: Vec<TraceRow>,
}
impl Found {
    pub const fn new(graph: u64) -> Self {
        Self {
            graph,
            focus: Vec::new(),
            tests: Vec::new(),
            classes: Vec::new(),
            results: Vec::new(),
            traces: Vec::new(),
        }
    }
    /// A constraint does not hold.
    pub fn result(&mut self, [shape, place]: [u64; 2], node: Applied, value: u64) {
        let Applied { focus, times } = node;
        self.results
            .push([shape, place, self.graph, focus, value, times]);
    }
    /// Hand the rows over if there are many.
    pub async fn hand_over(&mut self, output: &Output) -> io::Result<()> {
        let rows = self.focus.len() + self.tests.len() + self.classes.len();
        let rows = rows + self.results.len() + self.traces.len();
        if rows < Output::TOGETHER {
            return Ok(());
        }
        self.finish(output).await
    }
    pub async fn finish(&mut self, output: &Output) -> io::Result<()> {
        self.focus.sort_unstable();
        for layer in self.focus.chunk_by(|(a, _), (b, _)| a == b) {
            let rows: Vec<_> = layer.iter().map(|(_, row)| *row).collect();
            output.focus[layer[0].0].lock().await.extend(&rows).await?;
        }
        self.focus.clear();
        if !self.tests.is_empty() {
            output.tests.lock().await.extend(&self.tests).await?;
            self.tests.clear();
        }
        if !self.classes.is_empty() {
            output.classes.lock().await.extend(&self.classes).await?;
            self.classes.clear();
        }
        if !self.results.is_empty() {
            output.results.lock().await.extend(&self.results).await?;
            self.results.clear();
        }
        if !self.traces.is_empty() {
            output.traces.lock().await.extend(&self.traces).await?;
            self.traces.clear();
        }
        Ok(())
    }
}
