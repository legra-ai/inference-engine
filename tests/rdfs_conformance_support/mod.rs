//! The library with RDF and RDFS, as the runner of the suites asks it.
pub mod closure;
#[path = "../conformance_support/mod.rs"]
pub mod conformance_support;
pub mod decision;
pub mod graph;
pub mod procedures;
use conformance_support::Document;
use inference_engine::reasoning::LiteralRuleSelection;
use oxrdf::Triple;
use procedures::Target;
use rdf_reasoning::{Rdf12Datatype, RdfSelectedDatatype};
use rdfs_conformance::{
    Regime, Version,
    conformance_core::{
        judge::{Answer, ProductErrorKind},
        product::{Asked, Input, Question},
    },
};

/// A question, with its documents read. The library knows RDF 1.2, so it is asked about that.
pub struct Asking {
    pub regime: Regime,
    /// The datatypes of the question that RDF 1.2 doesn't require.
    pub selected: LiteralRuleSelection,
    // bounded: a test case.
    pub premise: Vec<Triple>,
    /// Without a goal, the question is whether the premise has a contradiction.
    // bounded: a test case.
    pub goal: Option<Vec<Triple>>,
}
impl Asking {
    pub async fn read(question: &Question) -> Result<Self, Answer> {
        let goal = match &question.asked {
            Asked::Consistency { .. } => None,
            Asked::Entailment {
                goal: Some(goal), ..
            } => Some(Self::triples(goal).await?),
            _ => return Err(Answer::Unsupported("only entailment is decided".to_owned())),
        };
        let mut regimes = Regime::ALL.into_iter();
        let is_asked = |regime: &Regime| question.profile == regime.profile(Version::Rdf12).into();
        let regime = regimes.find(is_asked);
        let [premise] = question.sources()[..] else {
            return Err(Answer::Unsupported("imports are not read".to_owned()));
        };
        Ok(Self {
            regime: regime.ok_or_else(|| Answer::Unsupported("another regime".to_owned()))?,
            selected: Self::selected(question)?,
            premise: Self::triples(premise).await?,
            goal,
        })
    }
    async fn triples(document: &Input) -> Result<Vec<Triple>, Answer> {
        let mut document = Document::open(document).await?;
        let mut triples = Vec::new();
        while let Some(triple) = document.next().await? {
            triples.push(triple);
        }
        Ok(triples)
    }
    fn selected(question: &Question) -> Result<LiteralRuleSelection, Answer> {
        let mut selected = LiteralRuleSelection::default();
        for iri in question.recognized_datatypes.iter().flatten() {
            if Rdf12Datatype::recognize_iri(iri.as_str()).is_none() {
                let datatype = RdfSelectedDatatype::from_iri(iri.as_str());
                let datatype = datatype
                    .ok_or_else(|| Answer::Unsupported(format!("{iri} can't be selected")))?;
                selected = selected.with(datatype);
            }
        }
        Ok(selected)
    }
    pub fn target(&self) -> Target {
        let goal = self.goal.clone();
        goal.map_or(Target::Inconsistency, Target::Graph)
    }
    pub fn error(error: String) -> Answer {
        Answer::error(ProductErrorKind::Internal, error)
    }
}
