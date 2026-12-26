//! The terms of a run: their identifiers, texts and values.
use super::{
    Env,
    batch::Batch,
    dictionary::Dictionary,
    equality::Identity,
    term::{EncodedTerm, TermLimits},
    texts::{TextReader, Texts},
    tiers::Tiers,
};
use crate::{
    engine::{
        datatypes::Mentions,
        id::{Id, TermClass},
        rdf::{BlankLabels, TermSyntax},
    },
    reasoning::Roots,
};
use rdf_structural_model::Triple;
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex as StdMutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::Mutex;

/// A literal, and the datatypes that contain its value, one bit each.
pub(super) type MemberRow = [u64; 2];
/// Collects terms.
pub(super) type TermSession = ColumnSession<[u64; 1], 1, Env>;

pub(super) struct Lexicon {
    env: Arc<Env>,
    dictionary: Arc<Dictionary>,
    limits: TermLimits,
    syntax: TermSyntax,
    identity: Identity,
    /// Whoever has it can add terms.
    added: Mutex<Added>,
    /// Vocabulary that the reasoner asks for again and again.
    // bounded: IRIS entries.
    iris: StdMutex<HashMap<String, Id>>,
    /// Whether some term has the class that a phase looks for.
    present: [(Roots, AtomicBool); 3],
}
const IRIS: usize = 1024;
struct Added {
    /// Every ordinal below this one is known.
    next: u64,
    literals: ColumnSession<MemberRow, 2, Env>,
    members: Tiers<MemberRow, 2>,
    /// The triple terms that nobody took apart, if a rule looks into them.
    triple_terms: Option<TermSession>,
    // bounded: COMPONENTS entries.
    components: HashMap<Id, [Id; 3]>,
}
const COMPONENTS: usize = 64 * 1024;

impl Lexicon {
    pub fn new(env: &Arc<Env>, limits: TermLimits, identity: Identity) -> Self {
        Self {
            iris: StdMutex::default(),
            present: [
                Roots::ContainerProperties,
                Roots::TripleTerms,
                Roots::UncertainLiterals,
            ]
            .map(|roots| (roots, AtomicBool::new(false))),
            env: env.clone(),
            dictionary: Arc::new(Dictionary::new(env)),
            limits,
            syntax: TermSyntax::new(),
            identity,
            added: Mutex::new(Added {
                next: 1,
                literals: env.sort_few(),
                members: Tiers::default(),
                triple_terms: None,
                components: HashMap::new(),
            }),
        }
    }
    pub fn batch(&self) -> Batch {
        Batch::new(self.dictionary.hasher())
    }
    /// When two literals have the same value.
    pub const fn identity(&self) -> Identity {
        self.identity
    }
    pub const fn limits(&self) -> TermLimits {
        self.limits
    }
    pub const fn syntax(&self) -> &TermSyntax {
        &self.syntax
    }
    pub fn texts(&self) -> &Arc<Texts> {
        &self.dictionary.texts
    }
    /// Terms to look up together at most. `None` if there is no gain in waiting for
    /// more than one batch.
    pub fn group_terms(&self) -> Option<usize> {
        let external = self.dictionary.is_external();
        external.then(|| self.dictionary.group_terms() / 2)
    }
    /// The identifiers of the terms of each batch.
    pub async fn resolve(&self, batches: &[Arc<Batch>]) -> io::Result<Vec<Vec<Id>>> {
        let mut added = self.added.lock().await;
        let (all, first) = self.dictionary.resolve(batches).await?;
        added.next = added.next.max(first);
        // bounded: the new literals of a bounded group of batches.
        let mut literals = Vec::new();
        // bounded: the new triple terms of the same group.
        let mut triple_terms = Vec::new();
        for (batch, ids) in batches.iter().zip(&all) {
            for (index, id) in ids.iter().enumerate() {
                if id.ordinal() < added.next {
                    continue;
                }
                added.next = id.ordinal() + 1;
                self.note(*id);
                if id.class() == TermClass::Triple {
                    triple_terms.push([id.number()]);
                }
                let members = batch.members(index);
                if members != 0 {
                    literals.push([id.number(), members]);
                }
            }
        }
        added.literals.extend(&literals).await?;
        if let Some(waiting) = &mut added.triple_terms {
            waiting.extend(&triple_terms).await?;
        }
        Ok(all)
    }
    fn note(&self, id: Id) {
        for (roots, present) in &self.present {
            if roots.include(id) {
                present.store(true, Ordering::Relaxed);
            }
        }
    }
    pub fn may_have(&self, roots: Roots) -> bool {
        let mut present = self.present.iter();
        present.any(|(kind, present)| *kind == roots && present.load(Ordering::Relaxed))
    }
    pub async fn resolve_iri(&self, iri: &str) -> io::Result<Id> {
        let iris = || self.iris.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = iris().get(iri).copied() {
            return Ok(id);
        }
        let id = self.resolve_one(&EncodedTerm::iri(iri)?).await?;
        let mut iris = iris();
        if iris.len() < IRIS {
            iris.insert(iri.to_owned(), id);
        }
        Ok(id)
    }
    /// The ordinal of the next new term.
    pub async fn next(&self) -> u64 {
        self.added.lock().await.next
    }
    pub async fn resolve_one(&self, term: &EncodedTerm) -> io::Result<Id> {
        let mut batch = self.batch();
        batch.encoded(term)?;
        Ok(self.resolve(&[batch.seal()]).await?[0][0])
    }
    /// The identifiers of the terms of a batch that the input has. No term is added.
    pub async fn known(&self, batch: Batch) -> io::Result<Vec<Option<Id>>> {
        self.dictionary.known(&batch.seal()).await
    }
    /// The datatypes of all literals so far. `None` if no literal has any.
    pub async fn members(&self) -> io::Result<Option<ColumnRun<MemberRow, 2, Env>>> {
        let mut added = self.added.lock().await;
        let literals = std::mem::replace(&mut added.literals, self.env.sort_few());
        let run = literals.finish().await?;
        added.members.push(&self.env, run).await?;
        Ok(added.members.single(&self.env).await?.cloned())
    }
    pub async fn text(&self, id: Id) -> io::Result<String> {
        let mut reader = TextReader::new(self.texts());
        reader.get(id).await.map(str::to_owned)
    }
    /// What a term mentions, by its text.
    pub async fn mentions(&self, id: Id) -> io::Result<Mentions> {
        let mut text = self.text(id).await?.into_bytes();
        Ok(Mentions::of(&self.syntax.term(&mut text)?))
    }
    /// Remember the triple terms from now on, for [`Self::enter_components`].
    pub async fn watch_triple_terms(&self) {
        let mut added = self.added.lock().await;
        added.triple_terms.get_or_insert_with(|| self.env.sort());
    }
    /// Give each component of the watched triple terms an entry, at any depth, so that the
    /// literals in them are compared with others by their values.
    pub async fn enter_components(&self) -> io::Result<()> {
        loop {
            let mut added = self.added.lock().await;
            let Some(waiting) = added.triple_terms.take() else {
                return Ok(());
            };
            added.triple_terms = Some(self.env.sort());
            drop(added);
            let terms = waiting.finish().await?;
            if terms.is_empty() {
                return Ok(());
            }
            let mut terms = terms.cursor();
            while let Some(group) = self.next_group(&mut terms).await? {
                self.components_of(&group).await?;
            }
        }
    }
    /// The next terms of a run that are read together. `None` at the end.
    pub async fn next_group(
        &self,
        terms: &mut ColumnCursor<[u64; 1], 1, Env>,
    ) -> io::Result<Option<Vec<Id>>> {
        let Some(known) = terms.fill().await? else {
            return Ok(None);
        };
        let count = known.len().min(self.env.budget.texts());
        // bounded: the texts that the budget has room for.
        let group = known[..count].iter().map(|[term]| Id::from_number(*term));
        let group = group.collect();
        terms.consume(count);
        Ok(Some(group))
    }
    /// The components of some triple terms, as dictionary entries of their own.
    pub async fn components_of(&self, terms: &[Id]) -> io::Result<Vec<[Id; 3]>> {
        let (batch, places) = self.component_places(terms).await?;
        let ids = self.resolve(&[batch.seal()]).await?;
        let components = places.into_iter();
        Ok(components
            .map(|places| places.map(|place| ids[0][place as usize]))
            .collect())
    }
    /// The same without new entries. `None` for a term with a component that has none.
    pub async fn known_components_of(&self, terms: &[Id]) -> io::Result<Vec<Option<[Id; 3]>>> {
        let (batch, places) = self.component_places(terms).await?;
        let ids = self.known(batch).await?;
        let components = places.into_iter().map(|places| {
            let [subject, predicate, object] = places.map(|place| ids[place as usize]);
            Some([subject?, predicate?, object?])
        });
        Ok(components.collect())
    }
    /// The components of some triple terms, by their places in a batch.
    async fn component_places(&self, terms: &[Id]) -> io::Result<(Batch, Vec<[u32; 3]>)> {
        let mut reader = TextReader::new(self.texts());
        reader.fetch(terms.iter().copied()).await?;
        let mut batch = self.batch();
        // bounded: the given terms.
        let mut places = Vec::with_capacity(terms.len());
        for term in terms {
            let mut text = reader.get(*term).await?.as_bytes().to_vec();
            let triple = self.syntax.triple(&mut text)?;
            places.push(self.entries(&mut batch, &triple)?);
        }
        Ok((batch, places))
    }
    /// Add the components of a triple term to a batch.
    fn entries(&self, batch: &mut Batch, triple: &Triple<&str>) -> io::Result<[u32; 3]> {
        let (labels, limits) = (BlankLabels::Kept, self.limits);
        let subject = EncodedTerm::of_subject(triple.subject(), labels, limits.text)?;
        let predicate = EncodedTerm::of_iri(*triple.predicate(), limits.text)?;
        let object = EncodedTerm::new(triple.object(), labels, limits)?;
        Ok([
            batch.encoded(&subject)?,
            batch.encoded(&predicate)?,
            batch.encoded(&object)?,
        ])
    }
    /// The components of a triple term, as dictionary entries of their own.
    pub async fn components(&self, id: Id) -> io::Result<[Id; 3]> {
        if let Some(known) = self.added.lock().await.components.get(&id) {
            return Ok(*known);
        }
        let mut batch = self.batch();
        let mut text = self.text(id).await?.into_bytes();
        let places = self.entries(&mut batch, &self.syntax.triple(&mut text)?)?;
        let ids = self.resolve(&[batch.seal()]).await?;
        let components = places.map(|place| ids[0][place as usize]);
        let known = &mut self.added.lock().await.components;
        if known.len() == COMPONENTS {
            known.clear();
        }
        known.insert(id, components);
        Ok(components)
    }
}
