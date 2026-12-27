//! `EXISTS`: a query of its own, whose starts are the solutions that ask.
use super::{
    bag::{Bag, Mask},
    evaluation::Evaluation,
    frame::{Frame, Given},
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
    /// Those from outside of the query that no solution has.
    absent: Vec<Slot>,
}
impl Evaluation {
    /// Add a column with whether a pattern has a solution that fits.
    pub async fn ask(&self, frame: &Frame, bag: Bag, exists: &Exists) -> io::Result<Bag> {
        let mentioned = &exists.group.mentioned;
        let bag = frame.provide(&self.env, bag, mentioned).await?;
        // A variable that the query dropped still has its value for the patterns.
        let given = mentioned & &frame.given;
        let (bag, outside) = self.with_outside(frame, bag, &given).await?;
        let mut asked = Asked {
            columns: mentioned.iter().copied().filter(|s| bag.has(*s)).collect(),
            open: Vec::new(),
            absent: given.iter().copied().filter(|s| !bag.has(*s)).collect(),
        };
        let open = asked.columns.iter().copied();
        asked.open = open.filter(|slot| !bag.certain.contains(slot)).collect();
        let mut keys = asked.columns.clone();
        keys.extend(outside.iter().map(|(_, column)| *column));

        // Solutions that are the same for the pattern are next to each other, and ask once.
        let sorted = bag.sorted(&self.env, &keys).await?;
        let contexts = self.contexts(&sorted, &keys).await?;
        let mut answered = RowSession::distinct(&self.env, 1);
        for mask in contexts.masks(&asked.open).await? {
            let inner = self
                .context(frame, &contexts, &asked, &outside, mask)
                .await?;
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
    /// Columns for the values that variables have outside, where some solutions lack them.
    async fn with_outside(
        &self,
        frame: &Frame,
        bag: Bag,
        given: &Slots,
    ) -> io::Result<(Bag, Vec<(Slot, Slot)>)> {
        let varying = given.iter().filter(|slot| frame.varies(**slot));
        let lacking: Slots = varying
            .filter(|slot| !bag.certain.contains(slot))
            .copied()
            .collect();
        if lacking.is_empty() {
            return Ok((bag, Vec::new()));
        }
        let bag = frame.with_outside(&self.env, &bag, &lacking).await?;
        // bounded: by the text of one query.
        let outside = lacking
            .iter()
            .filter_map(|slot| Some((*slot, slot.outside()?)));
        Ok((bag, outside.collect()))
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
        outside: &[(Slot, Slot)],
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
        let mut inner = Vec::new();
        for column in &mut starts.columns {
            let own = outside.iter().find(|(_, own)| own == column);
            if let Some((slot, _)) = own {
                if asked.absent.contains(slot) || lacks(slot) {
                    *column = *slot;
                    inner.push((*slot, Given::Patterns, None));
                }
            } else if lacks(column) {
                // Inside it is a variable like any other.
                if let Some(value) = frame.fixed.get(column) {
                    inner.push((*column, Given::Patterns, Some(*value)));
                }
                *column = column.outside().unwrap_or(*column);
            } else if matches!(column, Slot::Variable(_)) {
                inner.push((*column, Given::Groups, frame.fixed.get(column).copied()));
            }
        }
        for slot in &asked.absent {
            if let Some(value) = frame.fixed.get(slot) {
                inner.push((*slot, Given::Patterns, Some(*value)));
            }
        }
        let mut frame = Frame::new(starts);
        for (slot, given, fixed) in inner {
            frame.give(slot, given, fixed);
        }
        Ok(Arc::new(frame))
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
