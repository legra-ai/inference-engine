//! The shapes with the identifiers of their terms.
use super::TermTest;
use crate::{
    engine::{
        id::Id,
        rdf::BlankLabels,
        store::{Batch, EncodedTerm, equality::Classes, lexicon::Lexicon},
    },
    shacl::{Borrowed as _, Count, Shape, ShapeTarget, Shapes, ValueTest},
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{Component, ShaclPath};
use std::{
    collections::{HashMap, HashSet},
    io, iter,
};

/// Which nodes a shape is for. Those of a term that no statement has are left out.
#[derive(Clone, Copy, Debug)]
pub(super) enum Target {
    Node(Id),
    /// The number of the set of classes.
    Class(u32),
    SubjectsOf(Id),
    ObjectsOf(Id),
}
/// One constraint of a shape.
#[derive(Debug)]
pub(super) enum Check {
    MinCount(Count),
    MaxCount(Count),
    /// `None` for a term that no statement has.
    HasValue(Option<Id>),
    // bounded: by the statements of the shapes graph.
    In(HashSet<Id>),
    /// The number of the set of classes.
    Class(u32),
    Value(TermTest),
}
/// A shape that is ready for a graph.
#[derive(Debug)]
pub(super) struct Planned {
    /// Shapes with a lower number give this one focus nodes.
    pub layer: usize,
    pub path: Path,
    // bounded: by the statements of the shapes graph, as all below.
    pub targets: Vec<Target>,
    /// At the places of the constraints of the shape.
    pub checks: Vec<Check>,
    /// The shapes that the values are checked with.
    pub properties: Vec<usize>,
}
/// What the values of a shape are.
#[derive(Clone, Copy, Debug)]
pub(super) enum Path {
    /// The focus node itself.
    Itself,
    Predicate(Id),
    /// Values of a property that no statement has.
    Nothing,
}
/// Sets of classes, of which a node has to be an instance of one.
#[derive(Debug, Default)]
pub(super) struct ClassSets {
    numbers: HashMap<Vec<Id>, u32>,
    pub sets: Vec<Vec<Id>>,
}
impl ClassSets {
    fn number(&mut self, mut classes: Vec<Id>) -> u32 {
        classes.sort_unstable();
        classes.dedup();
        *self.numbers.entry(classes).or_insert_with_key(|classes| {
            self.sets.push(classes.clone());
            self.sets.len() as u32 - 1
        })
    }
}

#[derive(Debug)]
pub(super) struct Plan {
    /// At the places of [`Shapes`].
    pub shapes: Vec<Planned>,
    /// The shapes of each layer.
    pub layers: Vec<Vec<usize>>,
    pub classes: ClassSets,
    /// `sh:shape`, if the data has it.
    pub link: Option<Id>,
    /// The places of the shapes that the data can name.
    pub names: HashMap<Id, Vec<usize>>,
    /// Subclasses and their superclasses that the shapes graph has, by superclass.
    pub hierarchy: Vec<[Id; 2]>,
    /// Whether to keep which node the values of a nested shape come from.
    pub traces: bool,
}
/// Which statements of a graph shapes are checked against.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Basis {
    /// Those of the input. A term that it does not have is in none of them.
    Stated,
    /// Those too that rules infer from here on, also with terms that are new.
    Inferred,
}
impl Plan {
    pub async fn new(lexicon: &Lexicon, shapes: &Shapes, basis: Basis) -> io::Result<Self> {
        let terms = Terms::look_up(lexicon, shapes, basis).await?;
        Ok(Self::with(&terms, shapes))
    }
    /// The same after some terms got others as representatives, which the statements have.
    pub async fn represented(
        lexicon: &Lexicon,
        shapes: &Shapes,
        classes: &Classes,
    ) -> io::Result<Self> {
        let mut terms = Terms::look_up(lexicon, shapes, Basis::Inferred).await?;
        for term in terms.known.values_mut() {
            *term = classes.representative(*term).await?;
        }
        Ok(Self::with(&terms, shapes))
    }
    fn with(terms: &Terms<'_>, shapes: &Shapes) -> Self {
        let mut classes = ClassSets::default();
        let layers = Self::layers(shapes);
        let planned = shapes.iter().zip(&layers);
        let planned: Vec<_> = planned
            .map(|(shape, layer)| terms.planned(shape, *layer, &mut classes))
            .collect();
        let count = layers.iter().max().map_or(0, |last| last + 1);
        let mut by_layer = vec![Vec::new(); count];
        for (index, layer) in layers.into_iter().enumerate() {
            by_layer[layer].push(index);
        }
        // bounded: by the statements of the shapes graph.
        let mut names: HashMap<_, Vec<_>> = HashMap::new();
        for (index, shape) in shapes.iter().enumerate() {
            if let Some(name) = terms.term(shape.id()) {
                names.entry(name).or_default().push(index);
            }
        }
        let hierarchy = shapes.hierarchy().iter();
        let hierarchy =
            hierarchy.map(|[below, above]| Some([terms.iri(below)?, terms.iri(above)?]));
        let mut hierarchy: Vec<_> = hierarchy.flatten().collect();
        hierarchy.sort_unstable_by_key(|[below, above]| [*above, *below]);
        Self {
            shapes: planned,
            layers: by_layer,
            classes,
            link: terms.known.get(&link()).copied(),
            names,
            hierarchy,
            traces: false,
        }
    }
    /// The longest way to each shape from one that nothing refers to. There are no cycles.
    fn layers(shapes: &Shapes) -> Vec<usize> {
        fn places(shape: &Shape) -> impl Iterator<Item = usize> {
            shape.properties().iter().map(|index| index.place())
        }
        // bounded: by the statements of the shapes graph, as all here.
        let all: Vec<_> = shapes.iter().collect();
        let mut references = vec![0_usize; shapes.len()];
        for shape in shapes.iter() {
            places(shape).for_each(|property| references[property] += 1);
        }
        let mut layers = vec![0; shapes.len()];
        let mut open: Vec<_> = (0..shapes.len())
            .filter(|index| references[*index] == 0)
            .collect();
        while let Some(index) = open.pop() {
            for property in places(all[index]) {
                layers[property] = layers[property].max(layers[index] + 1);
                references[property] -= 1;
                if references[property] == 0 {
                    open.push(property);
                }
            }
        }
        layers
    }
}

/// The property by which a node of the data names a shape for itself.
fn link() -> Term<&'static str> {
    let iri = Iri::parse("http://www.w3.org/ns/shacl#shape");
    Term::Iri(iri.expect("the vocabulary has valid names"))
}

/// The term that an IRI is.
fn named(iri: &Iri<String>) -> Term<&str> {
    Term::Iri(iri.borrow())
}

/// The identifiers of the terms that shapes name.
struct Terms<'s> {
    // bounded: by the statements of the shapes graph.
    known: HashMap<Term<&'s str>, Id>,
}
impl<'s> Terms<'s> {
    async fn look_up(lexicon: &Lexicon, shapes: &'s Shapes, basis: Basis) -> io::Result<Self> {
        // bounded: by the statements of the shapes graph, as are the others.
        let mut wanted = HashSet::new();
        // A focus node needs an identifier even if the data does not mention it. So does a
        // class between two others.
        let mut needed = HashSet::new();
        needed.extend(shapes.hierarchy().iter().flatten().map(named));
        wanted.insert(link());
        for shape in shapes.iter() {
            wanted.extend(matches!(shape.id(), Term::Iri(_)).then(|| shape.id().borrowed()));
            if let Some(ShaclPath::Predicate(iri)) = shape.path() {
                wanted.insert(named(iri));
            }
            for target in shape.targets() {
                match target {
                    ShapeTarget::Node(node) => needed.insert(node.borrowed()),
                    ShapeTarget::Class(iri)
                    | ShapeTarget::SubjectsOf(iri)
                    | ShapeTarget::ObjectsOf(iri) => wanted.insert(named(iri)),
                };
            }
            for constraint in shape.constraints() {
                match constraint {
                    Component::Class(names) => wanted.extend(names.iter().map(named)),
                    Component::HasValue(value) => _ = wanted.insert(value.borrowed()),
                    Component::In(members) => wanted.extend(members.iter().map(Term::borrowed)),
                    _ => {}
                }
            }
        }
        if basis == Basis::Inferred {
            needed.extend(wanted.drain());
        }
        let mut known = HashMap::new();
        let (batch, terms) = Self::batch(lexicon, wanted)?;
        let ids = lexicon.known(batch).await?;
        known.extend(terms.filter_map(|(term, place)| Some((term, ids[place as usize]?))));
        let (batch, terms) = Self::batch(lexicon, needed)?;
        let ids = lexicon.resolve(&[batch.seal()]).await?.swap_remove(0);
        known.extend(terms.map(|(term, place)| (term, ids[place as usize])));
        Ok(Self { known })
    }
    /// The terms and their places in a batch.
    fn batch(
        lexicon: &Lexicon,
        terms: HashSet<Term<&'s str>>,
    ) -> io::Result<(Batch, impl Iterator<Item = (Term<&'s str>, u32)>)> {
        let mut batch = lexicon.batch();
        let mut places = Vec::with_capacity(terms.len());
        for term in terms {
            let encoded = EncodedTerm::new(&term, BlankLabels::Kept, lexicon.limits())?;
            places.push((term, batch.encoded(&encoded)?));
        }
        Ok((batch, places.into_iter()))
    }
    fn iri(&self, iri: &Iri<String>) -> Option<Id> {
        self.known.get(&named(iri)).copied()
    }
    fn term(&self, term: &Term) -> Option<Id> {
        self.known.get(&term.borrowed()).copied()
    }
    fn planned(&self, shape: &Shape, layer: usize, classes: &mut ClassSets) -> Planned {
        let mut set = |names: &mut dyn Iterator<Item = &Iri<String>>| {
            classes.number(names.filter_map(|name| self.iri(name)).collect())
        };
        let targets = shape.targets().iter().filter_map(|target| {
            Some(match target {
                ShapeTarget::Node(node) => Target::Node(self.term(node)?),
                ShapeTarget::Class(class) => Target::Class(set(&mut iter::once(class))),
                ShapeTarget::SubjectsOf(property) => Target::SubjectsOf(self.iri(property)?),
                ShapeTarget::ObjectsOf(property) => Target::ObjectsOf(self.iri(property)?),
            })
        });
        let targets = targets.collect();
        let checks = shape
            .constraints()
            .iter()
            .map(|constraint| match constraint {
                Component::MinCount(count) => Check::MinCount(*count),
                Component::MaxCount(count) => Check::MaxCount(*count),
                Component::HasValue(value) => Check::HasValue(self.term(value)),
                Component::In(members) => {
                    Check::In(members.iter().filter_map(|term| self.term(term)).collect())
                }
                Component::Class(names) => Check::Class(set(&mut names.iter())),
                other => {
                    let test =
                        ValueTest::of(other).expect("the reader refuses all other constraints");
                    Check::Value(TermTest::new(other, test))
                }
            });
        Planned {
            layer,
            path: match shape.path() {
                None => Path::Itself,
                Some(ShaclPath::Predicate(iri)) => {
                    self.iri(iri).map_or(Path::Nothing, Path::Predicate)
                }
                Some(other) => unreachable!("the reader refuses the path {other}"),
            },
            checks: checks.collect(),
            targets,
            properties: shape
                .properties()
                .iter()
                .map(|index| index.place())
                .collect(),
        }
    }
}
