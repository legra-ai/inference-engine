use super::vocabulary::{
    NODE_VALIDATOR, PROPERTY, PROPERTY_VALIDATOR, RULE, SPARQL, SUBCLASS, VALIDATOR,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    error::Error,
    fmt,
};

/// The most statements that a shapes graph can have.
const MAXIMUM_STATEMENTS: usize = ShapesGraph::MOST;

/// The properties for which a node is asked who has it: there can be as many rules as statements.
const OWNING: [&str; 6] = [
    RULE,
    SPARQL,
    VALIDATOR,
    NODE_VALIDATOR,
    PROPERTY_VALIDATOR,
    PROPERTY,
];

/// The predicate and the object of a subject.
type Statement = (Iri<String>, Term);

/// The statements that describe shapes.
///
/// This is not the place for data: everything is kept in memory, and there can be up to a
/// million statements. A statement that is inserted twice counts once.
// bounded: `MAXIMUM_STATEMENTS`.
#[derive(Clone, Debug, Default)]
pub struct ShapesGraph {
    /// Where the statements of a subject are in `subjects`.
    places: HashMap<Term, usize>,
    /// Every subject with its statements, in the order of insertion.
    subjects: Vec<(Term, Vec<Statement>)>,
    /// Every statement, by the place of its subject.
    known: HashSet<(usize, Statement)>,
    /// The places of the subjects that have an object, for each property of `OWNING`.
    owners: HashMap<&'static str, HashMap<Term, BTreeSet<usize>>>,
    /// Nodes with other statements, which are not here.
    // bounded: by the statements, which refer to them.
    #[cfg(feature = "engine")]
    pub(super) described: HashSet<Term>,
    /// Whether the store evaluates every query of a rule that it can, also one that becomes
    /// other rules. Both ways have to give the same facts.
    #[cfg(all(test, feature = "engine"))]
    pub(crate) evaluates_all: bool,
}

/// The shapes graph has more statements than a million.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GraphTooLarge;
impl fmt::Display for GraphTooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the shapes graph has more than {MAXIMUM_STATEMENTS} statements"
        )
    }
}
impl Error for GraphTooLarge {}

impl ShapesGraph {
    pub(crate) const MOST: usize = 1_000_000;

    /// Add a statement.
    ///
    /// # Errors
    /// There are more than a million.
    pub fn insert(
        &mut self,
        subject: Term,
        predicate: Iri<String>,
        object: Term,
    ) -> Result<(), GraphTooLarge> {
        let place = self.places.get(&subject).copied().unwrap_or_else(|| {
            self.subjects.push((subject.clone(), Vec::new()));
            self.places.insert(subject, self.subjects.len() - 1);
            self.subjects.len() - 1
        });
        let statement = (predicate, object);
        if self.known.insert((place, statement.clone())) {
            if self.known.len() > MAXIMUM_STATEMENTS {
                return Err(GraphTooLarge);
            }
            let (predicate, object) = &statement;
            let mut owning = OWNING.into_iter();
            if let Some(property) = owning.find(|property| *property == predicate.as_str()) {
                let owners = self.owners.entry(property).or_default();
                owners.entry(object.clone()).or_default().insert(place);
            }
            self.subjects[place].1.push(statement);
        }
        Ok(())
    }
    /// The same statements, with other names for their nodes.
    #[cfg(feature = "engine")]
    pub(crate) fn renamed<E>(&self, name: impl Fn(&Term) -> Result<Term, E>) -> Result<Self, E> {
        let mut renamed = Self {
            #[cfg(all(test, feature = "engine"))]
            evaluates_all: self.evaluates_all,
            ..Self::default()
        };
        for (subject, about) in &self.subjects {
            let subject = name(subject)?;
            for (predicate, object) in about {
                let same = renamed.insert(subject.clone(), predicate.clone(), name(object)?);
                same.unwrap_or_else(|_| unreachable!("there are no more statements than before"));
            }
        }
        for node in &self.described {
            renamed.described.insert(name(node)?);
        }
        Ok(renamed)
    }
    /// How many different statements there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.known.len()
    }
    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }
    /// Every subject, in the order in which it was first inserted.
    pub(super) fn subjects(&self) -> impl Iterator<Item = &Term> {
        self.subjects.iter().map(|(subject, _)| subject)
    }
    /// The subjects that have this object for one of these properties of `OWNING`, in the order in
    /// which they were first inserted.
    pub(super) fn owners(&self, properties: &[&str], object: &Term) -> impl Iterator<Item = &Term> {
        let places = properties.iter().filter_map(|property| {
            debug_assert!(OWNING.contains(property), "{property}");
            self.owners.get(property)?.get(object)
        });
        // bounded: by the subjects of the graph.
        let places: BTreeSet<_> = places.flatten().copied().collect();
        places.into_iter().map(|place| &self.subjects[place].0)
    }
    /// The predicates and objects of a subject.
    pub(super) fn about(&self, subject: &Term) -> &[Statement] {
        self.places
            .get(subject)
            .map_or(&[], |place| &self.subjects[*place].1)
    }
    /// Each class with a class above it.
    pub(super) fn hierarchy(&self) -> Vec<[Iri<String>; 2]> {
        // bounded: by the statements of the graph.
        let mut hierarchy = Vec::new();
        for (below, about) in &self.subjects {
            let Term::Iri(below) = below else { continue };
            for (property, above) in about {
                if property.as_str() == SUBCLASS
                    && let Term::Iri(above) = above
                {
                    hierarchy.push([below.clone(), above.clone()]);
                }
            }
        }
        hierarchy
    }
    pub(super) fn objects<'a, 'p>(
        &'a self,
        subject: &Term,
        predicate: &'p str,
    ) -> impl Iterator<Item = &'a Term> + use<'a, 'p> {
        let about = self.about(subject).iter();
        about.filter_map(move |(known, object)| (known.as_str() == predicate).then_some(object))
    }
}
