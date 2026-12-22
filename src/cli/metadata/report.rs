//! Findings as a SHACL validation report.
use super::{
    describe::{Metadata, Statements},
    personal::Sighting,
    vocab::{dcterms, issue, sh},
};
use crate::cli::{
    finding::{Finding, FindingKind},
    id::{Id, TermClass},
    output::Output,
};
use oxrdf::{Literal, NamedNode, NamedNodeRef, vocab::rdf};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::io;

impl FindingKind {
    /// The kind of issue. SHACL defines the first, and the EKGF Data Quality Ontology
    /// the others.
    const fn issue(self) -> NamedNodeRef<'static> {
        match self {
            Self::IllTypedLiteral => sh::DATATYPE_CONSTRAINT_COMPONENT,
            Self::LiteralOutsideDatatype => issue::VALUE_OUTSIDE_DATATYPE,
            Self::DatatypeAsValue => issue::DATATYPE_USED_AS_VALUE,
            Self::FalseDatatypeInclusion => issue::FALSE_DATATYPE_INCLUSION,
            Self::EmptyValueIntersection => issue::NO_COMMON_DATATYPE_VALUE,
            Self::EqualButStatedDifferent => issue::SAME_AND_DIFFERENT,
            Self::EqualLiteralsWithDifferentValues => issue::EQUAL_LITERALS_WITH_DIFFERENT_VALUES,
            Self::EqualTermsWithFixedMeanings => issue::EQUAL_TERMS_WITH_FIXED_MEANINGS,
            Self::TooManyContradictingTerms => issue::UNRESOLVED_CONTRADICTIONS,
            Self::IrreflexiveProperty => issue::IRREFLEXIVE_PROPERTY_WITH_SELF,
            Self::AsymmetricProperty => issue::ASYMMETRIC_PROPERTY_BOTH_WAYS,
            Self::DisjointProperties => issue::DISJOINT_PROPERTIES_SHARE_PAIR,
            Self::DisjointClasses => issue::MEMBER_OF_DISJOINT_CLASSES,
            Self::ComplementClasses => issue::MEMBER_OF_CLASS_AND_COMPLEMENT,
            Self::MemberOfNothing => issue::MEMBER_OF_NOTHING,
            Self::NegativeAssertion => issue::DENIED_STATEMENT_HOLDS,
            Self::MaximumCardinality => issue::VALUE_WHERE_NONE_ALLOWED,
            Self::UncheckedLiteral => issue::UNCHECKED_LITERAL,
        }
    }
    const fn severity(self) -> NamedNodeRef<'static> {
        match self {
            Self::UncheckedLiteral => sh::WARNING,
            _ => sh::VIOLATION,
        }
    }
    fn message(self, datatypes: RdfMappedDatatypeSet) -> String {
        // bounded: the finite datatype catalogue.
        let names: Vec<_> = datatypes
            .iter()
            .map(|datatype| format!("<{}>", datatype.iri()))
            .collect();
        let names = names.join(", ");
        match self {
            Self::IllTypedLiteral => format!("The lexical form is not valid for {names}."),
            Self::LiteralOutsideDatatype => {
                format!("The value is required to be in {names}, but is not in it.")
            }
            Self::DatatypeAsValue => {
                format!("A datatype is typed as a value of {names}.")
            }
            Self::FalseDatatypeInclusion => {
                format!(
                    "The datatype is stated to be a subclass of {names}, which lacks some of its values."
                )
            }
            Self::EmptyValueIntersection => {
                format!("The resource is in datatypes without a common value: {names}.")
            }
            Self::EqualButStatedDifferent => {
                "The statement makes two terms equal that are stated to be different.".to_owned()
            }
            Self::EqualLiteralsWithDifferentValues => {
                "The statement makes two literals with different values equal.".to_owned()
            }
            Self::EqualTermsWithFixedMeanings => {
                "The statement makes two terms equal that each have a fixed meaning in RDF."
                    .to_owned()
            }
            Self::TooManyContradictingTerms => "The statement is one of many that make terms \
                 equal and contradict each other. They are too many to find out which with this \
                 --max-memory, so none of these terms are made equal."
                .to_owned(),
            Self::IrreflexiveProperty => "The property is irreflexive, so it cannot relate a term to itself.".to_owned(),
            Self::AsymmetricProperty => "The property is asymmetric, but the statement holds in both directions.".to_owned(),
            Self::DisjointProperties => "The statement also holds with the property of the source constraint, which is disjoint with this one.".to_owned(),
            Self::DisjointClasses => "The term is also in the class of the source constraint, which is disjoint with this one.".to_owned(),
            Self::ComplementClasses => "The term is also in the class of the source constraint, which is the complement of this one.".to_owned(),
            Self::MemberOfNothing => "No term can be in owl:Nothing.".to_owned(),
            Self::NegativeAssertion => "The source constraint is a negative property assertion that denies the statement.".to_owned(),
            Self::MaximumCardinality => "The term is in the class of the source constraint, whose members have no such value.".to_owned(),
            Self::UncheckedLiteral => {
                format!("The literal is too large to check against {names}.")
            }
        }
    }
}

/// Writes one report, result by result.
pub(in crate::cli) struct Report<'m> {
    metadata: &'m Metadata,
    report: NamedNode,
    results: u64,
}
impl<'m> Report<'m> {
    pub fn start(metadata: &'m Metadata, output: &mut Output, conforms: bool) -> io::Result<Self> {
        let out = &mut Statements::new(&metadata.run, output);
        let report = metadata.product("report", out)?;
        out.state(&report, rdf::TYPE, sh::VALIDATION_REPORT)?;
        out.state(&report, sh::CONFORMS, Literal::from(conforms))?;
        Ok(Self {
            metadata,
            report,
            results: 0,
        })
    }
    /// Warn that the run's own metadata holds personal data, by kind only.
    pub fn personal(&mut self, output: &mut Output, sighting: &Sighting) -> io::Result<()> {
        let result = self.metadata.part("result", self.results);
        self.results += 1;
        let out = &mut Statements::new(&self.metadata.run, output);
        out.state(&self.report, sh::RESULT, result.clone())?;
        out.state(&result, rdf::TYPE, sh::VALIDATION_RESULT)?;
        out.state(&result, sh::FOCUS_NODE, sighting.focus.clone())?;
        out.state(&result, sh::RESULT_PATH, sighting.path.clone())?;
        out.state(&result, sh::RESULT_SEVERITY, sh::WARNING)?;
        out.state(
            &result,
            sh::SOURCE_CONSTRAINT_COMPONENT,
            issue::UNDECLARED_PERSONAL_DATA,
        )?;
        let message = Literal::new_simple_literal(sighting.kind.message());
        out.state(&result, sh::RESULT_MESSAGE, message)
    }
    /// Add the result of one finding. `text` gives the N-Triples form of a term.
    pub fn result<'t>(
        &mut self,
        output: &mut Output,
        finding: &Finding,
        text: impl Fn(Id) -> &'t str,
    ) -> io::Result<()> {
        let result = self.metadata.part("result", self.results);
        self.results += 1;
        let report = &self.report;
        let out = &mut Statements::new(&self.metadata.run, output);
        out.state(report, sh::RESULT, result.clone())?;
        out.state(&result, rdf::TYPE, sh::VALIDATION_RESULT)?;
        // Without a statement about it, the member itself is the focus.
        let focus = finding.statement.map_or(finding.member, |[s, _, _]| s);
        out.state_text(&result, sh::FOCUS_NODE, text(focus))?;
        let is_iri = |id: &Id| matches!(id.class(), TermClass::Iri | TermClass::ContainerIri);
        let path = match finding.statement {
            Some([_, predicate, _]) => Some(predicate).filter(is_iri).map(|id| text(id).to_owned()),
            None if finding.kind == FindingKind::EmptyValueIntersection => {
                Some(rdf::TYPE.to_string())
            }
            None => None,
        };
        if let Some(path) = path {
            out.state_text(&result, sh::RESULT_PATH, &path)?;
        }
        let value = match (finding.kind, finding.statement) {
            (FindingKind::EmptyValueIntersection, _) => None,
            (
                FindingKind::DatatypeAsValue | FindingKind::FalseDatatypeInclusion,
                Some([_, _, object]),
            ) => Some(object),
            (kind, Some([_, _, object])) if kind.is_kept() => Some(object),
            _ => Some(finding.member),
        };
        if let Some(value) = value {
            out.state_text(&result, sh::VALUE, text(value))?;
        }
        out.state(&result, sh::RESULT_SEVERITY, finding.kind.severity())?;
        out.state(
            &result,
            sh::SOURCE_CONSTRAINT_COMPONENT,
            finding.kind.issue(),
        )?;
        if let Some(contradicted) = finding.contradicted() {
            out.state_text(&result, sh::SOURCE_CONSTRAINT, text(contradicted))?;
        }
        let message = Literal::new_simple_literal(finding.kind.message(finding.datatypes));
        out.state(&result, sh::RESULT_MESSAGE, message)?;
        if let Some(graph) = finding.graph.name() {
            out.state_text(&result, dcterms::SOURCE, text(graph))?;
        }
        Ok(())
    }
}
