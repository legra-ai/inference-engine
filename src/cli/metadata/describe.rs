//! The run as a `prov:Activity`, with its inputs.
use super::{
    input::Input,
    name::{Namespace, RunId},
    personal::{DatasetMarking, PersonalData, Sighting, Sightings},
    timestamp::Timestamp,
    vocab::{dcat, dqv, prov},
};
use crate::cli::rdf::{
    Literal, NamedNode, Term,
    vocab::{rdf, rdfs},
};
use crate::cli::{
    args::{Args, SameAs},
    check::Purpose,
    format::Format,
    output::Output,
    profile::Rules,
};
use crate::{engine::Seen, shacl::DisallowedSeverities};
use rdf_reasoning::NumericIdentityPolicy;
use std::{collections::HashSet, io};

/// Which kinds of metadata the run adds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Selection {
    quality: bool,
    provenance: bool,
    distribution: bool,
}
/// The current run, from its start.
pub(in crate::cli) struct Run {
    id: RunId,
    started: Timestamp,
}
impl Run {
    pub fn start() -> Self {
        Self {
            id: RunId::new(),
            started: Timestamp::now(),
        }
    }
    pub fn graph(&self) -> NamedNode {
        self.id.graph()
    }
}

/// Everything to state at the end of the run, apart from its findings.
pub(in crate::cli) struct Metadata {
    pub run: Run,
    selection: Selection,
    rules: Rules,
    /// How the output has equal terms, if the run reasoned over equality.
    same_as: Option<SameAs>,
    /// When two numbers are the same, if the run reasoned over equality.
    numeric_identity: Option<NumericIdentityPolicy>,
    /// What the shapes saw, if there were some.
    shapes_on: Option<Seen>,
    /// Which results of the report make data not conform.
    pub disallowed: DisallowedSeverities,
    /// Whether the run wrote facts, a dataset of its own.
    facts: bool,
    // bounded: one record for each of at most 1024 inputs.
    inputs: Vec<Input>,
    /// The rule files and the shapes files, which are plans of the run.
    // bounded: one per command-line argument.
    plans: Vec<Input>,
    // bounded: one per earlier run in the input, at most `EarlierRuns::MAXIMUM`.
    earlier: Vec<RunId>,
    /// Finds personal data in the metadata, unless the input marks it sensitive.
    personal: Option<PersonalData>,
}
impl Metadata {
    pub fn new(
        args: &Args,
        run: Run,
        inputs: Vec<Input>,
        plans: Vec<Input>,
        earlier: Vec<RunId>,
        has_shapes: bool,
        marking: &DatasetMarking,
    ) -> Self {
        let facts = args.purpose == Purpose::Infer;
        Self {
            run,
            selection: Selection {
                quality: args.quality(has_shapes),
                provenance: !args.no_provenance,
                distribution: !args.no_distribution,
            },
            rules: args.rules(),
            same_as: (facts && args.rules().equality()).then(|| args.same_as()),
            numeric_identity: args.rules().equality().then(|| args.numeric_identity()),
            shapes_on: None,
            disallowed: args.disallowed(),
            facts,
            inputs,
            plans,
            earlier,
            personal: (!marking.marked).then(PersonalData::of_this_host),
        }
    }
    /// State what the shapes saw, if there were some.
    pub fn with_shapes_on(self, shapes_on: Option<Seen>) -> Self {
        Self { shapes_on, ..self }
    }
    /// Statements about the run itself, watched for personal data.
    pub fn statements<'o>(&self, output: &'o mut Output) -> Statements<'o, '_> {
        Statements {
            graph: self.run.graph().to_string(),
            output,
            sightings: self.personal.as_ref().map(Sightings::new),
        }
    }
    pub fn has_report(&self) -> bool {
        self.selection.quality
    }
    /// State the run and its inputs. The run is always typed, because that tells
    /// a later run that this graph is metadata.
    pub fn describe(&self, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let run = self.run.id.iri();
        out.state(&run, rdf::TYPE, prov::ACTIVITY)?;
        // Files with equal contents are one resource, described once.
        let mut described = HashSet::new();
        for input in &self.inputs {
            if !described.insert(input.iri()) {
                continue;
            }
            if self.selection.distribution {
                input.describe(out)?;
            }
            if self.selection.provenance {
                out.state(&run, prov::USED, input.iri())?;
            }
        }
        for file in &self.plans {
            if self.selection.distribution && described.insert(file.iri()) {
                file.describe(out)?;
            }
        }
        if self.selection.provenance {
            self.provenance(out)?;
        }
        Ok(())
    }
    fn provenance(&self, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let run = self.run.id.iri();
        out.state(&run, prov::STARTED_AT_TIME, self.run.started.literal())?;
        let agent = concat!("agent/inference-engine/", env!("CARGO_PKG_VERSION"));
        let agent = Namespace::shared().iri(agent);
        let label = concat!("inference-engine ", env!("CARGO_PKG_VERSION"));
        out.state(&run, prov::WAS_ASSOCIATED_WITH, agent.clone())?;
        out.state(&agent, rdf::TYPE, prov::SOFTWARE_AGENT)?;
        out.state(&agent, rdfs::LABEL, Literal::string(label))?;
        let association = self.run.id.child("association");
        out.state(&run, prov::QUALIFIED_ASSOCIATION, association.clone())?;
        out.state(&association, rdf::TYPE, prov::ASSOCIATION)?;
        out.state(&association, prov::AGENT, agent)?;
        let rules = self.rules.every_name().map(|name| format!("rules:{name}"));
        let same_as = self.same_as.map(|form| format!("same-as:{}", form.name()));
        let identity = self
            .numeric_identity
            .map(|policy| format!("numeric-identity:{policy}"));
        let shapes_on = self
            .shapes_on
            .map(|seen| format!("shapes-on:{}", seen.name()));
        // bounded: one per rule set, option and file.
        let mut plans = Vec::new();
        for name in rules.chain(same_as).chain(identity).chain(shapes_on) {
            let plan = format!("urn:inference-engine:{name}");
            plans.push(NamedNode::new(plan)?);
        }
        plans.extend(self.plans.iter().map(Input::iri));
        for plan in plans {
            out.state(&association, prov::HAD_PLAN, plan.clone())?;
            out.state(&plan, rdf::TYPE, prov::PLAN)?;
        }
        for earlier in &self.earlier {
            out.state(&run, prov::WAS_INFORMED_BY, earlier.iri())?;
        }
        if self.facts {
            self.derivation(out)?;
        }
        out.state(&run, prov::ENDED_AT_TIME, Timestamp::now().literal())
    }
    /// The facts as a dataset, and the inputs that it comes from.
    fn derivation(&self, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let output = self.run.id.child("output");
        out.state(&output, rdf::TYPE, dcat::DATASET)?;
        out.state(&output, prov::WAS_GENERATED_BY, self.run.id.iri())?;
        let mut derived = HashSet::new();
        for input in &self.inputs {
            if derived.insert(input.iri()) {
                out.state(&output, prov::WAS_DERIVED_FROM, input.iri())?;
            }
        }
        Ok(())
    }
    /// Link the data that the report is about to this graph, the quality
    /// metadata: the input if there is one, or else a dataset of all inputs, which
    /// `check` has too, and the facts if the run wrote them.
    pub fn link_quality(&self, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let graph = self.run.graph();
        out.state(&graph, rdf::TYPE, dqv::QUALITY_METADATA)?;
        // bounded: one IRI for each of at most 1024 inputs.
        let mut inputs: Vec<NamedNode> = Vec::new();
        for input in &self.inputs {
            let iri = input.iri();
            if !inputs.contains(&iri) {
                inputs.push(iri);
            }
        }
        let data = match inputs.as_slice() {
            [input] => input.clone(),
            _ => {
                let combined = self.run.id.child("input");
                out.state(&combined, rdf::TYPE, dcat::DATASET)?;
                for input in inputs {
                    out.state(&combined, dcat::HAS_DISTRIBUTION, input)?;
                }
                combined
            }
        };
        out.state(&data, dqv::HAS_QUALITY_METADATA, graph.clone())?;
        if self.facts {
            let output = self.run.id.child("output");
            if !self.selection.provenance {
                out.state(&output, rdf::TYPE, dcat::DATASET)?;
            }
            out.state(&output, dqv::HAS_QUALITY_METADATA, graph)?;
        }
        Ok(())
    }
    /// Something that this run made, and a statement that it did.
    pub fn product(&self, name: &str, out: &mut Statements<'_, '_>) -> io::Result<NamedNode> {
        let product = self.run.id.child(name);
        if self.selection.provenance {
            out.state(&product, prov::WAS_GENERATED_BY, self.run.id.iri())?;
        }
        Ok(product)
    }
    pub fn part(&self, name: &str, number: u64) -> NamedNode {
        self.run.id.child(format_args!("{name}/{number}"))
    }
}

/// Writes metadata triples to the graph of one run.
pub(in crate::cli) struct Statements<'o, 'd> {
    graph: String,
    output: &'o mut Output,
    /// Only for what the run states about itself, never for the user's terms.
    sightings: Option<Sightings<'d>>,
}
impl<'o> Statements<'o, 'static> {
    pub fn new(run: &Run, output: &'o mut Output) -> Self {
        Self {
            graph: run.graph().to_string(),
            output,
            sightings: None,
        }
    }
}
impl Statements<'_, '_> {
    pub fn state(
        &mut self,
        subject: &NamedNode,
        predicate: NamedNode,
        object: impl Into<Term>,
    ) -> io::Result<()> {
        let object = object.into();
        if let Some(sightings) = &mut self.sightings {
            sightings.observe(subject, &predicate, &object);
        }
        self.state_text(subject, predicate, &object.to_string())
    }
    /// State a triple whose object is in N-Triples syntax already.
    pub fn state_text(
        &mut self,
        subject: &NamedNode,
        predicate: NamedNode,
        object: &str,
    ) -> io::Result<()> {
        self.state_about(&subject.to_string(), predicate, object)
    }
    /// The same for a subject that is in this syntax, too.
    pub fn state_about(
        &mut self,
        subject: &str,
        predicate: NamedNode,
        object: &str,
    ) -> io::Result<()> {
        let triple = format!("{subject} {predicate} {object}");
        self.output.state(&triple, &self.graph)
    }
    /// Where the statements held personal data.
    pub fn into_sightings(self) -> Vec<Sighting> {
        self.sightings
            .map(Sightings::into_found)
            .unwrap_or_default()
    }
}
impl Format {
    /// The media type of a document in this format, without parameters.
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Nt => "application/n-triples",
            Self::Nq => "application/n-quads",
            Self::Ttl => "text/turtle",
            Self::Trig => "application/trig",
        }
    }
}
