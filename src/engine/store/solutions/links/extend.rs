use super::super::{
    bag::Bag,
    evaluation::Evaluation,
    frame::Frame,
    join::Join,
    plan::Link,
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::{io, pin::Pin};

type Extended<'f> = Pin<Box<dyn Future<Output = io::Result<Bag>> + Send + 'f>>;

impl Evaluation {
    /// Join solutions with a basic graph pattern.
    pub async fn links(
        &self,
        frame: &Frame,
        before: Bag,
        links: &[Link],
        needed: &Slots,
    ) -> io::Result<Bag> {
        let slots = Link::slots(links);
        let links: Vec<_> = links.iter().collect();
        // bounded: by the text of one query, as all of these.
        let varying: Slots = slots.iter().copied().filter(|s| frame.varies(*s)).collect();
        let mut found = if before.is_one() {
            let seed = self.seed(frame, &varying).await?;
            self.extend(frame, seed, links, needed.clone()).await?
        } else if self.can_extend(&before, &slots, &varying) {
            let before = frame.provide(&self.env, before, &varying).await?;
            self.extend(frame, before, links, needed.clone()).await?
        } else {
            let seed = self.seed(frame, &varying).await?;
            let wanted = needed | &before.slots();
            let mut found = self.extend(frame, seed, links, wanted).await?;
            found.certain.extend(&frame.given);
            self.join(frame, &before, &found, needed).inner().await?
        };
        // The pattern has all values from outside, also those that it does not mention.
        if found.is_open(&frame.given) {
            let is_whole =
                |slot: Slot| !frame.given.contains(&slot) || found.certain.contains(&slot);
            let columns = Bag::arranged(found.columns.iter().copied(), is_whole, &[]);
            let session = RowSession::new(&self.env, columns.len());
            found = found.copied(session, columns, |_| true).await?;
        }
        found.certain.extend(&frame.given);
        Ok(found)
    }
    /// Whether looking up what fits each solution finds the same as a join, and does not take
    /// all pairs of a solution and a start.
    fn can_extend(&self, before: &Bag, slots: &Slots, varying: &Slots) -> bool {
        let has_start = before.has(Slot::Start);
        let is_known = |slot: &Slot| before.has(*slot) || varying.contains(slot);
        let mut shared = slots.iter().filter(|slot| is_known(slot)).peekable();
        shared.peek().is_some()
            && shared.all(|slot| before.certain.contains(slot))
            && (has_start || varying.iter().all(|slot| before.has(*slot)))
    }
    /// The starts with some of their values, or one solution for all of them.
    async fn seed(&self, frame: &Frame, values: &Slots) -> io::Result<Bag> {
        let one = Bag::one(&self.env).await?;
        match values.is_empty() {
            true => Ok(one),
            false => frame.join_starts(&self.env, &one, values, &[]).await,
        }
    }
    /// Give solutions the variables of some links. Those that are there have values.
    // The calls are nested as deep as alternatives in a path, and by the parts that have
    // nothing in common.
    pub(super) fn extend<'f>(
        &'f self,
        frame: &'f Frame,
        mut rows: Bag,
        mut links: Vec<&'f Link>,
        needed: Slots,
    ) -> Extended<'f> {
        Box::pin(async move {
            while let Some((place, is_apart)) = self.next_link(frame, &links, &rows.slots()) {
                if is_apart && !rows.columns.is_empty() {
                    return self.beside_others(frame, rows, links, &needed).await;
                }
                let link = links.remove(place);
                let mut wanted = needed.clone();
                wanted.append(&mut Link::slots(links.iter().copied()));
                let mut bound = rows.slots();
                bound.append(&mut Link::slots([link]));
                let next = self.next_link(frame, &links, &bound);
                let first = next.map(|(next, _)| self.looked_up(frame, links[next], &bound));
                let first = first.unwrap_or_default();
                rows = match link {
                    Link::Triple(nodes) => {
                        let found = self.statements(frame, &rows, *nodes, &wanted, &first);
                        found.await?
                    }
                    Link::Alternatives(parts) => {
                        self.alternatives(frame, &rows, parts, &wanted).await?
                    }
                    Link::Walk { from, path, to } => {
                        let found = self.walked(frame, &rows, [*from, *to], path).await?;
                        self.combined(frame, &rows, &found, &wanted, &first).await?
                    }
                    Link::Quoted(term, nodes) => {
                        let found = self.quoted(frame, &rows, *term, *nodes).await?;
                        self.combined(frame, &rows, &found, &wanted, &first).await?
                    }
                };
            }
            Ok(rows)
        })
    }
    /// Links that have nothing in common with the solutions so far get solutions of their own.
    /// They can have it later, by the parts of a triple term.
    async fn beside_others(
        &self,
        frame: &Frame,
        rows: Bag,
        links: Vec<&Link>,
        needed: &Slots,
    ) -> io::Result<Bag> {
        let one = Bag::one(&self.env).await?;
        let wanted = needed | &rows.slots();
        let others = self.extend(frame, one, links, wanted).await?;
        self.combined(frame, &rows, &others, needed, &[]).await
    }
    /// Join solutions with others whose values from outside were found in the data.
    async fn combined(
        &self,
        frame: &Frame,
        rows: &Bag,
        others: &Bag,
        wanted: &Slots,
        first: &[Slot],
    ) -> io::Result<Bag> {
        let columns = others.columns.iter().copied();
        let on: Vec<_> = columns.filter(|slot| frame.given.contains(slot)).collect();
        let join = Join {
            on: &on,
            first,
            ..self.join(frame, rows, others, wanted)
        };
        join.inner().await
    }
    async fn alternatives(
        &self,
        frame: &Frame,
        rows: &Bag,
        parts: &[Vec<Link>],
        wanted: &Slots,
    ) -> io::Result<Bag> {
        // bounded: by the text of one query.
        let mut found = Vec::with_capacity(parts.len());
        for part in parts {
            let part = part.iter().collect();
            found.push(
                self.extend(frame, rows.clone(), part, wanted.clone())
                    .await?,
            );
        }
        let columns = found.iter().flat_map(|part| part.columns.iter().copied());
        let columns = Bag::arranged(columns, |_| true, &[]);
        let mut session = RowSession::new(&self.env, columns.len());
        for part in &found {
            let sources = part.sources(&columns);
            part.copy_to(&mut session, &sources, |_| true).await?;
        }
        let mut all = Bag::finish(session, columns).await?;
        all.certain.extend(&rows.certain);
        Ok(all)
    }
}
