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
    cli::id::{Id, TermClass},
    reasoning::Roots,
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{
    collections::HashMap,
    io,
    str::FromStr,
    sync::{
        Arc, Mutex as StdMutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::Mutex;

/// A literal, and the datatypes that contain its value, one bit each.
pub(super) type MemberRow = [u64; 2];

pub(super) struct Lexicon {
    env: Arc<Env>,
    dictionary: Arc<Dictionary>,
    limits: TermLimits,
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
            identity,
            added: Mutex::new(Added {
                next: 1,
                literals: env.sort_few(),
                members: Tiers::default(),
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
        for (batch, ids) in batches.iter().zip(&all) {
            for (index, id) in ids.iter().enumerate() {
                if id.ordinal() < added.next {
                    continue;
                }
                added.next = id.ordinal() + 1;
                self.note(*id);
                let members = batch.members(index);
                if members != 0 {
                    literals.push([id.number(), members]);
                }
            }
        }
        added.literals.extend(&literals).await?;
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
    pub async fn triple(&self, id: Id) -> io::Result<oxrdf::Triple> {
        let malformed = || io::Error::other("scratch triple term is malformed");
        if id.class() != TermClass::Triple {
            return Err(malformed());
        }
        let text = self.text(id).await?;
        match oxrdf::Term::from_str(&text).map_err(io::Error::other)? {
            oxrdf::Term::Triple(triple) => Ok(*triple),
            _ => Err(malformed()),
        }
    }
    /// The components of a triple term, as dictionary entries of their own.
    pub async fn components(&self, id: Id) -> io::Result<[Id; 3]> {
        if let Some(known) = self.added.lock().await.components.get(&id) {
            return Ok(*known);
        }
        let triple = self.triple(id).await?;
        let terms: [oxrdf::Term; 3] = [
            triple.subject.into(),
            triple.predicate.into(),
            triple.object,
        ];
        let mut batch = self.batch();
        let mut places = [0; 3];
        for (place, term) in places.iter_mut().zip(terms) {
            *place = batch.encoded(&EncodedTerm::new(&term, self.limits)?)?;
        }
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
