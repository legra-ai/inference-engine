use super::{
    bag::{Bag, Source},
    evaluation::Evaluation,
    frame::Frame,
    plan_construct::Naming,
    rows::RowSession,
    slot::Slot,
};
use crate::engine::id::Id;
use rdf_structural_model::{Literal, Term};
use std::{collections::BTreeMap, io};

impl Evaluation {
    /// Add columns with what tells solutions apart, unless they are there.
    pub async fn with_naming(&self, frame: &Frame, bag: Bag, naming: &Naming) -> io::Result<Bag> {
        if bag.has(naming.number) {
            return Ok(bag);
        }
        let mut bag = bag;
        if !naming.columns.is_empty() {
            let certain = bag.certain.clone();
            bag = frame.with_outside(&self.env, &bag, &naming.columns).await?;
            bag.certain = certain;
        }
        let first = [Slot::Start].into_iter().chain(naming.variables.clone());
        // bounded: by the text of one query, as all columns here.
        let first: Vec<_> = first.filter(|slot| bag.has(*slot)).collect();
        let bag = bag.sorted(&self.env, &first).await?;
        self.numbered_among_equals(&bag, first.len(), naming.number)
            .await
    }
    /// Add a column with the place of a solution among those with the same first columns. It has
    /// no value for the first one.
    async fn numbered_among_equals(&self, bag: &Bag, key: usize, slot: Slot) -> io::Result<Bag> {
        let mut columns = bag.columns.clone();
        columns.push(slot);
        let mut sources = bag.sources(&bag.columns);
        sources.push(Source::Right(0));
        let mut session = RowSession::new(&self.env, columns.len());
        // bounded: one row.
        let mut last: Option<Vec<u64>> = None;
        let mut place = 0_u64;
        let size = self.env.budget.texts().max(1);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for part in block.parts(size) {
                // bounded: one for each of these rows, as their terms.
                let mut places = Vec::with_capacity(part.len());
                for row in part.rows() {
                    if last.as_deref() == Some(&row[..key]) {
                        place += 1;
                    } else {
                        last = Some(row[..key].to_vec());
                        place = 0;
                    }
                    places.push(place);
                }
                let numbers = self.numbers(&places).await?;
                for (row, place) in part.rows().zip(places) {
                    let number = numbers.get(&place).copied().unwrap_or(0);
                    session.push(sources.iter().map(|source| source.of(row, &[number])));
                }
                session.settle().await?;
            }
        }
        let mut numbered = Bag::finish(session, columns).await?;
        numbered.certain.clone_from(&bag.certain);
        Ok(numbered)
    }
    /// Terms for some places after the first one.
    async fn numbers(&self, places: &[u64]) -> io::Result<BTreeMap<u64, u64>> {
        // bounded: as the places.
        let mut different: Vec<_> = places.iter().copied().filter(|place| *place > 0).collect();
        different.sort_unstable();
        different.dedup();
        let terms = different.iter().map(u64::to_string);
        let terms: Vec<_> = terms
            .map(|text| Term::Literal(Literal::string(text)))
            .collect();
        let ids = self.calculator.enter(terms.iter()).await?;
        let ids = ids.into_iter().map(Id::number);
        Ok(different.into_iter().zip(ids).collect())
    }
}
