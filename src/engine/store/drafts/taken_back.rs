//! Takes facts back that are no result, with their annotations.
//!
//! The annotations of a fact are the statements about its reifiers. Each step sorts rows and
//! reads them next to others in the same order, so memory does not grow with the graph.
use super::super::{
    Env, Handle,
    equality::Classes,
    key::{Key, KeyRange, Order},
    run::{KeySession, Keys},
};
use crate::{
    engine::{
        id::{Id, TermClass},
        named_term::NamedTerm,
    },
    reasoning::RuleConstant,
};
use rdf_structural_model::Literal;
use sort_governor::ColumnRun;
use std::{io, sync::Arc};

type Rows<const N: usize> = ColumnRun<[u64; N], N, Env>;

const REIFIES: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies";
const TEMPORARY: &str = "http://www.w3.org/ns/shacl#tempTriple";
const BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";

/// What rules concluded, while some of it is taken back.
pub(super) struct TakingBack<'a> {
    pub env: &'a Arc<Env>,
    pub handle: &'a Handle,
    /// The representatives that terms have now. The facts can have earlier names.
    pub classes: Option<&'a Classes>,
    pub facts: Keys,
    /// Conclusions that no graph with a model has. A rule can have marked them, too.
    pub refused: Keys,
}
impl TakingBack<'_> {
    /// Give terms the names of now.
    async fn rename(&self, terms: &mut [u64]) -> io::Result<()> {
        match self.classes {
            Some(classes) => classes.rename_all(terms).await,
            None => Ok(()),
        }
    }
    async fn name(&self, term: Id) -> io::Result<u64> {
        let mut term = [term.number()];
        self.rename(&mut term).await?;
        Ok(term[0])
    }
    /// Each fact with the names of now, and then as it was concluded. The fields are predicate,
    /// object and subject.
    async fn named(&self, facts: &Keys) -> io::Result<Rows<6>> {
        let mut named = self.env.sort();
        let mut rows = facts.cursor();
        while let Some(keys) = rows.next().await? {
            // bounded: one block of rows, as the other one.
            let concluded: Vec<_> = keys.iter().map(|key| key.fields()).collect();
            let mut terms = concluded.as_flattened().to_vec();
            self.rename(&mut terms).await?;
            let (terms, _) = terms.as_chunks::<3>();
            let both = terms.iter().zip(&concluded);
            let both = both.map(|([p, o, s], [q, r, t])| [*p, *o, *s, *q, *r, *t]);
            named.extend(&both.collect::<Vec<_>>()).await?;
        }
        Ok(named.finish().await?)
    }
    /// Some fields of rows, sorted. `None` leaves a row out.
    async fn select<const N: usize, const M: usize>(
        &self,
        rows: &Rows<N>,
        field: impl Fn(&[u64; N]) -> Option<[u64; M]>,
    ) -> io::Result<Rows<M>> {
        let mut selected = self.env.sort();
        let mut rows = rows.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let rows: Vec<_> = rows.iter().filter_map(&field).collect();
            selected.extend(&rows).await?;
        }
        Ok(selected.finish().await?)
    }
    /// The last fields of the rows whose first ones are among `wanted`.
    async fn matching<const N: usize, const K: usize, const M: usize>(
        &self,
        rows: &Rows<N>,
        wanted: &Rows<K>,
    ) -> io::Result<Rows<M>> {
        let mut found = self.env.sort();
        let mut wanted = wanted.cursor();
        let mut rows = rows.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut some = Vec::new();
            for row in rows {
                let start = row.first_chunk::<K>().expect("a row has more fields");
                // Both are in the same order.
                let next = wanted.seek(start).await?;
                if next.is_some_and(|next| next[0] == *start) {
                    some.push(*row.last_chunk::<M>().expect("a row has more fields"));
                }
            }
            found.extend(&some).await?;
        }
        Ok(found.finish().await?)
    }

    /// Each fact that has a reifier among the conclusions, and the reifier: predicate, object,
    /// subject and reifier.
    async fn reified(&self, named: &Rows<6>) -> io::Result<Rows<4>> {
        let reifies = self.name(self.handle.resolve_iri(REIFIES).await?).await?;
        let lexicon = &self.handle.0.lexicon;
        let most = self.env.budget.texts();
        let mut reified = self.env.sort();
        let mut rows = named.range([reifies, 0, 0, 0, 0, 0]..[reifies + 1, 0, 0, 0, 0, 0]);
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunks(most) {
                // bounded: the texts that the budget has room for, as all below.
                let pairs = rows.iter().map(|[_, term, reifier, ..]| [*term, *reifier]);
                let mut pairs: Vec<_> = pairs.collect();
                pairs.dedup();
                let mut terms: Vec<_> = pairs.iter().map(|[t, _]| Id::from_number(*t)).collect();
                terms.dedup();
                terms.retain(|term| term.class() == TermClass::Triple);
                let components = lexicon.components_of(&terms).await?;
                let components = components.iter().map(|triple| {
                    let [p, o, s] = Key::new(Order::Pos, *triple).fields();
                    [p, o, s]
                });
                let mut components: Vec<_> = components.collect::<Vec<_>>().as_flattened().to_vec();
                self.rename(&mut components).await?;
                let (components, _) = components.as_chunks::<3>();
                let mut found = Vec::with_capacity(pairs.len());
                for [term, reifier] in pairs {
                    let place = terms.binary_search(&Id::from_number(term));
                    if let Ok(place) = place {
                        let [p, o, s] = components[place];
                        found.push([p, o, s, reifier]);
                    }
                }
                reified.extend(&found).await?;
            }
        }
        Ok(reified.finish().await?)
    }
    /// Leave out the conclusions among `triples`, and what is said about their reifiers.
    async fn forget(
        &mut self,
        named: &Rows<6>,
        triples: &Rows<3>,
        reified: &Rows<4>,
    ) -> io::Result<()> {
        let reifiers: Rows<1> = self.matching(reified, triples).await?;
        let by_subject = |row: &[u64; 6]| Some([row[2], row[3], row[4], row[5]]);
        let by_subject: Rows<4> = self.select(named, by_subject).await?;
        let mut gone: KeySession = self.env.sort();
        let some = [
            self.matching::<6, 3, 3>(named, triples).await?,
            self.matching::<4, 1, 3>(&by_subject, &reifiers).await?,
        ];
        for rows in some {
            let mut rows = rows.cursor();
            while let Some(rows) = rows.next().await? {
                // bounded: one block of rows.
                let keys: Vec<_> = rows.iter().map(|fields| Key::pack(*fields)).collect();
                gone.extend(&keys).await?;
            }
        }
        let gone = gone.finish().await?;
        for conclusions in [&mut self.facts, &mut self.refused] {
            let mut left = self.env.sort().without(gone.clone());
            left.push_run(conclusions.clone());
            *conclusions = left.finish().await?;
        }
        Ok(())
    }
    /// Some expected facts are gone, but for those that a rule concluded as well.
    pub async fn forget_expected(&mut self, expected: &Keys) -> io::Result<()> {
        let named = self.named(&self.facts).await?;
        let reified = self.reified(&named).await?;
        if reified.is_empty() {
            return Ok(());
        }
        let triple = |[p, o, s, ..]: &[u64; 6]| Some([*p, *o, *s]);
        let concluded: Rows<3> = self.select(&named, triple).await?;
        let expected: Rows<3> = self.select(&self.named(expected).await?, triple).await?;
        let mut gone = self.env.sort().without(concluded);
        gone.push_run(expected);
        let gone = gone.finish().await?;
        self.forget(&named, &gone, &reified).await
    }
    /// Take back each conclusion that has a reifier with `sh:tempTriple true`. All of them are
    /// found before one is gone, as several can have the same reifier.
    pub async fn forget_temporary(&mut self) -> io::Result<()> {
        let predicate = self.name(self.handle.resolve_iri(TEMPORARY).await?).await?;
        if self.classes.is_none() && self.has_none_with(predicate).await? {
            return Ok(());
        }
        let datatype = BOOLEAN.parse().expect("the datatype is an IRI");
        let yes = Literal::typed("true", datatype).expect("the datatype has no language");
        let yes = NamedTerm::new(&RuleConstant::Literal(yes))?;
        let yes = yes.encoded(self.handle.0.lexicon.limits())?;
        let yes = self.name(self.handle.resolve(yes).await?).await?;
        let mut named = self.env.sort();
        for conclusions in [&self.facts, &self.refused] {
            named.push_run(self.named(conclusions).await?);
        }
        let named = named.finish().await?;
        let marked = |[p, o, s, ..]: &[u64; 6]| ([*p, *o] == [predicate, yes]).then_some([*s]);
        let marked: Rows<1> = self.select(&named, marked).await?;
        if marked.is_empty() {
            return Ok(());
        }
        let reified = self.reified(&named).await?;
        let by_reifier = |[p, o, s, reifier]: &[u64; 4]| Some([*reifier, *p, *o, *s]);
        let by_reifier: Rows<4> = self.select(&reified, by_reifier).await?;
        let marked: Rows<3> = self.matching(&by_reifier, &marked).await?;
        // Only a conclusion can be temporary, and not what the input states.
        let same = |[p, o, s, ..]: &[u64; 6]| Some([*p, *o, *s, *p, *o, *s]);
        let concluded: Rows<6> = self.select(&named, same).await?;
        let temporary: Rows<3> = self.matching(&concluded, &marked).await?;
        self.forget(&named, &temporary, &reified).await
    }
    async fn has_none_with(&self, predicate: u64) -> io::Result<bool> {
        let mut rows = self.facts.range(KeyRange::prefix(&[predicate]));
        Ok(rows.fill().await?.is_none())
    }
}
