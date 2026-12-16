use super::{Rdfs12FragmentRefutation, Rdfs12FragmentRestriction};
use crate::reasoning::{LiteralRole, TermOccurrence, TermPosition};
use rdf_reasoning::{Rdf12ContainerProperty, Rdf12Datatype};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum IriKind {
    Ordinary,
    Type,
    Property,
    Statement,
    ReificationField,
    Member,
    ContainerProperty,
    Datatype(Rdf12Datatype),
    Resource,
    Class,
    LegacyPropertyClass,
    Proposition,
    SubClass,
    SubProperty,
    Domain,
    Range,
    Numeric(rdf_reasoning::RdfNumericLiteralRuleId),
    DatatypeClass,
    LiteralClass,
    Reserved,
}
impl IriKind {
    pub(super) fn inspect(iri: &str) -> Self {
        if iri == "http://www.w3.org/1999/02/22-rdf-syntax-ns#type" {
            Self::Type
        } else if iri == "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property" {
            Self::Property
        } else if iri == "http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement" {
            Self::Statement
        } else if matches!(
            iri,
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#subject"
                | "http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate"
                | "http://www.w3.org/1999/02/22-rdf-syntax-ns#object"
        ) {
            Self::ReificationField
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Resource" {
            Self::Resource
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Class" {
            Self::Class
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Property" {
            // This unconstrained legacy name is not rdf:Property.
            Self::LegacyPropertyClass
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Proposition" {
            Self::Proposition
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#subClassOf" {
            Self::SubClass
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#subPropertyOf" {
            Self::SubProperty
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#domain" {
            Self::Domain
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#range" {
            Self::Range
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#member" {
            Self::Member
        } else if let Some(datatype) = Rdf12Datatype::recognize_iri(iri) {
            Self::Datatype(datatype)
        } else if Rdf12ContainerProperty::try_new(iri).is_ok() {
            Self::ContainerProperty
        } else if let Some(id) = [
            rdf_reasoning::RdfNumericLiteralRuleId::Integer,
            rdf_reasoning::RdfNumericLiteralRuleId::Decimal,
        ]
        .into_iter()
        .find(|id| id.datatype_iri() == iri)
        {
            Self::Numeric(id)
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Datatype" {
            Self::DatatypeClass
        } else if iri == "http://www.w3.org/2000/01/rdf-schema#Literal" {
            Self::LiteralClass
        } else if is_reserved_iri(iri) {
            Self::Reserved
        } else {
            Self::Ordinary
        }
    }
}
pub(super) struct Inspection {
    pub restriction: Option<Rdfs12FragmentRestriction>,
    pub iri: Option<IriKind>,
}
impl Inspection {
    pub(super) fn non_iri(restriction: Option<Rdfs12FragmentRestriction>) -> Self {
        Self {
            restriction,
            iri: None,
        }
    }
}

pub(super) struct TargetEvidence<T> {
    // bounded: the current root subject and first refutation, two fixed-size records.
    subject: Option<TermOccurrence<T>>,
    type_predicate: bool,
    pub refutation: Option<Rdfs12FragmentRefutation<T>>,
    pub has_property_candidate: bool,
    pub has_triple_term_candidate: bool,
}
impl<T: Clone> TargetEvidence<T> {
    pub(super) const fn new() -> Self {
        Self {
            subject: None,
            type_predicate: false,
            refutation: None,
            has_property_candidate: false,
            has_triple_term_candidate: false,
        }
    }
    pub(super) fn observe(&mut self, occurrence: &TermOccurrence<T>, iri: Option<IriKind>) {
        if occurrence.role != LiteralRole::TargetContext {
            return;
        }
        let mut path = occurrence.path.positions();
        let root = *path.next().expect("occurrence paths are nonempty");
        if path.next().is_some() {
            if occurrence.is_predicate() && iri == Some(IriKind::Ordinary) {
                self.has_triple_term_candidate = true;
            }
            return;
        } // Quoted contents are not asserted constraints.
        match root {
            TermPosition::Subject => {
                self.subject = (iri == Some(IriKind::Ordinary)).then(|| occurrence.clone());
                self.type_predicate = false;
            }
            TermPosition::Predicate => self.type_predicate = iri == Some(IriKind::Type),
            TermPosition::Object => {
                if self.type_predicate && self.subject.is_some() && iri == Some(IriKind::Property) {
                    self.has_property_candidate = true;
                }
                if self.type_predicate
                    && self.refutation.is_none()
                    && let Some(subject) = &self.subject
                    && let Some(IriKind::Datatype(datatype)) = iri
                {
                    self.refutation = Some(Rdfs12FragmentRefutation::DefaultDatatypeMembership {
                        datatype,
                        occurrence: subject.clone(),
                    });
                }
                self.subject = None;
            }
        }
    }
}
pub(super) fn is_reserved_iri(iri: &str) -> bool {
    // bounded: exactly the three reserved namespace prefixes in the admission proof.
    [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
        "http://www.w3.org/2000/01/rdf-schema#",
        "http://www.w3.org/2001/XMLSchema#",
    ]
    .iter()
    .any(|prefix| iri.starts_with(prefix))
}
