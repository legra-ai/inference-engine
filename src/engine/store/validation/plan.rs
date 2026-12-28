//! The shapes with the identifiers of their terms.
use super::{
    TermTest,
    by_types::TypeProperties,
    expressions::PlannedExpressions,
    lists::ListTerms,
    paths::Path,
    queries::PlannedQuery,
    shape_use::ShapeUse,
    terms::{Terms, link, reifies},
};
use crate::{
    engine::{
        id::Id,
        store::{Graph, View, lexicon::Lexicon},
    },
    shacl::{Borrowed as _, Count, QueryKind, Shapes},
};
use rdf_structural_model::Term;
use std::{
    collections::{HashMap, HashSet},
    io,
};

/// Which nodes a shape is for. Those of a term that no statement has are left out.
#[derive(Clone, Copy, Debug)]
pub(super) enum Target {
    Node(Id),
    /// The number of the set of classes.
    Class(u32),
    SubjectsOf(Id),
    ObjectsOf(Id),
    /// What conforms to the shape at this place. `None` for a deactivated shape.
    Where(Option<usize>),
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
    /// The value is one of the classes in the set with this number, or below one.
    RootClass(u32),
    Value(TermTest),
    /// The values are those of another path.
    Equals,
    /// All values are values of another path.
    SubsetOf,
    /// None of the values is one of another path.
    Disjoint,
    /// Each value is less than each one of another path.
    Less {
        or_equal: bool,
    },
    UniqueLang,
    /// The properties that a value can have.
    // bounded: by the statements of the shapes graph.
    Closed(HashSet<u64>),
    /// The properties that a value can have besides those that its types allow.
    // bounded: by the statements of the shapes graph.
    ClosedByTypes(HashSet<u64>),
    /// No other target node has the same values for all these properties.
    Unique {
        /// The place in [`Plan::unique`].
        number: u64,
        // bounded: by the statements of the shapes graph.
        properties: Vec<Id>,
    },
    /// The nodes about the statements with the values.
    Reifiers {
        /// `None` for a deactivated shape.
        shape: Option<ShapeUse>,
        /// The path of the shape. `None` if no statement has it.
        property: Option<Id>,
        /// Whether each statement needs one.
        required: bool,
    },
    Members(Members),
    List(ListTest),
    /// A query decides.
    Query(QueryKind),
}
/// What a list has to be like.
#[derive(Clone, Copy, Debug)]
pub(super) enum ListTest {
    AtLeast(Count),
    AtMost(Count),
    /// Whether no member may be there twice.
    Unique(bool),
    /// `None` for a deactivated shape.
    Members(Option<ShapeUse>),
}
/// Shapes that decide about a value.
#[derive(Debug)]
pub(super) struct Members {
    pub verdict: Verdict,
    /// `None` for a deactivated shape, which every node conforms to. For the qualified values,
    /// those after the first are shapes that a value must not conform to.
    // bounded: by the statements of the shapes graph.
    pub shapes: Vec<Option<ShapeUse>>,
}
/// How many of the shapes a value has to conform to, or how many values to the shape.
#[derive(Clone, Copy, Debug)]
pub(super) enum Verdict {
    All,
    None,
    Any,
    One,
    AtLeast(Count),
    AtMost(Count),
}
/// A shape that is ready for a graph.
#[derive(Debug)]
pub(super) struct Planned {
    pub path: Path,
    // bounded: by the statements of the shapes graph, as all below.
    pub targets: Vec<Target>,
    /// The shapes that a focus node has to conform to.
    pub conditions: Vec<usize>,
    /// Whether it depends on the focus node if the whole shape is used.
    pub is_optional: bool,
    /// At the places of the constraints of the shape.
    pub checks: Vec<Check>,
    /// The other paths of some checks, by the places of these.
    pub others: Vec<(usize, Path)>,
    /// Whether a node with a result of each constraint does not conform.
    pub matters: Vec<bool>,
    /// The shapes that the values are checked with.
    pub properties: Vec<usize>,
}
/// What a value has to be of one of the classes in a set.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Relation {
    Instance,
    /// The class itself, or one below it.
    Subclass,
}
/// Sets of classes, with what they are for.
#[derive(Debug, Default)]
pub(super) struct ClassSets {
    // bounded: by the statements of the shapes graph, as is the other one.
    numbers: HashMap<(Relation, Vec<Id>), u32>,
    pub sets: Vec<(Relation, Vec<Id>)>,
}
impl ClassSets {
    pub fn number(&mut self, relation: Relation, mut classes: Vec<Id>) -> u32 {
        classes.sort_unstable();
        classes.dedup();
        let set = (relation, classes);
        *self.numbers.entry(set).or_insert_with_key(|set| {
            self.sets.push(set.clone());
            self.sets.len() as u32 - 1
        })
    }
}

#[derive(Debug)]
pub(super) struct Plan {
    /// At the places of [`Shapes`].
    shapes: Vec<Planned>,
    /// By the number of the use. Shapes with a lower one give a shape focus nodes.
    layer_of: Vec<usize>,
    /// The shapes of each layer.
    pub layers: Vec<Vec<ShapeUse>>,
    /// Whether shapes decide anything.
    pub decides: bool,
    pub classes: ClassSets,
    /// If any shape is about lists.
    pub lists: Option<ListTerms>,
    pub types: TypeProperties,
    /// The places of the constraints that compare the target nodes of a shape with each other, and
    /// of the shapes.
    pub unique: Vec<(usize, usize)>,
    /// The constraints that are queries.
    pub queries: Vec<PlannedQuery>,
    /// The expressions of the shapes that calculate something, by the places of the shapes.
    // bounded: by the statements of the shapes graph.
    pub calculated: HashMap<usize, PlannedExpressions>,
    /// The terms that are `true` or `false`.
    // bounded: two spellings of each, and what stands for them.
    pub truth: HashMap<u64, bool>,
    /// `rdf:reifies`, if the data has it.
    pub reifies: Option<Id>,
    /// `sh:shape`, if the data has it.
    pub link: Option<Id>,
    /// The places of the shapes that the data can name, and which ones cannot be used yet.
    pub names: HashMap<Id, Vec<usize>>,
    pub unsupported: HashSet<usize>,
    /// Subclasses and their superclasses that the shapes graph has, by superclass.
    pub hierarchy: Vec<[Id; 2]>,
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
        let calculates = shapes.iter().any(|shape| shape.calculated().is_some());
        // A calculated value can be a term that no statement has.
        let basis = if calculates { Basis::Inferred } else { basis };
        let terms = Terms::look_up(lexicon, shapes, basis).await?;
        let plan = Self::with(&terms, shapes)?;
        if basis == Basis::Inferred {
            // Their values are then compared with those of the data, as for other constraints.
            let named = plan.queries.iter().flat_map(PlannedQuery::terms);
            let calculated = plan.calculated.values().flat_map(PlannedExpressions::terms);
            let named = named.chain(calculated);
            let named = named.map(|term| term.borrowed()).collect();
            Terms::enter(lexicon, named).await?;
        }
        Ok(plan)
    }
    /// The same with the terms that a graph has for those of the shapes: representatives, and
    /// other spellings of a value. `None` if it can have no others.
    pub async fn represented(
        lexicon: &Lexicon,
        shapes: &Shapes,
        graph: &mut Graph,
        view: &View,
    ) -> io::Result<Option<Self>> {
        if graph.classes().is_none() {
            return Ok(None);
        }
        let mut terms = Terms::look_up(lexicon, shapes, Basis::Inferred).await?;
        // bounded: by the shapes.
        let mut names: Vec<_> = terms.ids().map(|id| *id).collect();
        graph.standing(view).await?.replace(&mut names).await?;
        for (term, name) in terms.ids().zip(names) {
            *term = name;
        }
        // bounded: two spellings of each.
        let mut names: Vec<_> = terms.truth.iter().map(|(id, _)| *id).collect();
        graph.standing(view).await?.replace(&mut names).await?;
        let standing = names.into_iter().zip(&terms.truth);
        let standing: Vec<_> = standing.map(|(name, (_, is))| (name, *is)).collect();
        terms.truth.extend(standing);
        Self::with(&terms, shapes).map(Some)
    }
    fn with(terms: &Terms<'_>, shapes: &Shapes) -> io::Result<Self> {
        let mut classes = ClassSets::default();
        let plan = |shape| terms.planned(shape, shapes.disallowed(), &mut classes);
        let mut planned: Vec<_> = shapes.iter().map(plan).collect();
        let mut unique = Vec::new();
        for (shape, planned) in planned.iter_mut().enumerate() {
            for (place, check) in planned.checks.iter_mut().enumerate() {
                if let Check::Unique { number, .. } = check {
                    *number = unique.len() as u64;
                    unique.push((shape, place));
                }
            }
        }
        let layer_of = Self::layers(&planned);
        let count = layer_of.iter().max().map_or(0, |last| last + 1);
        let mut by_layer = vec![Vec::new(); count];
        for (number, layer) in layer_of.iter().enumerate() {
            by_layer[*layer].push(ShapeUse::from_number(number as u64));
        }
        let mut checks = planned.iter().flat_map(|shape| &shape.checks);
        let decides = checks.any(|check| {
            matches!(
                check,
                Check::Members(_)
                    | Check::List(ListTest::Members(Some(_)))
                    | Check::Reifiers { shape: Some(_), .. }
            )
        });
        let decides = decides
            || planned.iter().any(|shape| {
                let mut targets = shape.targets.iter();
                !shape.conditions.is_empty() || targets.any(|t| matches!(t, Target::Where(_)))
            });
        // bounded: by the statements of the shapes graph.
        let mut names: HashMap<_, Vec<_>> = HashMap::new();
        for (index, shape) in shapes.iter().enumerate() {
            if matches!(shape.id(), Term::Iri(_))
                && let Some(name) = terms.term(shape.id())
            {
                names.entry(name).or_default().push(index);
            }
        }
        let hierarchy = shapes.hierarchy().iter();
        let hierarchy =
            hierarchy.map(|[below, above]| Some([terms.iri(below)?, terms.iri(above)?]));
        let mut hierarchy: Vec<_> = hierarchy.flatten().collect();
        hierarchy.sort_unstable_by_key(|[below, above]| [*above, *below]);
        let queries = shapes.iter().enumerate();
        let queries = queries.flat_map(|(place, shape)| PlannedQuery::of(shape, place));
        let calculated = shapes.iter().enumerate().map(|(place, shape)| {
            let planned = PlannedExpressions::of(shape, terms.term(shape.id()))?;
            Ok::<_, io::Error>(planned.map(|planned| (place, planned)))
        });
        Ok(Self {
            calculated: calculated
                .filter_map(Result::transpose)
                .collect::<Result<_, _>>()?,
            queries: queries.collect::<io::Result<_>>()?,
            shapes: planned,
            layer_of,
            layers: by_layer,
            decides,
            classes,
            lists: terms.lists,
            truth: terms
                .truth
                .iter()
                .map(|(id, is)| (id.number(), *is))
                .collect(),
            unique,
            types: TypeProperties::new(terms, shapes.by_types()),
            reifies: terms.known.get(&reifies()).copied(),
            link: terms.known.get(&link()).copied(),
            names,
            unsupported: shapes.unsupported_places().collect(),
            hierarchy,
        })
    }
    pub fn shape(&self, shape: ShapeUse) -> &Planned {
        &self.shapes[shape.place()]
    }
    pub fn at(&self, place: usize) -> &Planned {
        &self.shapes[place]
    }
    pub const fn len(&self) -> usize {
        self.shapes.len()
    }
    /// The properties whose statements need a look at their reifiers.
    // bounded: by the statements of the shapes graph.
    pub fn reified_properties(&self) -> HashSet<u64> {
        let checks = self.shapes.iter().flat_map(|shape| &shape.checks);
        let properties = checks.filter_map(|check| match check {
            Check::Reifiers { property, .. } => property.map(Id::number),
            _ => None,
        });
        properties.collect()
    }
    /// Whether the shapes need a graph for queries.
    pub fn has_queries(&self) -> bool {
        !self.queries.is_empty() || !self.calculated.is_empty()
    }
    pub fn layer(&self, shape: ShapeUse) -> usize {
        self.layer_of[shape.number() as usize]
    }
    /// The longest way to each use of a shape from one that nothing refers to. There are no
    /// cycles.
    fn layers(shapes: &[Planned]) -> Vec<usize> {
        let below = |number: usize| {
            let shape = ShapeUse::from_number(number as u64);
            shapes[shape.place()].below(shape)
        };
        // bounded: by the statements of the shapes graph, as all here.
        let count = 2 * shapes.len();
        let mut references = vec![0_usize; count];
        for number in 0..count {
            below(number).for_each(|next| references[next.number() as usize] += 1);
        }
        let mut layers = vec![0; count];
        let mut open: Vec<_> = (0..count)
            .filter(|number| references[*number] == 0)
            .collect();
        while let Some(number) = open.pop() {
            for next in below(number).map(|next| next.number() as usize) {
                layers[next] = layers[next].max(layers[number] + 1);
                references[next] -= 1;
                if references[next] == 0 {
                    open.push(next);
                }
            }
        }
        layers
    }
}
impl Planned {
    /// Whether the only value is the focus node itself.
    pub const fn is_of_node(&self) -> bool {
        matches!(self.path, Path::Itself)
    }
    /// The shapes that get focus nodes from this one.
    fn below(&self, own: ShapeUse) -> impl Iterator<Item = ShapeUse> {
        let properties = self.properties.iter();
        let members = self.checks.iter().filter_map(|check| match check {
            Check::Members(members) => Some(members.shapes.as_slice()),
            Check::List(ListTest::Members(shape)) | Check::Reifiers { shape, .. } => {
                Some(std::slice::from_ref(shape))
            }
            _ => None,
        });
        let properties = properties.map(move |place| own.beside(*place));
        properties.chain(members.flatten().flatten().copied())
    }
}
