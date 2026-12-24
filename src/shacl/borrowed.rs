use iri_rfc3987::Iri;
use rdf_structural_model::{Subject, Term, Triple};

/// Terms without a copy of their text. The model's own way leaves a reference in place of the
/// extensions, which no term here has.
pub(crate) trait Borrowed {
    fn of(iri: &Iri<String>) -> Term<&str>;
    fn borrowed(&self) -> Term<&str>;
}
impl Borrowed for Term {
    fn of(iri: &Iri<String>) -> Term<&str> {
        Term::Iri(iri.borrow())
    }
    fn borrowed(&self) -> Term<&str> {
        match self {
            Self::Iri(iri) => Term::Iri(iri.borrow()),
            Self::BlankNode(node) => Term::BlankNode(node.as_ref()),
            Self::Literal(literal) => Term::Literal(literal.as_ref()),
            Self::Triple(triple) => {
                let subject = match triple.subject() {
                    Subject::Iri(iri) => Subject::Iri(iri.borrow()),
                    Subject::BlankNode(node) => Subject::BlankNode(node.as_ref()),
                    Subject::Extension(never) => match *never {},
                };
                let object = triple.object().borrowed();
                let borrowed = Triple::new(subject, triple.predicate().borrow(), object);
                Term::Triple(Box::new(borrowed))
            }
            Self::Extension(never) => match *never {},
        }
    }
}
