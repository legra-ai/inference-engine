//! The identifiers of the terms that shapes name.
use super::{
    Basis, Check, TermTest,
    lists::ListTerms,
    paths::{Path, Route},
    plan::{ClassSets, ListTest, Members, Planned, Relation, Target, Verdict},
    shape_use::ShapeUse,
};
use crate::{
    engine::{
        id::Id,
        rdf::BlankLabels,
        store::{Batch, EncodedTerm, lexicon::Lexicon},
    },
    shacl::{
        Borrowed as _, Constraint, Count, DisallowedSeverities, Nested, QueryKind, Shape,
        ShapeIndex, ShapeTarget, Shapes, ValueTest, vocabulary as v,
    },
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::{Closedness, Component, ShaclPath};
use std::{collections::HashMap, io, iter};

/// The property by which a node of the data names a shape for itself.
pub(super) fn link() -> Term<&'static str> {
    let iri = Iri::parse("http://www.w3.org/ns/shacl#shape");
    Term::Iri(iri.expect("the vocabulary has valid names"))
}

/// The property of the nodes that say something about a statement.
pub(super) fn reifies() -> Term<&'static str> {
    let iri = Iri::parse(v::REIFIES);
    Term::Iri(iri.expect("the vocabulary has valid names"))
}

/// The term that an IRI is.
fn named(iri: &Iri<String>) -> Term<&str> {
    Term::Iri(iri.borrow())
}

/// The identifiers of the terms that shapes name.
pub(super) struct Terms<'s> {
    // bounded: by the statements of the shapes graph.
    pub known: HashMap<Term<&'s str>, Id>,
    /// If any shape is about lists.
    pub lists: Option<ListTerms>,
    /// Those that are `true` or `false`, if any shape needs to know.
    // bounded: two spellings of each, and what stands for them.
    pub truth: Vec<(Id, bool)>,
}
impl<'s> Terms<'s> {
    pub async fn look_up(lexicon: &Lexicon, shapes: &'s Shapes, basis: Basis) -> io::Result<Self> {
        // bounded: by the statements of the shapes graph, as are the others.
        let mut wanted = Vec::new();
        // A focus node needs an identifier even if the data does not mention it. So does a
        // class between two others. Of two equal literals the first one that is entered can
        // stand for both, so these are in the order of the shapes and not in one that changes
        // from run to run.
        let mut needed = Vec::new();
        needed.extend(shapes.hierarchy().iter().flatten().map(named));
        wanted.push(link());
        wanted.push(reifies());
        for allowing in &shapes.by_types().0 {
            wanted.push(allowing.id.borrowed());
            wanted.extend(allowing.properties.iter().map(named));
        }
        wanted.extend(shapes.deactivated().iter().map(named));
        for shape in shapes.iter() {
            wanted.extend(matches!(shape.id(), Term::Iri(_)).then(|| shape.id().borrowed()));
            // It is the focus node of the expressions for its target nodes.
            let calculated = shape.calculated();
            if calculated.is_some_and(|calculated| !calculated.targets.is_empty()) {
                needed.push(shape.id().borrowed());
            }
            for path in shape.path().into_iter().chain(shape.other_paths()) {
                Self::of_path(path, &mut wanted);
            }
            for target in shape.targets() {
                match target {
                    ShapeTarget::Node(node) => needed.push(node.borrowed()),
                    ShapeTarget::Class(iri)
                    | ShapeTarget::SubjectsOf(iri)
                    | ShapeTarget::ObjectsOf(iri) => wanted.push(named(iri)),
                    ShapeTarget::Where(_) => {}
                }
            }
            for constraint in shape.constraints() {
                match constraint {
                    Component::Class(names)
                    | Component::RootClass(names)
                    | Component::UniqueValuesFor(names) => {
                        wanted.extend(names.iter().map(named));
                    }
                    Component::HasValue(value) => wanted.push(value.borrowed()),
                    Component::In(members) => wanted.extend(members.iter().map(Term::borrowed)),
                    Component::Closed {
                        ignored_properties, ..
                    } => wanted.extend(ignored_properties.iter().map(named)),
                    _ => {}
                }
            }
        }
        let mut constraints = shapes.iter().flat_map(Shape::constraints);
        let lists = if constraints.any(Self::is_about_lists) {
            Some(ListTerms {
                first: lexicon.resolve_iri(v::FIRST).await?,
                rest: lexicon.resolve_iri(v::REST).await?,
                nil: lexicon.resolve_iri(v::NIL).await?,
            })
        } else {
            None
        };
        if basis == Basis::Inferred {
            needed.append(&mut wanted);
        }
        let mut known = HashMap::new();
        let (batch, terms) = Self::batch(lexicon, wanted)?;
        let ids = lexicon.known(batch).await?;
        known.extend(terms.filter_map(|(term, place)| Some((term, ids[place as usize]?))));
        known.extend(Self::enter(lexicon, needed).await?);
        let mut calculated = shapes.iter().filter_map(Shape::calculated);
        let mut queries = shapes.iter().flat_map(Shape::queries);
        let truth = if calculated.any(|calculated| !calculated.switches.is_empty())
            || queries.any(|query| query.body.kind() == QueryKind::Expression)
        {
            let spellings = [("true", true), ("1", true), ("false", false), ("0", false)];
            // bounded: four.
            let mut truth = Vec::new();
            for (text, is) in spellings {
                let datatype = Iri::parse_owned(v::XSD_BOOLEAN.to_owned());
                let datatype = datatype.expect("the vocabulary has only IRIs");
                let term = Literal::typed(text, datatype).expect("the datatype has no language");
                let term: Term = Term::Literal(term);
                let entered = Terms::enter(lexicon, vec![term.borrowed()]).await?;
                truth.extend(entered.into_iter().map(|(_, id)| (id, is)));
            }
            truth
        } else {
            Vec::new()
        };
        Ok(Self {
            known,
            lists,
            truth,
        })
    }
    /// Put terms into the dictionary. Those that it has keep their identifiers.
    pub async fn enter(
        lexicon: &Lexicon,
        terms: Vec<Term<&'s str>>,
    ) -> io::Result<Vec<(Term<&'s str>, Id)>> {
        let (batch, terms) = Self::batch(lexicon, terms)?;
        let ids = lexicon.resolve(&[batch.seal()]).await?.swap_remove(0);
        Ok(terms
            .map(|(term, place)| (term, ids[place as usize]))
            .collect())
    }
    const fn is_about_lists(constraint: &Constraint) -> bool {
        matches!(
            constraint,
            Component::MemberShape(_)
                | Component::MinListLength(_)
                | Component::MaxListLength(_)
                | Component::UniqueMembers(_)
        )
    }
    /// All identifiers, to put others in their place.
    pub fn ids(&mut self) -> impl Iterator<Item = &mut Id> {
        let lists = self.lists.iter_mut();
        let lists = lists.flat_map(|lists| [&mut lists.first, &mut lists.rest, &mut lists.nil]);
        self.known.values_mut().chain(lists)
    }
    /// The terms and their places in a batch.
    fn batch(
        lexicon: &Lexicon,
        terms: Vec<Term<&'s str>>,
    ) -> io::Result<(Batch, impl Iterator<Item = (Term<&'s str>, u32)>)> {
        let mut batch = lexicon.batch();
        let mut places = Vec::with_capacity(terms.len());
        for term in terms {
            let encoded = EncodedTerm::new(&term, BlankLabels::Kept, lexicon.limits())?;
            places.push((term, batch.encoded(&encoded)?));
        }
        Ok((batch, places.into_iter()))
    }
    pub fn iri(&self, iri: &Iri<String>) -> Option<Id> {
        self.known.get(&named(iri)).copied()
    }
    pub fn term(&self, term: &Term) -> Option<Id> {
        self.known.get(&term.borrowed()).copied()
    }
    /// The properties of a path, which is not nested deep.
    fn of_path(path: &'s ShaclPath, wanted: &mut Vec<Term<&'s str>>) {
        match path {
            ShaclPath::Predicate(iri) => wanted.push(named(iri)),
            ShaclPath::Sequence(paths) | ShaclPath::Alternative(paths) => {
                paths.iter().for_each(|path| Self::of_path(path, wanted));
            }
            ShaclPath::Inverse(path)
            | ShaclPath::ZeroOrMore(path)
            | ShaclPath::OneOrMore(path)
            | ShaclPath::ZeroOrOne(path) => Self::of_path(path, wanted),
        }
    }
    fn path(&self, path: &ShaclPath) -> Path {
        Path::from(Route::new(path, false, &|iri| self.iri(iri)))
    }
    pub fn planned(
        &self,
        shape: &Shape,
        disallowed: &DisallowedSeverities,
        classes: &mut ClassSets,
    ) -> Planned {
        let mut set = |relation, names: &mut dyn Iterator<Item = &Iri<String>>| {
            let names = names.filter_map(|name| self.iri(name));
            classes.number(relation, names.collect())
        };
        let targets = shape.targets().iter().filter_map(|target| {
            Some(match target {
                ShapeTarget::Node(node) => Target::Node(self.term(node)?),
                ShapeTarget::Class(class) => {
                    Target::Class(set(Relation::Instance, &mut iter::once(class)))
                }
                ShapeTarget::SubjectsOf(property) => Target::SubjectsOf(self.iri(property)?),
                ShapeTarget::ObjectsOf(property) => Target::ObjectsOf(self.iri(property)?),
                ShapeTarget::Where(shape) => Target::Where(shape.map(ShapeIndex::place)),
            })
        });
        let targets = targets.collect();
        let checks = shape.constraints().iter().zip(shape.nested());
        let checks = checks.map(|(constraint, nested)| match constraint {
            Component::Class(names) => Check::Class(set(Relation::Instance, &mut names.iter())),
            Component::RootClass(names) => {
                Check::RootClass(set(Relation::Subclass, &mut names.iter()))
            }
            Component::ReifierShape {
                reification_required,
                ..
            } => {
                let nested = nested.members()[0];
                Check::Reifiers {
                    shape: nested.map(|shape| ShapeUse::deciding(shape.place())),
                    property: match shape.path() {
                        Some(ShaclPath::Predicate(property)) => self.iri(property),
                        _ => None,
                    },
                    required: *reification_required == Some(true),
                }
            }
            other => self.check(other, nested),
        });
        let queries = shape
            .queries()
            .iter()
            .map(|query| Check::Query(query.body.kind()));
        let others = shape.constraints().iter().enumerate();
        let others =
            others.filter_map(|(place, other)| Some((place, self.path(Shape::other_path(other)?))));
        let severities = (0..shape.constraints().len() + shape.queries().len())
            .map(|place| shape.severity_of(place));
        let matters = severities.map(|severity| disallowed.has(severity));
        let calculated = shape.calculated();
        Planned {
            path: shape.path().map_or(Path::Itself, |path| self.path(path)),
            checks: checks.chain(queries).collect(),
            others: others.collect(),
            matters: matters.collect(),
            targets,
            conditions: shape.conditions().iter().map(|c| c.place()).collect(),
            is_optional: !shape.conditions().is_empty()
                || calculated.is_some_and(|calculated| !calculated.switches.is_empty()),
            properties: shape
                .properties()
                .iter()
                .map(|index| index.place())
                .collect(),
        }
    }
    fn check(&self, constraint: &Constraint, nested: &Nested) -> Check {
        let members = |verdict| {
            let shapes = nested.members().iter().chain(nested.siblings());
            let shapes = shapes.map(|shape| shape.map(|shape| ShapeUse::deciding(shape.place())));
            Check::Members(Members {
                verdict,
                shapes: shapes.collect(),
            })
        };
        match constraint {
            Component::MinCount(count) => Check::MinCount(*count),
            Component::MaxCount(count) => Check::MaxCount(*count),
            Component::HasValue(value) => Check::HasValue(self.term(value)),
            Component::In(members) => {
                Check::In(members.iter().filter_map(|term| self.term(term)).collect())
            }
            Component::Equals(_) => Check::Equals,
            Component::SubsetOf(_) => Check::SubsetOf,
            Component::Disjoint(_) => Check::Disjoint,
            Component::LessThan(_) => Check::Less { or_equal: false },
            Component::LessThanOrEquals(_) => Check::Less { or_equal: true },
            Component::UniqueLang(_) => Check::UniqueLang,
            Component::Closed {
                closedness,
                ignored_properties,
            } => {
                let allowed = ignored_properties.iter().filter_map(|iri| self.iri(iri));
                let allowed = allowed.map(Id::number).collect();
                match closedness {
                    Closedness::ByTypes => Check::ClosedByTypes(allowed),
                    _ => Check::Closed(allowed),
                }
            }
            Component::UniqueValuesFor(names) => Check::Unique {
                number: 0,
                properties: names.iter().filter_map(|name| self.iri(name)).collect(),
            },
            Component::Node(_) | Component::And(_) => members(Verdict::All),
            Component::Not(_) => members(Verdict::None),
            Component::Or(_) => members(Verdict::Any),
            Component::Xone(_) => members(Verdict::One),
            Component::MinListLength(count) => Check::List(ListTest::AtLeast(*count)),
            Component::MaxListLength(count) => Check::List(ListTest::AtMost(*count)),
            Component::UniqueMembers(is_on) => Check::List(ListTest::Unique(*is_on)),
            Component::MemberShape(_) => {
                let shape = nested.members()[0];
                let shape = shape.map(|shape| ShapeUse::deciding(shape.place()));
                Check::List(ListTest::Members(shape))
            }
            Component::SomeValue(_) => members(Verdict::AtLeast(Count::ONE)),
            Component::QualifiedValueShape {
                min_count,
                max_count,
                ..
            } => {
                let least = min_count.map(Verdict::AtLeast);
                let most = max_count.map(Verdict::AtMost);
                members(least.or(most).expect("the reader gives each limit"))
            }
            other => {
                let test = ValueTest::of(other).expect("the reader refuses all other constraints");
                Check::Value(TermTest::new(other, test))
            }
        }
    }
}
