//! What a rule runs for.
use crate::shacl::{ShapeTarget, vocabulary as v};
use crate::sparql_rl::{BoundValue, PredicatePattern, Target, TermPattern, TriplePattern};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;

/// The nodes that a rule is for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Place {
    /// All of the graph at once.
    Global,
    Node(BoundValue),
    Pattern(Box<Target>),
}
impl Place {
    fn other() -> TermPattern {
        TermPattern::Variable(Target::way())
    }
    fn iri(text: &str) -> PredicatePattern {
        let iri = Iri::parse_owned(text.to_owned());
        PredicatePattern::Iri(iri.expect("the vocabulary has only IRIs"))
    }
    pub fn instances(object: TermPattern, class: Option<Iri<String>>) -> Target {
        let pattern = TriplePattern {
            subject: TermPattern::Variable(Target::node()),
            predicate: Self::iri(v::TYPE),
            object,
        };
        Target { pattern, class }
    }
    pub fn of(target: ShapeTarget) -> Self {
        let this = TermPattern::Variable(Target::node());
        let (subject, property, object) = match target {
            ShapeTarget::Node(Term::Iri(iri)) => return Self::Node(BoundValue::Iri(iri)),
            ShapeTarget::Node(Term::Literal(literal)) => {
                return Self::Node(BoundValue::Literal(literal));
            }
            ShapeTarget::Node(_) => unreachable!("the reader of targets refuses other nodes"),
            ShapeTarget::Class(class) => {
                return Self::Pattern(Box::new(Self::instances(Self::other(), Some(class))));
            }
            ShapeTarget::Where(_) => unreachable!("the reader of rules refuses it"),
            ShapeTarget::SubjectsOf(property) => (this, property, Self::other()),
            ShapeTarget::ObjectsOf(property) => (Self::other(), property, this),
        };
        Self::Pattern(Box::new(Target {
            pattern: TriplePattern {
                subject,
                predicate: PredicatePattern::Iri(property),
                object,
            },
            class: None,
        }))
    }
    /// The nodes that name the shape themselves.
    pub fn naming(shape: &Iri<String>) -> Self {
        Self::Pattern(Box::new(Target {
            pattern: TriplePattern {
                subject: TermPattern::Variable(Target::node()),
                predicate: Self::iri(v::SHAPE),
                object: TermPattern::Iri(shape.clone()),
            },
            class: None,
        }))
    }
}
