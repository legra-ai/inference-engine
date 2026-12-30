//! Finds the literals that write one value in several ways.
use super::{
    super::{
        Env, Handle, derive::Bounds, graph::Graph, key::Key, lexicon::MemberRow, named::Named,
        relation::View, run::Keys, tasks::Tasks,
    },
    Pairs,
    values::Values,
};
use crate::engine::id::{CLASS_BITS, Id, TermClass};
use rdf_reasoning::{
    Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype, RdfValueSpace,
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{io, ops::Bound, sync::Arc};

/// The hash of a value, and a literal with it.
type HashedRow = [u64; 2];
type Hashed = ColumnRun<HashedRow, 2, Env>;
type Part = (Bound<[u64; 2]>, Bound<[u64; 2]>);

/// The values of the input that several literals have.
pub(in crate::engine::store) struct Spelled {
    /// Each literal that is not the only one with its value, and the first of these, which
    /// is there with itself.
    pub(super) literals: Pairs,
    /// How many values the first search found. It comes before the rules, so what these
    /// calculate does not count.
    pub values: u64,
    /// The hash of each value that was compared, with its literals.
    pub(super) hashed: Hashed,
    /// The datatypes of these literals.
    pub(super) datatypes: RdfMappedDatatypeSet,
    /// Terms from this place in the dictionary on were not looked at.
    pub(super) end: u64,
}
/// Compares the literals of the input by their values.
///
/// A hash of each value is sorted, and only literals with the same hash are compared. So
/// it takes one pass over the literals, whatever their number, and no table in memory.
#[derive(Clone)]
pub(super) struct Spellings {
    handle: Handle,
    /// Applied to each hash.
    fold: fn(u64) -> u64,
}
impl Spellings {
    /// Rows that one task reads.
    const PART: u64 = 16 * 1024;

    pub fn new(handle: &Handle) -> Self {
        Self {
            handle: handle.clone(),
            fold: |hash| hash,
        }
    }
    #[cfg(test)]
    pub fn with_fold(self, fold: fn(u64) -> u64) -> Self {
        Self { fold, ..self }
    }
    fn env(&self) -> &Arc<Env> {
        &self.handle.0.env
    }
    fn values(&self) -> Values {
        Values::new(&self.handle.0.lexicon)
    }
    pub async fn find(&self) -> io::Result<Spelled> {
        self.find_after(None).await
    }
    /// The same when `known` has all but the newest literals. Only the texts of these are
    /// read, and those of literals that have a hash in common.
    pub async fn find_after(&self, known: Option<&Spelled>) -> io::Result<Spelled> {
        let lexicon = &self.handle.0.lexicon;
        let end = lexicon.next().await;
        let (hashed, datatypes) = match lexicon.members().await? {
            Some(literals) => {
                let datatypes = self.datatypes(&literals).await?;
                let known = known.filter(|known| known.datatypes == datatypes);
                let first = known.map_or(0, |known| known.end);
                let new = self.hashed(literals, first, datatypes).await?;
                let hashed = match known {
                    Some(known) => {
                        let mut all = self.env().sort();
                        all.push_run(known.hashed.clone());
                        all.push_run(new);
                        all.finish().await?
                    }
                    None => new,
                };
                (hashed, datatypes)
            }
            None => (
                self.env().sort_few().finish().await?,
                RdfMappedDatatypeSet::EMPTY,
            ),
        };
        let (literals, values) = self.compare(self.shared(&hashed).await?).await?;
        let values = known.map_or(values, |known| known.values);
        Ok(Spelled {
            literals,
            values,
            hashed,
            datatypes,
            end,
        })
    }
    /// The datatypes of which a literal can have the value of another literal of the input.
    async fn datatypes(
        &self,
        literals: &ColumnRun<MemberRow, 2, Env>,
    ) -> io::Result<RdfMappedDatatypeSet> {
        let identity = self.handle.0.lexicon.identity();
        let mut found = RdfMappedDatatypeSet::EMPTY;
        let mut rows = literals.cursor();
        while let Some(rows) = rows.next().await? {
            for [literal, _] in rows {
                if let Some(datatype) = identity.datatype(Id::from_number(*literal)) {
                    found.insert(datatype);
                }
            }
        }
        let made = self.handle.0.named.get().map(|named| &named.made);
        if let Some(made) = made {
            found = found.iter().chain(made.datatypes.iter()).collect();
        }
        let makes_any = made.is_some_and(|made| made.any_datatype);
        let is_text = |datatype: RdfMappedDatatype| match datatype {
            RdfMappedDatatype::Default(datatype) => datatype == Rdf12Datatype::String,
            RdfMappedDatatype::Selected(datatype) => matches!(
                datatype.value_space(),
                RdfValueSpace::String | RdfValueSpace::PlainLiteral
            ),
        };
        // Text is its own value, and has another spelling only with another datatype. The
        // parsers write each language tag in one way. A literal of `rdf:PlainLiteral` has
        // the tag in its text, so it is another spelling of this and of itself.
        let plain = RdfMappedDatatype::Selected(RdfSelectedDatatype::PlainLiteral);
        let has_plain = found.contains(plain);
        let texts = found.iter().filter(|datatype| is_text(*datatype)).count();
        Ok(found
            .iter()
            .filter(|datatype| match datatype {
                datatype if is_text(*datatype) => makes_any || texts > 1 || *datatype == plain,
                RdfMappedDatatype::Default(Rdf12Datatype::LangString) => makes_any || has_plain,
                RdfMappedDatatype::Default(_) => false,
                RdfMappedDatatype::Selected(_) => true,
            })
            .collect())
    }
    /// The literals of some datatypes from a place in the dictionary on.
    async fn hashed(
        &self,
        literals: ColumnRun<MemberRow, 2, Env>,
        first: u64,
        datatypes: RdfMappedDatatypeSet,
    ) -> io::Result<Hashed> {
        let sort = ColumnSession::with_storage(self.env().budget.plan(), self.env().clone());
        let mut hashed: ColumnSession<HashedRow, 2, Env> = sort.distinct();
        if !datatypes.is_empty() {
            let empty = hashed.fork();
            let read = |part| {
                let this = self.clone();
                this.read(literals.clone(), part, datatypes, empty.fork())
            };
            let parts = literals
                .split([first << CLASS_BITS, 0].., Self::PART)
                .into_iter();
            let mut tasks = Tasks::new(self.env().budget.workers(), parts, read);
            while let Some(part) = tasks.next().await? {
                hashed.join(part).await?;
            }
        }
        let hashed = hashed.with_workers(self.env().budget.workers());
        Ok(hashed.finish().await?)
    }
    async fn read(
        self,
        literals: ColumnRun<MemberRow, 2, Env>,
        part: Part,
        datatypes: RdfMappedDatatypeSet,
        mut hashed: ColumnSession<HashedRow, 2, Env>,
    ) -> io::Result<ColumnSession<HashedRow, 2, Env>> {
        let mut values = self.values();
        let mut rows = literals.range(part);
        while let Some(found) = rows.fill().await? {
            let count = found.len().min(self.batch());
            // bounded: `batch` rows.
            let wanted: Vec<u64> = found[..count]
                .iter()
                .map(|[literal, _]| *literal)
                .filter(|literal| {
                    let datatype = Id::from_number(*literal).class().datatype();
                    datatype.is_some_and(|datatype| datatypes.contains(datatype))
                })
                .collect();
            rows.consume(count);
            values.expect(wanted.iter().copied()).await?;
            // bounded: `batch` rows.
            let mut new = Vec::with_capacity(wanted.len());
            for literal in wanted {
                let hash = values.hash(literal).await?;
                new.extend(hash.map(|hash| [(self.fold)(hash), literal]));
            }
            hashed.extend(&new).await?;
        }
        hashed.flush().await?;
        Ok(hashed)
    }
    /// Literals whose texts are read together.
    fn batch(&self) -> usize {
        self.env().budget.texts()
    }
    /// The rows of which another one has the same hash.
    async fn shared(&self, hashed: &Hashed) -> io::Result<Hashed> {
        let mut shared = self.env().sort();
        let mut last: Option<HashedRow> = None;
        let mut rows = hashed.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: two for each row of one block.
            let mut found = Vec::new();
            for row in rows {
                if let Some(known) = last.replace(*row)
                    && known[0] == row[0]
                {
                    found.extend([known, *row]);
                }
            }
            shared.extend(&found).await?;
        }
        Ok(shared.finish().await?)
    }
    /// The literals with the same value among those with the same hash.
    ///
    /// Each pass compares the literals with the first one that has their hash. Those with
    /// another value are left for the next pass, so there is one for each different value
    /// with a common hash.
    async fn compare(&self, mut hashed: Hashed) -> io::Result<(Pairs, u64)> {
        let mut literals: ColumnSession<[u64; 2], 2, Env> = self.env().sort();
        let mut count = 0;
        let mut values = self.values();
        while !hashed.is_empty() {
            let mut left = self.env().sort_few();
            // The hash, the first literal with it, and whether another one has its value.
            let mut first: Option<([u64; 2], bool)> = None;
            let mut rows = hashed.cursor();
            while let Some(found) = rows.fill().await? {
                let size = found.len().min(self.batch());
                values
                    .expect(found[..size].iter().map(|[_, literal]| *literal))
                    .await?;
                // bounded: two for each of `batch` rows.
                let (mut same, mut others) = (Vec::new(), Vec::new());
                for row in &found[..size] {
                    let [hash, literal] = *row;
                    match &mut first {
                        Some(([known, name], several)) if *known == hash => {
                            if !values.agree(*name, literal).await? {
                                others.push(*row);
                                continue;
                            }
                            if !std::mem::replace(several, true) {
                                count += 1;
                                same.push([*name; 2]);
                            }
                            same.push([literal, *name]);
                        }
                        _ => first = Some((*row, false)),
                    }
                }
                rows.consume(size);
                literals.extend(&same).await?;
                left.extend(&others).await?;
            }
            hashed = left.finish().await?;
        }
        Ok((literals.finish().await?, count))
    }
}

impl Handle {
    /// Compare the literals that were added since the last time.
    pub(super) async fn refresh_values(&self) -> io::Result<Option<Arc<Spelled>>> {
        let Some(known) = self.spelled() else {
            return Ok(None);
        };
        let makes_terms = self.0.named.get().is_some_and(|named| named.made.terms);
        if !makes_terms || known.end == self.0.lexicon.next().await {
            return Ok(Some(known));
        }
        let found = Arc::new(Spellings::new(self).find_after(Some(&known)).await?);
        self.keep_values(found.clone());
        Ok(Some(found))
    }
}
impl Graph {
    /// Pairs of literals with one value, unless the last call had them.
    pub(super) async fn equal_values(&mut self, view: &View) -> io::Result<Pairs> {
        let spelled = self.handle.refresh_values().await?;
        let end = spelled.as_ref().map_or(0, |spelled| spelled.end);
        let classes = self.classes_mut();
        let begins = classes.is_some_and(|classes| classes.begin_values(end));
        let shared = &self.handle.0;
        let Some(spelled) = spelled.filter(|_| begins) else {
            return Ok(shared.env.sort_few().finish().await?);
        };
        let named = shared.named.get().map(Named::literals);
        let named = named.unwrap_or_default();
        let pairs = spelled.within(&shared.env, view, &named).await?;
        match self.classes() {
            Some(classes) => classes.represented(&shared.env, pairs).await,
            None => Ok(pairs),
        }
    }
}
impl Spelled {
    pub fn is_empty(&self) -> bool {
        self.literals.is_empty()
    }
    /// Pairs of literals with one value among those of a graph, those in its triple terms
    /// that rules look into, and those that rules name: each with the first.
    pub(super) async fn within(
        &self,
        env: &Arc<Env>,
        view: &View,
        named: &[Id],
    ) -> io::Result<Pairs> {
        let mut found = env.sort();
        if self.is_empty() {
            return Ok(found.finish().await?);
        }
        let mut known = env.sort();
        known.push_run(self.of_graph(env, view).await?);
        if let Some(structures) = view.structures() {
            known.push_run(self.of_graph(env, structures).await?);
        }
        // bounded: the constants of one finite program.
        let named: Vec<_> = named
            .iter()
            .map(|term| Key::pack([0, term.number(), 0]))
            .collect();
        let named_literals = Self::of_rows(&self.literals, &named).await?;
        known.extend(&named_literals).await?;
        let known: Pairs = known.finish().await?;
        let mut first: Option<[u64; 2]> = None;
        let mut rows = known.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows.
            let mut pairs = Vec::new();
            for row in rows {
                match first {
                    Some([value, name]) if value == row[0] => pairs.push([name, row[1]]),
                    _ => first = Some(*row),
                }
            }
            found.extend(&pairs).await?;
        }
        Ok(found.finish().await?)
    }
    /// The literals of a graph that others have the value of, sorted by the value.
    pub(super) async fn of_graph(&self, env: &Arc<Env>, view: &View) -> io::Result<Pairs> {
        /// Rows that one task reads.
        const PART: u64 = 256 * 1024;
        let sort = ColumnSession::with_storage(env.budget.plan(), env.clone());
        let mut found: ColumnSession<[u64; 2], 2, Env> = sort.distinct();
        let empty = found.fork();
        let parts = view.runs().into_iter().flat_map(|run| {
            let parts = run.keys.split(.., PART).into_iter();
            parts.map(move |part| (run.keys.clone(), part))
        });
        let mut tasks = Tasks::new(env.budget.workers(), parts, |(keys, part)| {
            Self::look(self.literals.clone(), keys, part, empty.fork())
        });
        while let Some(part) = tasks.next().await? {
            found.join(part).await?;
        }
        drop(tasks);
        let found = found.with_workers(env.budget.workers());
        Ok(found.finish().await?)
    }
    async fn look(
        literals: Pairs,
        keys: Keys,
        part: Bounds,
        mut found: ColumnSession<[u64; 2], 2, Env>,
    ) -> io::Result<ColumnSession<[u64; 2], 2, Env>> {
        let mut rows = keys.range(part);
        while let Some(keys) = rows.next().await? {
            found.extend(&Self::of_rows(&literals, keys).await?).await?;
        }
        found.flush().await?;
        Ok(found)
    }
    /// The objects of some rows that others have the value of, each after the first of them.
    async fn of_rows(literals: &Pairs, keys: &[Key]) -> io::Result<Vec<[u64; 2]>> {
        // bounded: one block of rows.
        let mut objects: Vec<u64> = keys.iter().map(|key| key.fields()[1]).collect();
        objects.dedup();
        objects.retain(|object| {
            matches!(
                Id::from_number(*object).class(),
                TermClass::Literal(Some(_))
            )
        });
        objects.sort_unstable();
        objects.dedup();
        // bounded: one block of rows.
        let mut new = Vec::new();
        let mut known = literals.cursor();
        for object in objects {
            let Some(rows) = known.seek(&[object, 0]).await? else {
                break;
            };
            let [literal, name] = rows[0];
            new.extend((literal == object).then_some([name, literal]));
        }
        Ok(new)
    }
}
