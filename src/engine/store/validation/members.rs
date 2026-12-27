//! Whether nodes conform to the shapes that constraints and conditions name.
//!
//! The passes from the outermost shapes to the innermost find what is wrong with a node itself. A
//! node also fails if its values do for a nested shape. The rows about where values come from are
//! read backwards for that, without a list of nodes in memory.
use super::{
    Check, Output,
    output::{Applied, Asked, OutcomeRow, Rows},
    pass::{Pass, Range},
    plan::{Members, Verdict},
    shape_use::ShapeUse,
};
use crate::engine::store::tasks::Tasks;
use std::{io, sync::Arc};

/// How many of the shapes a value conforms to, or how many values do.
#[derive(Default)]
struct Tally {
    /// The first four fields of the rows, or three if all values count together.
    group: Option<(Asked, u64)>,
    /// The value that is looked at, whether it conforms, and whether another shape excludes it.
    latest: (u64, bool, bool),
    count: u64,
}
impl Pass {
    /// Go from the innermost shapes to the outermost. Returns the nodes that do not conform, by
    /// the layer of the shape, if they are to be kept.
    pub async fn decide(self: &Arc<Self>, keeps: bool) -> io::Result<Vec<Rows<2>>> {
        // bounded: as deep as shapes are nested.
        let mut kept = Vec::new();
        if !self.plan.decides {
            return Ok(kept);
        }
        for layer in (0..self.plan.layers.len()).rev() {
            let outcomes = Output::take(&self.output.outcomes[layer]).await?;
            let parts = Self::parts(&outcomes, 3).into_iter();
            let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
                self.clone().count(outcomes.clone(), range)
            });
            while tasks.next().await?.is_some() {}
            let nested = Output::take(&self.output.nested[layer]).await?;
            let failing = Output::take(&self.output.failing[layer]).await?;
            if keeps {
                kept.push(failing.clone());
            }
            if nested.is_empty() {
                continue;
            }
            let parts = Self::parts(&nested, 2).into_iter();
            let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
                let (nested, failing) = (nested.clone(), failing.clone());
                self.clone().answer(nested, failing, range)
            });
            while tasks.next().await?.is_some() {}
        }
        kept.reverse();
        Ok(kept)
    }
    /// Tell the shapes that asked which values conform.
    async fn answer(
        self: Arc<Self>,
        nested: Rows<7>,
        failing: Rows<2>,
        range: Range<7>,
    ) -> io::Result<()> {
        let mut found = self.found();
        let mut failing = failing.cursor();
        let mut rows = nested.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[..2] == b[..2]) {
                let node = [rows[0][0], rows[0][1]];
                let next = failing.seek(&node).await?;
                let conforms = next.is_none_or(|rows| rows[0] != node);
                for [_, value, shape, place, member, focus, times] in rows {
                    let asked = Asked {
                        shape: ShapeUse::from_number(*shape),
                        place: *place,
                        node: Applied {
                            focus: *focus,
                            times: *times,
                        },
                    };
                    found.decided(asked, *member, *value, conforms);
                }
                found.hand_over(&self.output).await?;
            }
        }
        found.finish(&self.output).await
    }
    /// Count for the constraints that need more than one answer.
    async fn count(self: Arc<Self>, outcomes: Rows<7>, range: Range<7>) -> io::Result<()> {
        let mut found = self.found();
        let mut tally = Tally::default();
        let mut rows = outcomes.range(range);
        while let Some(rows) = rows.next().await? {
            for row in rows {
                if let Some((asked, value)) = tally.next(&self, row) {
                    found.violated(asked, value);
                }
            }
            found.hand_over(&self.output).await?;
        }
        if let Some((asked, value)) = tally.end(&self) {
            found.violated(asked, value);
        }
        found.finish(&self.output).await
    }
    fn is_about_reifiers(&self, asked: Asked) -> bool {
        let check = &self.plan.shape(asked.shape).checks[asked.place as usize];
        matches!(check, Check::Reifiers { .. })
    }
    fn members(&self, asked: Asked) -> Option<&Members> {
        match &self.plan.shape(asked.shape).checks[asked.place as usize] {
            Check::Members(members) => Some(members),
            _ => None,
        }
    }
}
impl Tally {
    /// Take a row. Returns what the rows before it say, if it belongs to others.
    fn next(&mut self, pass: &Pass, row: &OutcomeRow) -> Option<(Asked, u64)> {
        let [shape, place, focus, value, member, conforms, times] = *row;
        let asked = Asked {
            shape: ShapeUse::from_number(shape),
            place,
            node: Applied { focus, times },
        };
        if pass.is_about_reifiers(asked) {
            // Each row is a result. Those with the same value differ in nothing else.
            if let Some((known, of)) = &mut self.group
                && *of == value
                && known.is_like(asked)
            {
                known.node.times = known.node.times.saturating_add(times);
                return None;
            }
            let before = self.end(pass);
            self.group = Some((asked, value));
            return before;
        }
        let verdict = pass.members(asked)?.verdict;
        let all_together = matches!(verdict, Verdict::AtLeast(_) | Verdict::AtMost(_));
        let of = if all_together { 0 } else { value };
        let is_same = |(known, known_of): (Asked, u64)| known_of == of && known.is_like(asked);
        let is_same = self.group.is_some_and(is_same);
        let before = if is_same { None } else { self.end(pass) };
        self.group = Some((asked, of));
        if all_together {
            if self.latest.0 != value {
                self.settle();
                self.latest.0 = value;
            }
            // The first member is the shape, and the others are its siblings.
            let is_it = conforms != 0;
            self.latest.1 |= is_it && member == 0;
            self.latest.2 |= is_it && member != 0;
        } else {
            self.count += conforms;
            // For `sh:or` there are only those that do not conform.
            self.count += u64::from(matches!(verdict, Verdict::Any));
        }
        before
    }
    const fn settle(&mut self) {
        let (_, conforms, is_excluded) = self.latest;
        self.count += (conforms && !is_excluded) as u64;
        self.latest = (0, false, false);
    }
    /// The constraint, if it does not hold, and the value.
    fn end(&mut self, pass: &Pass) -> Option<(Asked, u64)> {
        self.settle();
        let count = std::mem::take(&mut self.count);
        let (asked, value) = self.group.take()?;
        if pass.is_about_reifiers(asked) {
            return Some((asked, value));
        }
        let members = pass.members(asked)?;
        let holds = match members.verdict {
            // These need no count.
            Verdict::All | Verdict::None => true,
            Verdict::Any => count < members.shapes.len() as u64,
            Verdict::One => count == 1,
            Verdict::AtLeast(least) => least.is_reached_by(count),
            Verdict::AtMost(most) => !most.is_exceeded_by(count),
        };
        (!holds).then_some((asked, value))
    }
}
