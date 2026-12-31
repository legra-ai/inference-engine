//! Descriptions of contradictions for people.
use super::{
    Short,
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

/// Gets the descriptions of the contradictions that end a strict run.
pub(crate) trait Announce: Sync {
    fn contradiction(&self, description: &str);
    /// There are more contradictions than those that were described.
    fn others(&self);
}
/// Writes terms and graphs in sentences.
pub(crate) struct Words(pub Handle);
impl Words {
    pub async fn term(&self, term: Id) -> io::Result<String> {
        Ok(Short(&self.0.text(term).await?).to_string())
    }
    pub async fn graph(&self, graph: GraphId) -> io::Result<String> {
        Ok(match graph.name() {
            None => "the default graph".to_owned(),
            Some(name) => format!("graph {}", self.term(name).await?),
        })
    }
}

/// Describes why a graph has no strict result.
pub(super) struct Contradictions {
    words: Words,
    graph: GraphId,
    announce: &'static dyn Announce,
    /// The first of the contradictions between facts, in the order of a report. The
    /// workers find them in any order.
    first: Option<Finding>,
    /// Whether there are others.
    several: bool,
}
impl Contradictions {
    pub const fn new(storage: Handle, graph: GraphId, announce: &'static dyn Announce) -> Self {
        Self {
            words: Words(storage),
            graph,
            announce,
            first: None,
            several: false,
        }
    }
    pub const fn words(&self) -> &Words {
        &self.words
    }
    fn remember(&mut self, violation: &OwlViolation<Id>) {
        let finding = Finding::of_violation(self.graph, violation);
        let first = self.first.get_or_insert(finding);
        self.several |= *first != finding;
        if finding.place() < first.place() {
            *first = finding;
        }
    }
    /// Describe a contradiction between facts, if there is one, and answer whether.
    pub async fn finish(&self) -> io::Result<bool> {
        let Some(finding) = &self.first else {
            return Ok(false);
        };
        let description = self.contradiction_of_facts(finding).await?;
        self.announce.contradiction(&description);
        if self.several {
            self.announce.others();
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
            kind => unreachable!("no inconsistency rule finds {}", kind.title()),
        })
    }
    async fn text(&self, term: Id) -> io::Result<String> {
        let term = self.words.0.spelling_in_graph(term).await?;
        self.words.term(term).await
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
/// Describes each contradiction of a strict run as it is found, except for those
/// of [`Contradictions::finish`].
impl Rdf12SourceDiagnosticSink for Contradictions {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<Id>) -> io::Result<()> {
        if let Rdf12SourceDiagnostic::OwlViolation(violation) = &diagnostic {
            self.remember(violation);
            return Ok(());
        }
        let description = self.contradiction(diagnostic).await?;
        self.announce.contradiction(&description);
        Ok(())
    }
}
impl EqualityConflicts<Store> for Contradictions {
    async fn record(
        &mut self,
        _: &mut Store,
        conflict: EqualityConflict<Id>,
    ) -> Result<(), ReasoningError<io::Error>> {
        let diagnostic = Rdf12SourceDiagnostic::EqualityConflict(conflict);
        let described = Rdf12SourceDiagnosticSink::record(self, diagnostic).await;
        described.map_err(ReasoningError::Storage)?;
        Err(ReasoningError::Inconsistent)
    }
}
impl OwlViolationSink for Contradictions {
    type Term = Id;
    type Error = io::Error;
    async fn record(&mut self, violation: OwlViolation<Id>) -> io::Result<()> {
        self.remember(&violation);
        Ok(())
    }
}
