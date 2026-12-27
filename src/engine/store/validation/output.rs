//! Where the rows of a validation go: those of a worker, and those of all.
use super::{
    Check, Plan,
    plan::{ShapeUse, Verdict},
};
use crate::engine::store::{Env, equality::ReportSpellings};
use sort_governor::{ColumnRow, ColumnRun, ColumnSession};
use std::{io, sync::Arc};
use tokio::sync::Mutex;

/// The use of a shape, a node that it is for, and how often: 0 for a target, which counts once
/// however many there are, and for a shape that decides, and else as often as the shape above was
/// applied to the node with this value. There can be equal rows, which add up.
pub(super) type FocusRow = [u64; 3];
/// A value whose text has to be read, the use of the shape, the place of the constraint, the
/// focus node, and how often the shape is applied to it.
pub(super) type TestRow = [u64; 5];
/// A set of classes, a value that has to be an instance of one, and the rest as before.
pub(super) type ClassRow = [u64; 6];
/// The use of the shape, the place of the constraint, the focus node, a value, whether it is one
/// of the other path, and how often.
pub(super) type PairRow = [u64; 6];
/// A property, a focus node and one of its values, the use of the shape, the place of the
/// constraint, and how often.
pub(super) type ReifiedRow = [u64; 6];
/// The number of a constraint, a node to compare with the target nodes of its shape, the use of the
/// shape, the focus node, and how often.
pub(super) type UniqueRow = [u64; 5];
/// The use of the shape, the place of a query, the focus node, a value if the query is about one,
/// and how often.
pub(super) type QueriedRow = [u64; 5];
/// The row of a pair with the two parts of the hash of a language before the value.
pub(super) type LanguageRow = [u64; 7];
/// The use of the shape, the place of the constraint, the focus node, a property, its object, the
/// value that has them, and how often.
pub(super) type RefusedRow = [u64; 7];
/// A shape that decides, a value, the use of the shape that asks, the place of its constraint or
/// [`Asked::PROPERTY`], the place among the members or what the value belongs to, which is a list
/// or the value of a reified statement, the focus node, and
/// how often.
pub(super) type NestedRow = [u64; 7];
/// The use of the shape that asked, the place of its constraint, the focus node, the value or 0,
/// the place among the members, whether the value conforms, and how often.
pub(super) type OutcomeRow = [u64; 7];
/// The use of a shape, and a node that does not conform to it.
pub(super) type FailingRow = [u64; 2];
/// The shape, the place of the constraint, the graph or 0, the focus node, a property that is not
/// that of the shape or 0, the value or 0, a message or 0, and how often the shape is applied to the
/// node. The rest is there once.
pub(super) type ResultRow = [u64; 8];
pub(super) type ResultSession = ColumnSession<ResultRow, 8, Env>;
pub(super) type Rows<const N: usize> = ColumnRun<[u64; N], N, Env>;
type Shared<const N: usize> = Mutex<ColumnSession<[u64; N], N, Env>>;

/// The rows of one graph that all workers find.
pub(super) struct Output {
    /// The focus nodes of the shapes of each layer.
    // bounded: as deep as shapes are nested, as are the other ones by layer.
    pub focus: Vec<Shared<3>>,
    pub tests: Shared<5>,
    pub classes: Shared<6>,
    /// For `sh:equals` and `sh:disjoint`.
    pub pairs: Shared<6>,
    /// For the constraints about order. The value comes after the column that says whose it is.
    pub ordered: Shared<6>,
    pub languages: Shared<7>,
    /// Values that have to be lists, in the order of [`TestRow`].
    pub lists: Shared<5>,
    pub reified: Shared<6>,
    pub unique: Shared<5>,
    pub queried: Shared<5>,
    /// The target nodes of shapes, by the number of the constraint that compares them.
    pub compared: Shared<2>,
    /// In the order of [`TestRow`].
    pub closed: Shared<5>,
    /// Properties that a closed property shape does not allow for its values.
    pub refused: Shared<7>,
    /// By the layer of the shape that decides.
    pub nested: Vec<Shared<7>>,
    /// By the layer of the shape that asked.
    pub outcomes: Vec<Shared<7>>,
    /// By the layer of the shape.
    pub failing: Vec<Shared<2>>,
    pub results: Arc<Mutex<ResultSession>>,
    /// For the terms of the results, if the graph has one spelling for several.
    pub spellings: Option<ReportSpellings>,
}
impl Output {
    /// Rows that a worker collects before it hands them over.
    pub const TOGETHER: usize = 4096;

    pub fn new(
        env: &Arc<Env>,
        plan: &Plan,
        results: &Arc<Mutex<ResultSession>>,
        spellings: Option<ReportSpellings>,
    ) -> Self {
        fn few<const N: usize>(env: &Arc<Env>, layers: usize) -> Vec<Shared<N>>
        where
            [u64; N]: ColumnRow<N>,
        {
            (0..layers).map(|_| Mutex::new(env.sort_few())).collect()
        }
        let layers = plan.layers.len();
        let deciding = if plan.decides { layers } else { 0 };
        Self {
            focus: (0..layers).map(|_| Mutex::new(env.sort_all())).collect(),
            tests: Mutex::new(env.sort_few()),
            classes: Mutex::new(env.sort_few()),
            pairs: Mutex::new(env.sort_few()),
            ordered: Mutex::new(env.sort_few()),
            languages: Mutex::new(env.sort_few()),
            lists: Mutex::new(env.sort_few()),
            reified: Mutex::new(env.sort_few()),
            unique: Mutex::new(env.sort_few()),
            queried: Mutex::new(env.sort_few()),
            compared: Mutex::new(env.sort_few()),
            closed: Mutex::new(env.sort_few()),
            refused: Mutex::new(env.sort_few()),
            nested: few(env, deciding),
            outcomes: few(env, deciding),
            failing: few(env, deciding),
            results: results.clone(),
            spellings,
        }
    }
    /// The rows of a session so far, which is empty after that.
    pub async fn take<const N: usize>(session: &Shared<N>) -> io::Result<Rows<N>>
    where
        [u64; N]: ColumnRow<N>,
    {
        let mut session = session.lock().await;
        let empty = session.fork();
        Ok(std::mem::replace(&mut *session, empty).finish().await?)
    }
}

/// A focus node, and how often a shape is applied to it. More than once if several values above
/// it are the same node.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Applied {
    pub focus: u64,
    pub times: u64,
}
/// A constraint of a shape in one use, and a focus node.
#[derive(Clone, Copy, Debug)]
pub(super) struct Asked {
    pub shape: ShapeUse,
    /// The place of the constraint.
    pub place: u64,
    pub node: Applied,
}
impl Asked {
    /// Instead of the place of a constraint, for the property shapes of a shape that decides.
    pub const PROPERTY: u64 = u64::MAX;

    /// Whether another one is the same constraint for the same node.
    pub fn is_like(self, other: Self) -> bool {
        let key = |asked: Self| [asked.shape.number(), asked.place, asked.node.focus];
        key(self) == key(other)
    }
}

/// Rows of one worker.
pub(super) struct Found<'p> {
    plan: &'p Plan,
    graph: u64,
    // bounded: about `Output::TOGETHER` rows, as all below.
    pub focus: Vec<(usize, FocusRow)>,
    pub tests: Vec<TestRow>,
    pub classes: Vec<ClassRow>,
    pub pairs: Vec<PairRow>,
    pub ordered: Vec<PairRow>,
    pub languages: Vec<LanguageRow>,
    pub lists: Vec<TestRow>,
    pub reified: Vec<ReifiedRow>,
    pub unique: Vec<UniqueRow>,
    pub queried: Vec<QueriedRow>,
    pub compared: Vec<[u64; 2]>,
    pub closed: Vec<TestRow>,
    pub refused: Vec<RefusedRow>,
    pub nested: Vec<(usize, NestedRow)>,
    outcomes: Vec<(usize, OutcomeRow)>,
    failing: Vec<(usize, FailingRow)>,
    results: Vec<ResultRow>,
}
impl<'p> Found<'p> {
    pub const fn new(plan: &'p Plan, graph: u64) -> Self {
        Self {
            plan,
            graph,
            focus: Vec::new(),
            tests: Vec::new(),
            classes: Vec::new(),
            pairs: Vec::new(),
            ordered: Vec::new(),
            languages: Vec::new(),
            lists: Vec::new(),
            reified: Vec::new(),
            unique: Vec::new(),
            queried: Vec::new(),
            compared: Vec::new(),
            closed: Vec::new(),
            refused: Vec::new(),
            nested: Vec::new(),
            outcomes: Vec::new(),
            failing: Vec::new(),
            results: Vec::new(),
        }
    }
    /// A constraint does not hold. The value is 0 if it is about all values together.
    pub fn violated(&mut self, asked: Asked, value: u64) {
        self.violated_at(asked, 0, value);
    }
    /// The same for a value of a property that is not the path of the shape.
    pub fn violated_at(&mut self, asked: Asked, property: u64, value: u64) {
        self.violated_with(asked, [property, value, 0]);
    }
    /// The same with a message that belongs to this result alone.
    pub fn violated_with(&mut self, asked: Asked, [property, value, message]: [u64; 3]) {
        let Asked { shape, place, node } = asked;
        let Applied { focus, times } = node;
        if shape.reports() {
            let shape = shape.place() as u64;
            let row = [
                shape, place, self.graph, focus, property, value, message, times,
            ];
            self.results.push(row);
        } else if self.plan.shape(shape).matters[place as usize] {
            self.fails(shape, focus);
        }
    }
    fn fails(&mut self, shape: ShapeUse, focus: u64) {
        let row = [shape.number(), focus];
        self.failing.push((self.plan.layer(shape), row));
    }
    /// Make a node a focus node, once however often this is done.
    pub fn focus_on(&mut self, shape: ShapeUse, node: u64) {
        let row = [shape.number(), node, 0];
        self.focus.push((self.plan.layer(shape), row));
    }
    /// Have a shape decide about a node.
    pub fn ask(&mut self, shape: ShapeUse, asked: Asked, member: u64, node: u64) {
        self.focus_on(shape, node);
        self.nest(shape, asked, member, node);
    }
    /// Note who has to know whether a node conforms to a shape.
    pub fn nest(&mut self, shape: ShapeUse, asked: Asked, member: u64, node: u64) {
        let Applied { focus, times } = asked.node;
        let by = asked.shape.number();
        let row = [shape.number(), node, by, asked.place, member, focus, times];
        self.nested.push((self.plan.layer(shape), row));
    }
    /// Whether a value conforms to a member of a constraint, or to a property shape.
    pub fn decided(&mut self, asked: Asked, member: u64, value: u64, conforms: bool) {
        let Asked { shape, place, node } = asked;
        if place == Asked::PROPERTY {
            if !conforms {
                self.fails(shape, node.focus);
            }
            return;
        }
        let members = match &self.plan.shape(shape).checks[place as usize] {
            Check::Members(members) => members,
            Check::List(_) if !conforms => {
                // The result is about the list, and not about its member.
                self.violated(asked, member);
                return;
            }
            Check::Reifiers { .. } if !conforms => {
                // Each node is a result, about the value of the statement.
                self.outcome(asked, value, member, false);
                return;
            }
            _ => return,
        };
        let counts = match members.verdict {
            Verdict::All | Verdict::None => {
                if conforms == matches!(members.verdict, Verdict::None) {
                    self.violated(asked, value);
                }
                false
            }
            Verdict::Any => !conforms,
            Verdict::One => true,
            Verdict::AtLeast(_) | Verdict::AtMost(_) => conforms,
        };
        if counts {
            self.outcome(asked, member, value, conforms);
        }
    }
    /// Keep what has to be counted.
    pub fn outcome(&mut self, asked: Asked, member: u64, value: u64, conforms: bool) {
        let Asked { shape, place, node } = asked;
        let Applied { focus, times } = node;
        let number = shape.number();
        let row = [number, place, focus, value, member, conforms.into(), times];
        self.outcomes.push((self.plan.layer(shape), row));
    }
    /// Hand the rows over if there are many.
    pub async fn hand_over(&mut self, output: &Output) -> io::Result<()> {
        let rows = self.focus.len() + self.tests.len() + self.classes.len() + self.pairs.len();
        let rows = rows + self.ordered.len() + self.languages.len() + self.closed.len();
        let rows = rows + self.nested.len() + self.outcomes.len() + self.failing.len();
        let rows = rows
            + self.reified.len()
            + self.unique.len()
            + self.queried.len()
            + self.compared.len();
        if rows + self.lists.len() + self.refused.len() + self.results.len() < Output::TOGETHER {
            return Ok(());
        }
        self.finish(output).await
    }
    pub async fn finish(&mut self, output: &Output) -> io::Result<()> {
        Self::give_layers(&mut self.focus, &output.focus).await?;
        Self::give_layers(&mut self.nested, &output.nested).await?;
        Self::give_layers(&mut self.outcomes, &output.outcomes).await?;
        Self::give_layers(&mut self.failing, &output.failing).await?;
        Self::give(&mut self.tests, &output.tests).await?;
        Self::give(&mut self.classes, &output.classes).await?;
        Self::give(&mut self.pairs, &output.pairs).await?;
        Self::give(&mut self.ordered, &output.ordered).await?;
        Self::give(&mut self.languages, &output.languages).await?;
        Self::give(&mut self.lists, &output.lists).await?;
        Self::give(&mut self.reified, &output.reified).await?;
        Self::give(&mut self.unique, &output.unique).await?;
        Self::give(&mut self.queried, &output.queried).await?;
        Self::give(&mut self.compared, &output.compared).await?;
        Self::give(&mut self.closed, &output.closed).await?;
        Self::give(&mut self.refused, &output.refused).await?;
        if let Some(spellings) = &output.spellings {
            let terms = self.results.iter_mut().flat_map(|row| {
                let [_, _, _, focus, _, value, ..] = row;
                [focus, value]
            });
            spellings.replace(terms).await?;
        }
        Self::give(&mut self.results, &output.results).await
    }
    async fn give<const N: usize>(rows: &mut Vec<[u64; N]>, to: &Shared<N>) -> io::Result<()>
    where
        [u64; N]: ColumnRow<N>,
    {
        if !rows.is_empty() {
            to.lock().await.extend(rows).await?;
            rows.clear();
        }
        Ok(())
    }
    async fn give_layers<const N: usize>(
        rows: &mut Vec<(usize, [u64; N])>,
        to: &[Shared<N>],
    ) -> io::Result<()>
    where
        [u64; N]: ColumnRow<N>,
    {
        rows.sort_unstable();
        for layer in rows.chunk_by(|(a, _), (b, _)| a == b) {
            let rows: Vec<_> = layer.iter().map(|(_, row)| *row).collect();
            to[layer[0].0].lock().await.extend(&rows).await?;
        }
        rows.clear();
        Ok(())
    }
}
