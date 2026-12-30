//! Where the paths of node expressions lead, and the instances of classes.
use super::{
    checks::PartName,
    choice::Choice,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::{EvaluationFailure, expression::Expression, vocabulary as v};
use crate::sparql_rl::{
    Element, Path, PathPattern, PathStart, PredicatePattern, RepeatedPath, Repetition, Target,
    TermPattern, TriplePattern,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::ShaclPath;

/// One property of a path, or a part of it with `*` or `+`, forwards or backwards.
#[derive(Clone)]
pub(super) struct Step<'p> {
    kind: StepKind<'p>,
    is_inverse: bool,
}
#[derive(Clone)]
enum StepKind<'p> {
    Property(&'p Iri<String>),
    Repeated(Path, PathStart),
}
impl Step<'_> {
    fn element(&self, here: TermPattern, next: TermPattern) -> Element {
        match &self.kind {
            StepKind::Property(property) => {
                let (subject, object) = match self.is_inverse {
                    true => (next, here),
                    false => (here, next),
                };
                Element::Triple(TriplePattern {
                    subject,
                    predicate: PredicatePattern::Iri((*property).clone()),
                    object,
                })
            }
            StepKind::Repeated(path, start) => {
                let path = path.clone();
                let pattern = PathPattern {
                    subject: here,
                    path: match self.is_inverse {
                        true => path.inverse(),
                        false => path,
                    },
                    object: next,
                };
                Element::Path(RepeatedPath::new(pattern, *start))
            }
        }
    }
}
/// Where a path leads from one node.
pub(super) struct PathEnds {
    /// `None` if no graph has such a path.
    pub nodes: Option<Choice>,
    pub can_be_empty: bool,
}
impl From<&ShaclPath> for Path {
    fn from(path: &ShaclPath) -> Self {
        let all = |paths: &[ShaclPath]| paths.iter().map(Self::from).collect();
        let repeated =
            |path: &ShaclPath, repetition| Self::Repeated(Box::new(path.into()), repetition);
        match path {
            ShaclPath::Predicate(property) => Self::Predicate(property.clone()),
            ShaclPath::Inverse(path) => Self::Inverse(Box::new((&**path).into())),
            ShaclPath::Sequence(paths) => Self::Sequence(all(paths)),
            ShaclPath::Alternative(paths) => Self::Alternative(all(paths)),
            ShaclPath::ZeroOrMore(path) => repeated(path, Repetition::ZeroOrMore),
            ShaclPath::OneOrMore(path) => repeated(path, Repetition::OneOrMore),
            ShaclPath::ZeroOrOne(path) => repeated(path, Repetition::ZeroOrOne),
        }
    }
}

impl Evaluation<'_> {
    /// The nodes at the end of a path.
    pub(super) fn path_values(
        &mut self,
        path: &ShaclPath,
        start: Option<&Expression>,
    ) -> Evaluated<Vec<Choice>> {
        let starts = self.starts(start)?;
        let ways = self.ways(path, false)?;
        self.refuse_too_many(starts.len().saturating_mul(ways.len()))?;
        let mut all = Vec::new();
        for start in &starts {
            for way in &ways {
                all.extend(self.walk(start.clone(), way)?);
            }
        }
        Ok(all)
    }
    /// The node from which a path starts, in as many choices as there are ways to it.
    pub(super) fn starts(&mut self, start: Option<&Expression>) -> Evaluated<Vec<Choice>> {
        match start {
            None => self.start(),
            Some(start) => {
                let failure = EvaluationFailure::SeveralFocusNodes;
                if self.length(start).is_some_and(|length| length > 1) {
                    return self.failing(PartName::Known(v::FOCUS_NODE), failure);
                }
                // Each choice is for other cases, or else the check finds two nodes.
                let starts = self.nodes(start)?;
                self.check(&PartName::Known(v::FOCUS_NODE), start, &starts, failure)?;
                // No statement has to have what is calculated. A path without a step ends there.
                let given = [Target::node(), Self::value_node()];
                let calculated = starts.iter().filter_map(Choice::calculated);
                self.bound
                    .extend(calculated.filter(|start| !given.contains(start)));
                Ok(starts)
            }
        }
    }
    /// The nodes to which a path leads from another one, each once, so that they can be counted.
    /// Not among them is a start without any statement, if the path can be empty.
    pub(super) fn ends(&mut self, path: &ShaclPath, start: TermPattern) -> Evaluated<PathEnds> {
        let mut ways = self.ways(path, false)?;
        let whole = Path::from(path);
        let can_be_empty = whole.can_be_empty();
        if can_be_empty || ways.len() > 1 {
            // A relation has each pair of nodes once, however many ways there are.
            let start = match can_be_empty {
                true => PathStart::Node,
                false => PathStart::Value,
            };
            ways = vec![vec![Step {
                kind: StepKind::Repeated(whole, start),
                is_inverse: false,
            }]];
        }
        let way = ways.first().expect("a path stands for a sequence");
        Ok(PathEnds {
            nodes: self.walk(Choice::of(start), way)?,
            can_be_empty,
        })
    }
    /// The sequences of properties that a path stands for.
    pub(super) fn ways<'p>(
        &self,
        path: &'p ShaclPath,
        is_inverse: bool,
    ) -> Evaluated<Vec<Vec<Step<'p>>>> {
        Ok(match path {
            ShaclPath::Predicate(property) => vec![vec![Step {
                kind: StepKind::Property(property),
                is_inverse,
            }]],
            ShaclPath::Inverse(path) => self.ways(path, !is_inverse)?,
            ShaclPath::Alternative(paths) => {
                let mut all = Vec::new();
                for path in paths {
                    all.extend(self.ways(path, is_inverse)?);
                    self.refuse_too_many(all.len())?;
                }
                all
            }
            ShaclPath::ZeroOrOne(path) => {
                let mut all = self.ways(path, is_inverse)?;
                all.push(Vec::new());
                all
            }
            ShaclPath::Sequence(paths) => {
                let mut all = vec![Vec::new()];
                let mut parts: Vec<_> = paths.iter().collect();
                if is_inverse {
                    parts.reverse();
                }
                for part in parts {
                    let ways = self.ways(part, is_inverse)?;
                    self.refuse_too_many(all.len().saturating_mul(ways.len()))?;
                    let longer = all
                        .iter()
                        .flat_map(|way| ways.iter().map(|next| [&way[..], next].concat()));
                    all = longer.collect();
                }
                all
            }
            ShaclPath::ZeroOrMore(_) | ShaclPath::OneOrMore(_) => vec![vec![Step {
                kind: StepKind::Repeated(path.into(), PathStart::Value),
                is_inverse,
            }]],
        })
    }
    /// `None` if no graph has such triples.
    pub(super) fn walk(&mut self, start: Choice, way: &[Step<'_>]) -> Evaluated<Option<Choice>> {
        let mut choice = start;
        for step in way {
            let next = TermPattern::Variable(self.fresh());
            let here = std::mem::replace(&mut choice.node, next.clone());
            match (&step.kind, &here) {
                (_, TermPattern::Variable(_) | TermPattern::Iri(_)) => {}
                (StepKind::Property(_), _) if step.is_inverse => {}
                // Nothing else is a subject.
                (StepKind::Property(_), _) => return Ok(None),
                (StepKind::Repeated(..), TermPattern::Triple(_)) => {
                    return self.unsupported(v::PATH_VALUES);
                }
                // Without a step, it leads from a literal to itself.
                (StepKind::Repeated(..), _) => {}
            }
            choice.elements.push(step.element(here, next).here());
        }
        Ok(Some(choice))
    }
    pub(super) fn instances(&mut self, classes: &Expression) -> Evaluated<Vec<Choice>> {
        let Some(classes) = self.constants(classes) else {
            return self.unsupported(v::INSTANCES_OF);
        };
        if classes.iter().any(|class| !matches!(class, Term::Iri(_))) {
            return self.failing(PartName::Known(v::INSTANCES_OF), EvaluationFailure::NoClass);
        }
        let classes = classes.into_iter().filter_map(|class| match class {
            Term::Iri(class) => Some(class),
            _ => None,
        });
        let choices = classes.map(|class| {
            let node = self.fresh();
            let target = Target::instances(node.clone(), self.fresh(), class.clone());
            Ok(Choice {
                elements: vec![Element::Target(target).here()],
                node: TermPattern::Variable(node),
            })
        });
        choices.collect()
    }
}
