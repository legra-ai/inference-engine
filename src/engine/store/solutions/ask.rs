//! `EXISTS`: a query of its own, whose starts are the solutions that ask.
use super::{
    bag::{Bag, Mask},
    evaluation::Evaluation,
    frame::Frame,
    plan::{Exists, Group},
    rows::{RowSession, Rows},
    slot::{Slot, Slots},
};
use std::{io, sync::Arc};

/// Which variables of a pattern the solutions around it have.
struct Asked {
    /// The variables that make a difference to the pattern.
    // bounded: by the text of one query, as below.
    columns: Vec<Slot>,
    /// Those that only some solutions have.
    open: Vec<Slot>,
}
impl Evaluation {
    /// Add a column with whether a pattern has a solution that fits.
    pub async fn ask(&self, frame: &Frame, bag: Bag, exists: &Exists) -> io::Result<Bag> {
        let mentioned = &exists.group.mentioned;
        let bag = frame.provide(&self.env, bag, mentioned).await?;
        let mut asked = Asked {
            columns: mentioned.iter().copied().filter(|s| bag.has(*s)).collect(),
            open: Vec::new(),
        };
        let open = asked.columns.iter().copied();
        asked.open = open.filter(|slot| !bag.certain.contains(slot)).collect();
        let keys = &asked.columns;

        // Solutions that are the same for the pattern are next to each other, and ask once.
        let sorted = bag.sorted(&self.env, keys).await?;
        let contexts = self.contexts(&sorted, keys).await?;
        let mut answered = RowSession::distinct(&self.env, 1);
        for mask in contexts.masks(&asked.open).await? {
            let inner = self.context(frame, &contexts, &asked, mask).await?;
            let found = self.answered(&inner, &exists.group).await?;
            let sources = found.sources(&[Slot::Start]);
            found.copy_to(&mut answered, &sources, |_| true).await?;
        }
        let answered = answered.finish().await?;
        self.answer(&sorted, keys.len(), &answered, exists.answer)
            .await
    }
    /// The starts for which a pattern has a solution, once each.
    pub async fn answered(&self, frame: &Arc<Frame>, group: &Arc<Group>) -> io::Result<Bag> {
        let found = self.group(frame, group, Slots::new()).await?;
        self.answers(frame, &found).await
    }
    /// The starts that have some of these solutions, once each.
    pub async fn answers(&self, frame: &Frame, found: &Bag) -> io::Result<Bag> {
        if found.has(Slot::Start) {
            return found.distinct(&self.env, vec![Slot::Start]).await;
        }
        // The same for all of them.
        let session = RowSession::distinct(&self.env, 1);
        let is_answered = !found.rows.is_empty();
        let columns = vec![Slot::Start];
        frame.starts.copied(session, columns, |_| is_answered).await
    }
    /// The different values of some columns that the rows start with, with their places.
    async fn contexts(&self, sorted: &Bag, keys: &[Slot]) -> io::Result<Bag> {
        let mut columns = vec![Slot::Start];
        columns.extend(keys);
        let mut session = RowSession::new(&self.env, columns.len());
        // bounded: one row.
        let mut last: Option<Vec<u64>> = None;
        let mut place = 0;
        let mut rows = sorted.rows.cursor();
        while let Some(block) = rows.next().await? {
            for (key, _) in block.groups(keys.len()) {
                if last.as_deref() != Some(key) {
                    last = Some(key.to_vec());
                    session.push([place].into_iter().chain(key.iter().copied()));
                    place += 1;
                }
            }
            session.settle().await?;
        }
        Bag::finish(session, columns).await
    }
    /// The frame for the solutions with the same variables bound.
    async fn context(
        &self,
        frame: &Frame,
        contexts: &Bag,
        asked: &Asked,
        mask: Mask,
    ) -> io::Result<Arc<Frame>> {
        let lacks = |slot: &Slot| {
            let mut open = asked.open.iter().enumerate();
            open.any(|(bit, one)| one == slot && !mask.has(bit))
        };
        let places = contexts.places(&asked.open);
        let session = RowSession::new(&self.env, contexts.columns.len());
        let keep = |row: &[u64]| Mask::of(row, &places) == mask;
        let mut starts = contexts
            .copied(session, contexts.columns.clone(), keep)
            .await?;
        // bounded: by the text of one query.
        let mut given = Vec::new();
        for column in &mut starts.columns {
            if lacks(column) {
                // Inside it is a variable like any other.
                *column = column.outside().unwrap_or(*column);
            } else if matches!(column, Slot::Variable(_)) {
                given.push(*column);
            }
        }
        let mut inner = Frame::new(starts);
        for slot in given {
            inner.give(slot, frame.fixed.get(&slot).copied());
        }
        Ok(Arc::new(inner))
    }
    /// Add the answers to rows that are sorted by what they ask.
    async fn answer(
        &self,
        sorted: &Bag,
        keys: usize,
        answered: &Rows,
        answer: Slot,
    ) -> io::Result<Bag> {
        let mut columns = sorted.columns.clone();
        columns.push(answer);
        let mut session = RowSession::new(&self.env, columns.len());
        let mut answers = answered.cursor();
        // bounded: one row.
        let mut last: Option<Vec<u64>> = None;
        let (mut place, mut is_answered) = (0, false);
        let mut rows = sorted.rows.cursor();
        while let Some(block) = rows.next().await? {
            for (key, group) in block.groups(keys) {
                if last.as_deref() != Some(key) {
                    last = Some(key.to_vec());
                    let next = answers.seek(&[place]).await?;
                    is_answered = next.is_some_and(|next| next.starting_with(&[place]) > 0);
                    place += 1;
                }
                for row in group.rows() {
                    let row = &row[..columns.len() - 1];
                    let answer = u64::from(is_answered);
                    session.push(row.iter().copied().chain([answer]));
                }
                session.settle().await?;
            }
        }
        let mut bag = Bag::finish(session, columns).await?;
        bag.certain.clone_from(&sorted.certain);
        Ok(bag)
    }
}
