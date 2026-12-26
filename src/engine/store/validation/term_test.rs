use crate::{
    engine::{
        datatypes::Mentions,
        id::{Id, TermClass},
    },
    shacl::{Constraint, ValueTest},
};
use rdf_reasoning::RdfMappedDatatypeSet;
use rdf_structural_model::Term;
use shacl_structural_model::{Component, NodeKind, NodeKindParameter};

/// A constraint that depends on nothing but the value. The identifier of a value often says
/// enough, so that its text is not read.
#[derive(Debug)]
pub(super) struct TermTest {
    test: ValueTest,
    needs: Needs,
}
/// What decides without the text.
#[derive(Debug)]
enum Needs {
    /// The kind of node says it all.
    Kind(NodeKindParameter),
    /// A valid literal of one of these datatypes.
    Datatype(RdfMappedDatatypeSet),
    /// Some literal.
    Literal,
    /// A literal or an IRI.
    Text,
    /// Any other node conforms.
    LiteralOnly,
}
impl TermTest {
    pub fn new(constraint: &Constraint, test: ValueTest) -> Self {
        let needs = match constraint {
            Component::NodeKind(kinds) => Needs::Kind(kinds.clone()),
            Component::Datatype(names) => {
                let known = names
                    .iter()
                    .filter_map(|name| Mentions::datatype(name.as_str()));
                Needs::Datatype(known.collect())
            }
            Component::MinLength(_) | Component::MaxLength(_) | Component::Pattern { .. } => {
                Needs::Text
            }
            Component::SingleLine(_) => Needs::LiteralOnly,
            _ => Needs::Literal,
        };
        Self { test, needs }
    }
    /// Whether a value conforms, if its text is not needed to know that.
    pub fn quickly(&self, value: Id) -> Option<bool> {
        let class = value.class();
        match &self.needs {
            Needs::Kind(kinds) => Some(kinds.iter().any(|kind| Self::is_of_kind(class, *kind))),
            Needs::Datatype(datatypes) => match class {
                TermClass::Literal(Some(datatype)) => Some(datatypes.contains(datatype)),
                TermClass::UncertainLiteral(datatype) if datatypes.contains(datatype) => None,
                // Its datatype is one that no datatype map can contain.
                TermClass::Literal(None) => None,
                _ => Some(false),
            },
            Needs::Literal => (!class.is_literal()).then_some(false),
            Needs::LiteralOnly => (!class.is_literal()).then_some(true),
            Needs::Text => {
                let is_iri = matches!(class, TermClass::Iri | TermClass::ContainerIri);
                (!is_iri && !class.is_literal()).then_some(false)
            }
        }
    }
    pub fn accepts(&self, value: &Term<&str>) -> bool {
        self.test.accepts(value)
    }
    fn is_of_kind(class: TermClass, kind: NodeKind) -> bool {
        use NodeKind::{
            BlankNode, BlankNodeOrIri, BlankNodeOrLiteral, Iri, IriOrLiteral, Literal, TripleTerm,
        };
        match class {
            TermClass::Iri | TermClass::ContainerIri => {
                matches!(kind, Iri | BlankNodeOrIri | IriOrLiteral)
            }
            TermClass::Blank | TermClass::Witness => {
                matches!(kind, BlankNode | BlankNodeOrIri | BlankNodeOrLiteral)
            }
            TermClass::Literal(_) | TermClass::UncertainLiteral(_) => {
                matches!(kind, Literal | BlankNodeOrLiteral | IriOrLiteral)
            }
            TermClass::Triple => kind == TripleTerm,
            TermClass::Structure => false,
        }
    }
}
