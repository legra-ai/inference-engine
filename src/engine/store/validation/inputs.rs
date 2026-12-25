//! Finds the shapes among the statements of the input.
use super::joined::Joined;
use crate::{
    engine::{
        id::Id,
        rdf::TermSyntax,
        store::{
            EncodedTerm, Env, Handle,
            emit::QuadRow,
            key::{Key, KeyRange, Order},
            run::{Keys, Run},
            storage::StoreError,
            texts::TextReader,
        },
    },
    shacl::{GraphTooLarge, ShapesGraph, vocabulary as v},
};
use rdf_structural_model::Term;
use sort_governor::{ColumnRun, ColumnSession};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io,
    sync::Arc,
};

/// The shapes graph that the input has.
#[derive(Default)]
pub(crate) struct InputShapes {
    pub graph: ShapesGraph,
    pub hierarchy: Hierarchy,
}
/// Statements whose subclasses count for every graph: those of the graphs that have shapes.
#[derive(Clone, Default)]
pub(crate) struct Hierarchy(pub(super) Vec<Arc<Run>>);

/// Why there is no shapes graph.
#[derive(Debug)]
pub(crate) enum InputShapesError {
    Storage(io::Error),
    TooLarge(GraphTooLarge),
}
impl From<io::Error> for InputShapesError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}
impl From<StoreError> for InputShapesError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error.into())
    }
}
impl From<GraphTooLarge> for InputShapesError {
    fn from(error: GraphTooLarge) -> Self {
        Self::TooLarge(error)
    }
}

/// What a predicate means for shapes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Meaning {
    /// Its subject is a shape.
    MakesShape,
    /// It says something about a shape, or about one constraint.
    Describes,
    /// Another term of SHACL.
    Other,
    /// A term of RDF or RDFS that shapes are written with.
    Structure,
    Nothing,
}
impl Meaning {
    /// Of a term in N-Triples syntax.
    fn of(text: &str) -> Self {
        let iri = text.trim_start_matches('<').trim_end_matches('>');
        if [v::TYPE, v::SUBCLASS, v::FIRST, v::REST, v::REIFIES].contains(&iri) {
            return Self::Structure;
        }
        match v::local(iri) {
            None => Self::Nothing,
            Some(name) if v::SUPPORTED.contains(&name) || v::UNSUPPORTED.contains(&name) => {
                Self::MakesShape
            }
            Some("severity" | "message" | "deactivated") => Self::Describes,
            Some(_) => Self::Other,
        }
    }
}
/// Remembers what the predicates mean.
struct Meanings {
    // bounded: `Meanings::MOST`.
    known: HashMap<u64, Meaning>,
    texts: TextReader,
}
impl Meanings {
    const MOST: usize = 64 * 1024;

    async fn get(&mut self, predicate: u64) -> io::Result<Meaning> {
        if let Some(meaning) = self.known.get(&predicate) {
            return Ok(*meaning);
        }
        let meaning = Meaning::of(self.texts.get(Id::from_number(predicate)).await?);
        if self.known.len() < Self::MOST {
            self.known.insert(predicate, meaning);
        }
        Ok(meaning)
    }
}

/// The identifiers of the names that a search needs, as far as the input has them.
struct Names {
    known: HashMap<&'static str, u64>,
}
impl Names {
    const STRUCTURE: [&'static str; 6] = [
        v::TYPE,
        v::SUBCLASS,
        v::FIRST,
        v::REST,
        v::REIFIES,
        v::CLASS,
    ];
    /// The classes of what a shapes graph has.
    const KINDS: [&'static str; 4] = [
        v::NODE_SHAPE,
        v::PROPERTY_SHAPE,
        v::SHAPE_CLASS,
        v::COMPONENT,
    ];
    /// The parameters that can have a list, apart from those that are not supported.
    const LISTS: [&'static str; 4] = [
        "http://www.w3.org/ns/shacl#in",
        "http://www.w3.org/ns/shacl#class",
        "http://www.w3.org/ns/shacl#datatype",
        "http://www.w3.org/ns/shacl#nodeKind",
    ];

    async fn look_up(handle: &Handle) -> io::Result<Self> {
        let names = [&Self::STRUCTURE[..], &Self::KINDS, &Self::LISTS].concat();
        let ids = Self::ids(handle, names.iter().map(|name| (*name).to_owned())).await?;
        let known = names.into_iter().zip(ids);
        let known = known.filter_map(|(name, id)| Some((name, id?.number())));
        Ok(Self {
            known: known.collect(),
        })
    }
    async fn ids(
        handle: &Handle,
        iris: impl Iterator<Item = String>,
    ) -> io::Result<Vec<Option<Id>>> {
        let mut batch = handle.batch();
        for iri in iris {
            batch.encoded(&EncodedTerm::iri(&iri)?)?;
        }
        handle.0.lexicon.known(batch).await
    }
    fn get(&self, iri: &str) -> Option<u64> {
        self.known.get(iri).copied()
    }
    fn is_kind(&self, class: u64) -> bool {
        Self::KINDS.iter().any(|kind| self.get(kind) == Some(class))
    }
    /// Whether the input has a term that only shapes have.
    async fn may_have_shapes(&self, handle: &Handle) -> io::Result<bool> {
        if Self::KINDS.iter().any(|kind| self.known.contains_key(kind)) {
            return Ok(true);
        }
        let names = v::SUPPORTED.iter().chain(&v::UNSUPPORTED);
        let ids = Self::ids(handle, names.map(|name| format!("{}{name}", v::SH))).await?;
        Ok(ids.iter().any(Option::is_some))
    }
}

impl Handle {
    /// The shapes that the input has in any graph. Everything is loaded, and no graph was
    /// handed out yet. The statements stay where they are.
    pub async fn input_shapes(&self) -> Result<InputShapes, InputShapesError> {
        let names = Names::look_up(self).await?;
        if !names.may_have_shapes(self).await? {
            return Ok(InputShapes::default());
        }
        self.search_shapes(&names, false).await
    }
    /// The same for an input that is only for shapes. The shapes graph has the subclasses too,
    /// as this store does not stay.
    pub async fn only_shapes(&self) -> Result<ShapesGraph, InputShapesError> {
        let names = Names::look_up(self).await?;
        Ok(self.search_shapes(&names, true).await?.graph)
    }
    async fn search_shapes(
        &self,
        names: &Names,
        with_subclasses: bool,
    ) -> Result<InputShapes, InputShapesError> {
        let env = &self.0.env;
        let (default, quads) = {
            let mut loaded = self.0.loaded.lock().await;
            let quads = loaded.quads.single(env).await?.cloned();
            (loaded.default.view().runs(), quads)
        };
        let mut meanings = Meanings {
            known: HashMap::new(),
            texts: TextReader::new(self.0.lexicon.texts()),
        };
        let mut hierarchy = Vec::new();
        let mut runs = default.clone();
        if let Some(quads) = quads {
            let named = NamedGraphs::read(env, &quads, names, &mut meanings).await?;
            runs.push(Run::new(named.statements));
            hierarchy.push(Run::new(named.subclasses));
        }
        if Predicates::find(&default, names, &mut meanings)
            .await?
            .has_shapes
        {
            hierarchy.extend(default);
        }
        let predicates = Predicates::find(&runs, names, &mut meanings).await?;
        let mut search = Search {
            env,
            names,
            runs,
            found: BTreeSet::new(),
            shapes: HashSet::new(),
        };
        search.collect(&predicates).await?;
        if with_subclasses && let Some(below) = names.get(v::SUBCLASS) {
            search.statements(below, None, |_, _| true).await?;
        }
        Ok(InputShapes {
            graph: search.graph(self).await?,
            hierarchy: Hierarchy(hierarchy),
        })
    }
}

/// What the named graphs say about shapes, without the graphs.
struct NamedGraphs {
    statements: Keys,
    /// The subclasses in graphs with shapes.
    subclasses: Keys,
}
impl NamedGraphs {
    async fn read(
        env: &Arc<Env>,
        quads: &ColumnRun<QuadRow, 4, Env>,
        names: &Names,
        meanings: &mut Meanings,
    ) -> io::Result<Self> {
        let [rdf_type, below] = [v::TYPE, v::SUBCLASS].map(|name| names.get(name));
        let mut statements = env.sort();
        // The graph, the class, and one below it.
        let mut subclasses: ColumnSession<[u64; 3], 3, Env> = env.sort_few();
        let mut with_shapes: ColumnSession<[u64; 1], 1, Env> = env.sort_few();
        let mut last = [0; 2];
        let mut meaning = Meaning::Nothing;
        let mut rows = quads.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows, as are the other two.
            let mut keys = Vec::new();
            let mut classes = Vec::new();
            let mut graphs = Vec::new();
            for [graph, p, o, s] in rows {
                if last != [*graph, *p] {
                    last = [*graph, *p];
                    meaning = meanings.get(*p).await?;
                    if meaning == Meaning::MakesShape {
                        graphs.push([*graph]);
                    }
                }
                if meaning == Meaning::Nothing {
                    continue;
                }
                keys.push(Key::pack([*p, *o, *s]));
                if Some(*p) == below {
                    classes.push([*graph, *o, *s]);
                } else if Some(*p) == rdf_type && names.is_kind(*o) {
                    graphs.push([*graph]);
                }
            }
            statements.extend(&keys).await?;
            subclasses.extend(&classes).await?;
            with_shapes.extend(&graphs).await?;
        }
        let statements = statements.finish().await?;
        let mut graphs = with_shapes.finish().await?.cursor();
        let mut kept = env.sort_few();
        let mut rows = subclasses.finish().await?.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let graph = [rows[0][0]];
                let found = graphs.seek(&graph).await?;
                if found.is_some_and(|graphs| graphs[0] == graph) {
                    let below = below.unwrap_or_default();
                    let keys = rows.iter().map(|[_, o, s]| Key::pack([below, *o, *s]));
                    kept.extend(&keys.collect::<Vec<_>>()).await?;
                }
            }
        }
        Ok(Self {
            statements,
            subclasses: kept.finish().await?,
        })
    }
}

/// The predicates of some statements that matter for shapes.
#[derive(Default)]
struct Predicates {
    // bounded: the terms of SHACL, and those that somebody took for some.
    by_meaning: BTreeSet<(u64, bool)>,
    describing: BTreeSet<u64>,
    has_shapes: bool,
}
impl Predicates {
    async fn find(runs: &[Arc<Run>], names: &Names, meanings: &mut Meanings) -> io::Result<Self> {
        let mut all = Self::default();
        for run in runs {
            let mut next = Key::MIN;
            let mut rows = run.keys.cursor();
            while let Some(rows) = rows.seek(&next).await? {
                let [predicate, ..] = rows[0].fields();
                match meanings.get(predicate).await? {
                    Meaning::MakesShape => {
                        all.by_meaning.insert((predicate, true));
                        all.has_shapes = true;
                    }
                    Meaning::Describes => _ = all.describing.insert(predicate),
                    Meaning::Other => _ = all.by_meaning.insert((predicate, false)),
                    Meaning::Structure | Meaning::Nothing => {}
                }
                next = Key::pack([predicate + 1, 0, 0]);
            }
            let Some(rdf_type) = names.get(v::TYPE) else {
                continue;
            };
            for kind in Names::KINDS.iter().filter_map(|kind| names.get(kind)) {
                let mut typed = run.keys.range(KeyRange::prefix(&[rdf_type, kind]));
                all.has_shapes |= typed.fill().await?.is_some();
            }
        }
        Ok(all)
    }
    fn of(&self, makes_shape: bool) -> impl Iterator<Item = u64> {
        let all = self.by_meaning.iter();
        all.filter_map(move |(predicate, makes)| (*makes == makes_shape).then_some(*predicate))
    }
}

/// Collects the statements about shapes.
struct Search<'a> {
    env: &'a Arc<Env>,
    names: &'a Names,
    runs: Vec<Arc<Run>>,
    /// Subject, predicate and object.
    // bounded: `ShapesGraph::MOST`.
    found: BTreeSet<[u64; 3]>,
    // bounded: by the statements.
    shapes: HashSet<u64>,
}
impl Search<'_> {
    async fn collect(&mut self, predicates: &Predicates) -> Result<(), InputShapesError> {
        let kinds = self.classes(&Names::KINDS).await?;
        self.typed(&kinds, |_, _| true).await?;
        for predicate in predicates.of(true) {
            self.statements(predicate, None, |_, _| true).await?;
        }
        for [subject, ..] in &self.found {
            self.shapes.insert(*subject);
        }
        // A class that is a shape is for its instances.
        let classes = self.classes(&[v::CLASS, v::SHAPE_CLASS]).await?;
        self.typed(&classes, |search, subject| search.shapes.contains(&subject))
            .await?;
        for predicate in predicates.of(false) {
            let is_shape = |search: &Self, subject| search.shapes.contains(&subject);
            self.statements(predicate, None, is_shape).await?;
        }
        let mut described = HashSet::new();
        for predicate in &predicates.describing {
            described.extend(self.statements(*predicate, None, |_, _| true).await?);
        }
        described.retain(|subject| !self.shapes.contains(subject));
        if !described.is_empty()
            && let Some(reifies) = self.names.get(v::REIFIES)
        {
            let is_it = |_: &Self, subject| described.contains(&subject);
            self.statements(reifies, None, is_it).await?;
        }
        self.lists().await
    }
    /// These classes and all below them, with the statements that say so.
    async fn classes(&mut self, first: &[&str]) -> Result<BTreeSet<u64>, InputShapesError> {
        // bounded: by the statements that are found.
        let mut all = BTreeSet::new();
        let mut open: BTreeSet<_> = first
            .iter()
            .filter_map(|name| self.names.get(name))
            .collect();
        while let Some(class) = open.pop_first() {
            if !all.insert(class) {
                continue;
            }
            let Some(below) = self.names.get(v::SUBCLASS) else {
                continue;
            };
            open.extend(self.statements(below, Some(class), |_, _| true).await?);
        }
        Ok(all)
    }
    async fn typed(
        &mut self,
        classes: &BTreeSet<u64>,
        is_wanted: impl Fn(&Self, u64) -> bool,
    ) -> Result<(), InputShapesError> {
        if let Some(rdf_type) = self.names.get(v::TYPE) {
            for class in classes {
                self.statements(rdf_type, Some(*class), &is_wanted).await?;
            }
        }
        Ok(())
    }
    /// Take the statements with a predicate, and with an object if one is given, whose
    /// subject is wanted. Returns these subjects.
    async fn statements(
        &mut self,
        predicate: u64,
        object: Option<u64>,
        is_wanted: impl Fn(&Self, u64) -> bool,
    ) -> Result<Vec<u64>, InputShapesError> {
        // bounded: by the statements that are found.
        let mut subjects = Vec::new();
        let range = match object {
            Some(object) => KeyRange::prefix(&[predicate, object]),
            None => KeyRange::prefix(&[predicate]),
        };
        for place in 0..self.runs.len() {
            let mut rows = self.runs[place].keys.range(range);
            while let Some(rows) = rows.next().await? {
                for [p, o, s] in rows.iter().map(|key| key.fields()) {
                    if is_wanted(self, s) {
                        self.take([s, p, o])?;
                        subjects.push(s);
                    }
                }
            }
        }
        Ok(subjects)
    }
    fn take(&mut self, statement: [u64; 3]) -> Result<(), GraphTooLarge> {
        self.found.insert(statement);
        if self.found.len() > ShapesGraph::MOST {
            return Err(GraphTooLarge);
        }
        Ok(())
    }
    /// Take the cells of the lists that parameters have.
    async fn lists(&mut self) -> Result<(), InputShapesError> {
        let [Some(first), Some(rest)] = [v::FIRST, v::REST].map(|name| self.names.get(name)) else {
            return Ok(());
        };
        let takes_list: Vec<_> = Names::LISTS
            .iter()
            .filter_map(|n| self.names.get(n))
            .collect();
        let heads = self.found.iter().filter(|[_, p, _]| takes_list.contains(p));
        let heads = heads.map(|[.., object]| *object);
        // bounded: by the statements that are found, as is `seen`.
        let mut open: BTreeSet<_> = heads
            .filter(|head| !Id::from_number(*head).class().is_literal())
            .collect();
        let mut seen = HashSet::new();
        let mut cells = [first, rest].map(|_| None);
        for (cell, predicate) in cells.iter_mut().zip([first, rest]) {
            *cell = Some(Joined::open(self.env, &self.runs, Order::Pso, predicate).await?);
        }
        let mut values = Vec::new();
        // Each round goes one cell further in all lists.
        while !open.is_empty() {
            let mut next = BTreeSet::new();
            for (joined, predicate) in cells.iter_mut().flatten().zip([first, rest]) {
                joined.restart();
                for cell in &open {
                    joined.find(*cell);
                    while joined.next(&mut values).await? {
                        for value in &values {
                            self.take([*cell, predicate, *value])?;
                            if predicate == rest {
                                next.insert(*value);
                            }
                        }
                    }
                }
            }
            seen.extend(open);
            next.retain(|cell| !seen.contains(cell));
            open = next;
        }
        Ok(())
    }
    /// The statements with their terms.
    async fn graph(&self, handle: &Handle) -> Result<ShapesGraph, InputShapesError> {
        let ids: BTreeSet<_> = self.found.iter().flatten().copied().collect();
        // bounded: by the statements.
        let ids: Vec<_> = ids.into_iter().map(Id::from_number).collect();
        let mut terms = HashMap::with_capacity(ids.len());
        let mut reader = TextReader::new(handle.0.lexicon.texts());
        let syntax = TermSyntax::new();
        for ids in ids.chunks(self.env.budget.texts()) {
            reader.fetch(ids.iter().copied()).await?;
            for id in ids {
                terms.insert(id.number(), syntax.owned(reader.get(*id).await?)?);
            }
        }
        let mut graph = ShapesGraph::default();
        for [s, p, o] in &self.found {
            // Every predicate is an IRI.
            if let Term::Iri(predicate) = &terms[p] {
                graph.insert(terms[s].clone(), predicate.clone(), terms[o].clone())?;
            }
        }
        Ok(graph)
    }
}
