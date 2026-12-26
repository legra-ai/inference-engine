//! The constraints about the values of two paths.
use super::{
    Check, Output,
    output::{Applied, Asked, Found, PairRow, Rows},
    pass::{Pass, Range},
    plan::ShapeUse,
};
use crate::{
    engine::{
        id::Id,
        rdf::TermSyntax,
        store::{
            tasks::Tasks,
            texts::{TextReader, Texts},
        },
    },
    shacl::OrderedValue,
};
use rdf_structural_model::Term;
use std::{cmp::Ordering, io, sync::Arc};

impl Pass {
    fn asked([shape, place, focus, _, _, times]: PairRow) -> Asked {
        Asked {
            shape: ShapeUse::from_number(shape),
            place,
            node: Applied { focus, times },
        }
    }
    /// Find the values that only one path has, or both.
    pub async fn compare_sets(self: &Arc<Self>) -> io::Result<()> {
        let pairs = Output::take(&self.output.pairs).await?;
        let parts = Self::parts(&pairs, 4).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone().compare_sets_of(pairs.clone(), range)
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn compare_sets_of(self: Arc<Self>, pairs: Rows<6>, range: Range<6>) -> io::Result<()> {
        let mut found = self.found();
        let mut waiting: Option<PairRow> = None;
        let mut rows = pairs.range(range);
        while let Some(rows) = rows.next().await? {
            for row in rows {
                match waiting.take() {
                    Some(before) if before[..4] == row[..4] => {
                        self.settle(before, true, &mut found)
                    }
                    before => {
                        if let Some(before) = before {
                            self.settle(before, false, &mut found);
                        }
                        waiting = Some(*row);
                    }
                }
            }
            found.hand_over(&self.output).await?;
        }
        if let Some(before) = waiting {
            self.settle(before, false, &mut found);
        }
        found.finish(&self.output).await
    }
    fn settle(&self, row: PairRow, is_in_both: bool, found: &mut Found<'_>) {
        let asked = Self::asked(row);
        let check = &self.plan.shape(asked.shape).checks[asked.place as usize];
        let is_violated = match check {
            Check::Disjoint => is_in_both,
            Check::SubsetOf => !is_in_both && row[4] == 0,
            _ => !is_in_both,
        };
        if is_violated {
            found.violated(asked, row[3]);
        }
    }
    /// Find the values that are not less than all of the other path.
    pub async fn compare_order(self: &Arc<Self>, texts: &Arc<Texts>) -> io::Result<()> {
        let values = Output::take(&self.output.ordered).await?;
        let parts = Self::parts(&values, 3).into_iter();
        let mut tasks = Tasks::new(self.env.budget.workers(), parts, |range| {
            self.clone()
                .compare_order_of(values.clone(), range, texts.clone())
        });
        while tasks.next().await?.is_some() {}
        Ok(())
    }
    async fn compare_order_of(
        self: Arc<Self>,
        values: Rows<6>,
        range: Range<6>,
        texts: Arc<Texts>,
    ) -> io::Result<()> {
        let mut found = self.found();
        let mut reader = ValueReader::new(&texts);
        let mut others = ValueReader::new(&texts);
        let mut left = Left::default();
        let mut rows = values.range(range);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunks(self.env.budget.texts()) {
                reader.expect(rows).await?;
                for row in rows {
                    if left.is_of_others(row) {
                        left.report(&mut found);
                    }
                    let value = reader.read(row[4]).await?;
                    if row[3] == 1 {
                        left.compare(&self, value.as_ref());
                        continue;
                    }
                    if left.values.len() == Left::MOST {
                        // Those of the other path come later, and are read again for the rest.
                        left.compare_all(&self, &values, &mut others).await?;
                        left.report(&mut found);
                    }
                    left.add(*row, value);
                }
                found.hand_over(&self.output).await?;
            }
        }
        left.report(&mut found);
        found.finish(&self.output).await
    }
}
/// Reads values that may have an order.
struct ValueReader {
    texts: TextReader,
    syntax: TermSyntax,
    // bounded: the longest term.
    text: Vec<u8>,
}
impl ValueReader {
    fn new(texts: &Arc<Texts>) -> Self {
        Self {
            texts: TextReader::new(texts),
            syntax: TermSyntax::new(),
            text: Vec::new(),
        }
    }
    async fn expect(&mut self, rows: &[PairRow]) -> io::Result<()> {
        let values = rows.iter().map(|row| Id::from_number(row[4]));
        let literals = values.filter(|value| value.class().is_literal());
        self.texts.fetch(literals).await
    }
    async fn read(&mut self, value: u64) -> io::Result<Option<OrderedValue>> {
        let value = Id::from_number(value);
        if !value.class().is_literal() {
            return Ok(None);
        }
        self.text.clear();
        let text = self.texts.get(value).await?;
        self.text.extend_from_slice(text.as_bytes());
        Ok(match self.syntax.term(&mut self.text)? {
            Term::Literal(literal) => OrderedValue::of(&literal),
            _ => None,
        })
    }
}
/// Some values of one focus node, and with how many of the other path each is in order.
#[derive(Default)]
struct Left {
    // bounded: `Left::MOST`.
    values: Vec<Compared>,
}
struct Compared {
    row: PairRow,
    /// `None` if nothing can be compared with it.
    value: Option<OrderedValue>,
    /// The values of the other path that are not greater.
    failing: u64,
}
impl Left {
    const MOST: usize = 1024;

    fn is_of_others(&self, row: &PairRow) -> bool {
        let first = self.values.first();
        first.is_some_and(|known| known.row[..3] != row[..3])
    }
    fn add(&mut self, row: PairRow, value: Option<OrderedValue>) {
        self.values.push(Compared {
            row,
            value,
            failing: 0,
        });
    }
    fn compare(&mut self, pass: &Pass, other: Option<&OrderedValue>) {
        let Some(first) = self.values.first() else {
            return;
        };
        let asked = Pass::asked(first.row);
        let check = &pass.plan.shape(asked.shape).checks[asked.place as usize];
        let or_equal = matches!(check, Check::Less { or_equal: true });
        for left in &mut self.values {
            let order = left.value.as_ref().zip(other);
            let holds = match order.and_then(|(value, other)| value.compare(other)) {
                Some(Ordering::Less) => true,
                Some(Ordering::Equal) => or_equal,
                Some(Ordering::Greater) | None => false,
            };
            left.failing += u64::from(!holds);
        }
    }
    /// Compare with every value of the other path.
    async fn compare_all(
        &mut self,
        pass: &Pass,
        values: &Rows<6>,
        reader: &mut ValueReader,
    ) -> io::Result<()> {
        let Some([shape, place, focus, ..]) = self.values.first().map(|first| first.row) else {
            return Ok(());
        };
        let mut rows = values.range([shape, place, focus, 1, 0, 0]..[shape, place, focus, 2, 0, 0]);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunks(pass.env.budget.texts()) {
                reader.expect(rows).await?;
                for row in rows {
                    let other = reader.read(row[4]).await?;
                    self.compare(pass, other.as_ref());
                }
            }
        }
        Ok(())
    }
    /// Each other value that is not greater is a result of its own.
    fn report(&mut self, found: &mut Found<'_>) {
        for left in self.values.drain(..).filter(|left| left.failing > 0) {
            let mut asked = Pass::asked(left.row);
            asked.node.times = asked.node.times.saturating_mul(left.failing);
            found.violated(asked, left.row[4]);
        }
    }
}
