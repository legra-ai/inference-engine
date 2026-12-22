//! Descriptions of contradictions for people.
use super::{
    finding::{Finding, FindingKind},
    id::{GraphId, Id},
    source::Store,
    store::Handle,
};
use crate::reasoning::{
    EqualityConflict, EqualityConflictReason, EqualityConflicts, OwlViolation, OwlViolationSink,
    Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, ReasoningError,
};
use std::io;

/// Printed prefix of one term, whose whole text can take a mebibyte.
const PRINTED_CHARACTERS: usize = 200;

/// Prints why a graph has no strict result.
pub(super) struct Printer {
    storage: Handle,
    graph: GraphId,
    /// The first of the contradictions between facts, in the order of a report. The
    /// workers find them in any order.
    first: Option<Finding>,
    /// Whether there are others.
    several: bool,
}
impl Printer {
    pub const fn new(storage: Handle, graph: GraphId) -> Self {
        Self {
            storage,
            graph,
            first: None,
            several: false,
        }
    }
    fn remember(&mut self, violation: &OwlViolation<Id>) {
        let finding = Finding::of_violation(self.graph, violation);
        let first = self.first.get_or_insert(finding);
        self.several |= *first != finding;
        if finding.place() < first.place() {
            *first = finding;
        }
    }
    /// Print a contradiction between facts, if there is one, and answer whether.
    pub async fn finish(&self) -> io::Result<bool> {
        let Some(finding) = &self.first else {
            return Ok(false);
        };
        eprintln!(
            "inconsistent: {}",
            self.contradiction_of_facts(finding).await?
        );
        if self.several {
            eprintln!("there are more contradictions; without --strict all are reported");
        }
        Ok(true)
    }
    async fn contradiction_of_facts(&self, finding: &Finding) -> io::Result<String> {
        use FindingKind as K;
        let [s, p, o] = finding.statement.unwrap_or([finding.member; 3]);
        let fact = format!(
            "{} {} {}",
            self.text(s).await?,
            self.text(p).await?,
            self.text(o).await?
        );
        let other = self.text(finding.member).await?;
        Ok(match finding.kind {
            K::EqualButStatedDifferent => {
                format!("{fact} contradicts that the two are stated to be different")
            }
            K::IrreflexiveProperty => {
                format!("{fact} contradicts that the property is irreflexive")
            }
            K::AsymmetricProperty => {
                format!("{fact} holds in both directions, but the property is asymmetric")
            }
            K::DisjointProperties => format!("{fact} also holds with {other}, a disjoint property"),
            K::DisjointClasses => {
                format!("{fact} contradicts that it is also in {other}, a disjoint class")
            }
            K::ComplementClasses => {
                format!("{fact} contradicts that it is also in {other}, the complement")
            }
            K::MemberOfNothing => format!("{fact}, which has no members"),
            K::NegativeAssertion => format!("{fact} is denied by the negative assertion {other}"),
            K::MaximumCardinality => format!("{fact} is a value where {other} allows none"),
            kind => unreachable!("no inconsistency rule finds {}", kind.counted()),
        })
    }
    pub async fn text(&self, term: Id) -> io::Result<String> {
        Ok(Self::shortened(&self.storage.text(term).await?))
    }
    /// The start of a text that is too long to print.
    pub fn shortened(text: &str) -> String {
        match text.char_indices().nth(PRINTED_CHARACTERS) {
            Some((end, _)) => format!("{}...", &text[..end]),
            None => text.to_owned(),
        }
    }
    pub async fn graph(&self, graph: GraphId) -> io::Result<String> {
        Ok(match graph.name() {
            None => "the default graph".to_owned(),
            Some(name) => format!("graph {}", self.text(name).await?),
        })
    }
    async fn equality(&self, conflict: EqualityConflict<Id>) -> io::Result<String> {
        use EqualityConflictReason as R;
        let [s, p, o] = conflict.statement;
        let ([first, second], why) = match conflict.reason {
            R::DeclaredDifferent(terms) => (terms, "are stated to be different"),
            R::DifferentValues(terms) => (terms, "have different values"),
            R::FixedMeanings(terms) => (terms, "each have a fixed meaning in RDF"),
            R::TooManyTerms(terms) => (
                terms,
                "are among terms that contradict each other, too many to find out which; \
                 raise --max-memory",
            ),
        };
        Ok(format!(
            "{} {} {} makes {} and {} equal, which {why}",
            self.text(s).await?,
            self.text(p).await?,
            self.text(o).await?,
            self.text(first).await?,
            self.text(second).await?,
        ))
    }
    async fn contradiction(&self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<String> {
        use Rdf12SourceDiagnostic as D;
        Ok(match diagnostic {
            D::IllTypedLiteral { occurrence, .. }
            | D::SelectedIllTypedLiteral { occurrence, .. } => {
                format!("ill-typed literal {}", self.text(occurrence.literal).await?)
            }
            D::DatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::SelectedDatatypeConflict(conflict) => format!(
                "{} is in two disjoint datatypes",
                self.text(conflict.member).await?
            ),
            D::EmptyValueIntersection { member, datatypes } => {
                // bounded: the finite datatype catalogue.
                let names: Vec<_> = datatypes.iter().map(|d| format!("<{}>", d.iri())).collect();
                format!(
                    "{} is in datatypes without a common value: {}",
                    self.text(member).await?,
                    names.join(", ")
                )
            }
            D::DatatypeAsValue { member, datatype } => format!(
                "the datatype {} is typed as a value of <{}>",
                self.text(member).await?,
                datatype.iri()
            ),
            D::LiteralOutsideDatatype { literal, datatype } => format!(
                "{} is typed by <{}>, which does not contain its value",
                self.text(literal).await?,
                datatype.iri()
            ),
            D::EqualityConflict(conflict) => self.equality(conflict).await?,
            D::OwlViolation(violation) => {
                let finding = Finding::of_violation(self.graph, &violation);
                self.contradiction_of_facts(&finding).await?
            }
            D::FalseDatatypeInclusion { subset, superset } => format!(
                "<{}> is stated to be a subclass of <{}>, which lacks some of its values",
                subset.iri(),
                superset.iri()
            ),
        })
    }
}
/// Prints each contradiction of a strict run to stderr as it is found, except for those
/// of [`Printer::finish`].
impl Rdf12SourceDiagnosticSink for Printer {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<()> {
        if let Rdf12SourceDiagnostic::OwlViolation(violation) = &diagnostic {
            self.remember(violation);
            return Ok(());
        }
        eprintln!("inconsistent: {}", self.contradiction(diagnostic).await?);
        Ok(())
    }
}
impl EqualityConflicts<Store> for Printer {
    async fn record(
        &mut self,
        _: &mut Store,
        conflict: EqualityConflict<Id>,
    ) -> Result<(), ReasoningError<io::Error>> {
        let diagnostic = Rdf12SourceDiagnostic::EqualityConflict(conflict);
        let printed = Rdf12SourceDiagnosticSink::record(self, diagnostic).await;
        printed.map_err(ReasoningError::Storage)?;
        Err(ReasoningError::Inconsistent)
    }
}
impl OwlViolationSink for Printer {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, violation: OwlViolation<Id>) -> io::Result<()> {
        self.remember(&violation);
        Ok(())
    }
}
