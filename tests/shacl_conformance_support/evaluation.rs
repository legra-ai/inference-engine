//! Evaluates one node expression.
//!
//! The library has no function for that. So the expression becomes the object of a triple rule,
//! and the nodes are the objects of the new facts. Those are a set: what it cannot tell is how
//! often a node is there, and in which order. A second rule asks how many nodes there are. If the
//! order is still open, the question is not supported, whatever the nodes are.
use super::{found::Task, refusal::Refusal};
use inference_engine::{
    engine::{Collected, EngineError, RunEnd, ShapesRefusal, Statements},
    shacl::{ShapeProblem, ShapesGraph},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term, Triple};
use shacl_conformance::conformance_core::{
    index::{IriText, Pointer, ScopeVariable},
    judge::{Answer, ProductErrorKind},
};
use std::collections::HashSet;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const SHACL: &str = "http://www.w3.org/ns/shacl#";
const EXPRESSIONS: &str = "http://www.w3.org/ns/shacl-node-expr#";
const FUNCTIONS: &str = "http://www.w3.org/ns/sparql#";
const BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
/// The subject of the new facts, which is also that of the nodes for the runner.
const NODES: &str = "urn:conformance:nodes";
const NODE: &str = "urn:conformance:node";
const RULE: &str = "urn:conformance:rule";
const SHAPE: &str = "urn:conformance:shape";

pub struct Evaluation {
    // bounded: a test case.
    data: Vec<Quad>,
    expression: Term,
    focus: Option<Term>,
}
/// The nodes that an expression gives.
pub enum Nodes {
    /// In their order, if they have one, and each as often as it is there.
    List(Vec<Term>),
    /// Each one once. The order, or how often each is there, is not known.
    Different(Vec<Term>),
}
/// What a rule has as its object.
enum Wanted<'a> {
    Nodes,
    /// How many nodes there are, those that are equal included.
    Number,
    /// Whether there is one node, and which. A function takes no argument with several.
    IsOnly(&'a Term),
}
impl Evaluation {
    /// `data` is the document of the question.
    pub fn new(
        data: Vec<Quad>,
        expression: &Pointer,
        focus: Option<&Pointer>,
        scope: &[ScopeVariable],
    ) -> Result<Self, Answer> {
        if !scope.is_empty() {
            return Err(Self::unsupported(
                "the library takes no variables with a value from outside",
            ));
        }
        Ok(Self {
            expression: Self::find(&data, expression)?,
            focus: focus.map(|focus| Self::find(&data, focus)).transpose()?,
            data,
        })
    }
    /// The nodes, as far as the library can tell.
    pub async fn nodes(&self) -> Result<Nodes, Answer> {
        let mut nodes = self.ask(&Wanted::Nodes).await?;
        let is_list = match nodes.as_slice() {
            [] => true,
            [node] => {
                let Some(times) = self.times(node).await? else {
                    return Ok(Nodes::Different(nodes));
                };
                nodes = vec![node.clone(); times];
                true
            }
            _ => self.has_no_order() && self.number().await? == Some(nodes.len()),
        };
        Ok(match is_list {
            true => Nodes::List(nodes),
            false => Nodes::Different(nodes),
        })
    }
    /// The nodes in their order, as facts for the runner, after the data.
    pub async fn answer(self) -> Result<Vec<Quad>, Answer> {
        let nodes = match self.nodes().await? {
            Nodes::List(nodes) => nodes,
            Nodes::Different(nodes) => {
                return Err(Self::unsupported(&format!(
                    "the library cannot tell the order of these nodes, or how often each is there: {}",
                    nodes.iter().map(Self::text).collect::<Vec<_>>().join(" "),
                )));
            }
        };
        let document = GraphName::Iri(Self::iri("urn:conformance:data")?);
        let in_document =
            |statement: &Quad| Quad::new(statement.triple().clone(), document.clone());
        let mut facts: Vec<_> = self.data.iter().map(in_document).collect();
        for (place, node) in nodes.into_iter().enumerate() {
            let place = Self::iri(&format!("{RDF}_{}", place + 1))?;
            let triple = Triple::new(Subject::Iri(Self::iri(NODES)?), place, node);
            facts.push(Quad::new(triple, GraphName::Default));
        }
        Ok(facts)
    }
    fn unsupported(why: &str) -> Answer {
        Answer::Unsupported(why.to_owned())
    }
    fn text(node: &Term) -> String {
        match node {
            Term::Iri(iri) => format!("<{iri}>"),
            Term::Literal(literal) => format!("{:?}", literal.lexical()),
            _ => "a node without a name".to_owned(),
        }
    }
    /// How often the only node is there, if the library can tell.
    async fn times(&self, node: &Term) -> Result<Option<usize>, Answer> {
        if let Some(number) = self.number().await? {
            return Ok(Some(number));
        }
        // A blank node is no expression for itself.
        if matches!(node, Term::BlankNode(_)) {
            return Ok(None);
        }
        let is_only = match self.ask(&Wanted::IsOnly(node)).await {
            // The expression itself did not fail, so the node is there several times.
            Err(Answer::Failure(_)) => return Ok(None),
            is_only => is_only?,
        };
        let is_true = matches!(is_only.as_slice(), [Term::Literal(answer)]
            if answer.lexical() == "true" && answer.metadata().datatype().as_str() == BOOLEAN);
        Ok(is_true.then_some(1))
    }
    /// How many nodes there are, if the library can count those of this expression.
    async fn number(&self) -> Result<Option<usize>, Answer> {
        match self.ask(&Wanted::Number).await {
            Ok(number) => match number.as_slice() {
                [Term::Literal(number)] => Ok(number.lexical().parse().ok()),
                _ => Err(Answer::error(
                    ProductErrorKind::Internal,
                    "a count is no number".to_owned(),
                )),
            },
            Err(Answer::Unsupported(_)) => Ok(None),
            Err(answer) => Err(answer),
        }
    }
    /// Whether the standard leaves the order open.
    fn has_no_order(&self) -> bool {
        self.data.iter().any(|statement| {
            Self::subject(statement) == self.expression
                && ["pathValues", "instancesOf"].into_iter().any(|form| {
                    statement
                        .triple()
                        .predicate()
                        .as_str()
                        .strip_prefix(EXPRESSIONS)
                        == Some(form)
                })
        })
    }
    /// The objects of the facts that a rule gives.
    async fn ask(&self, wanted: &Wanted<'_>) -> Result<Vec<Term>, Answer> {
        let engine = Task::Derivation.engine().shapes(self.shapes(wanted)?);
        let mut found = Collected::default();
        let end = engine
            .run(Statements::new(self.data.clone()), &mut found)
            .await;
        let internal = |why: String| Err(Answer::error(ProductErrorKind::Internal, why));
        match end {
            Ok(RunEnd::Complete(_)) => {}
            Ok(RunEnd::Limit(limit, _)) => {
                return Err(Answer::error(ProductErrorKind::Limit, limit.to_string()));
            }
            Err(EngineError::Shapes(refusal)) => return Err(Self::refused(&refusal)),
            // A function that fails for these arguments.
            Err(EngineError::Evaluation(error)) => return Err(Answer::Failure(error.to_string())),
            Err(error) => return internal(error.to_string()),
        }
        let new = found
            .facts
            .into_iter()
            .filter(|fact| fact.triple().predicate().as_str() == NODE);
        Ok(new.map(|fact| fact.triple().object().clone()).collect())
    }
    /// The engine does not support `[]` yet. It is an expression without nodes.
    fn refused(refusal: &ShapesRefusal) -> Answer {
        match refusal {
            ShapesRefusal::Shape(error) if *error.problem() == ShapeProblem::NothingKnown => {
                Self::unsupported(&refusal.to_string())
            }
            refusal => Refusal(refusal).answer(),
        }
    }
    /// The rule, and all that the expression refers to. The other questions of the document
    /// have expressions too, which can be wrong on purpose.
    fn shapes(&self, wanted: &Wanted<'_>) -> Result<ShapesGraph, Answer> {
        let mut shapes = Shapes::default();
        let mut open = vec![self.expression.clone()];
        // An expression calls a function by a property. One that nothing calls does no harm.
        let bodies = self.data.iter().filter(|statement| {
            let property = statement.triple().predicate().as_str();
            property.strip_prefix(SHACL) == Some("bodyExpression")
        });
        open.extend(bodies.map(Self::subject));
        let mut seen = HashSet::new();
        while let Some(node) = open.pop() {
            if !seen.insert(node.clone()) {
                continue;
            }
            for statement in self
                .data
                .iter()
                .filter(|known| Self::subject(known) == node)
            {
                let triple = statement.triple();
                shapes.state(
                    node.clone(),
                    triple.predicate().as_str(),
                    triple.object().clone(),
                )?;
                open.push(triple.object().clone());
            }
        }
        let rule = Term::Iri(Self::iri(RULE)?);
        let shacl = |name: &str| format!("{SHACL}{name}");
        let class = Term::Iri(Self::iri(&shacl("TripleRule"))?);
        shapes.state(rule.clone(), &format!("{RDF}type"), class)?;
        shapes.state(
            rule.clone(),
            &shacl("subject"),
            Term::Iri(Self::iri(NODES)?),
        )?;
        shapes.state(
            rule.clone(),
            &shacl("predicate"),
            Term::Iri(Self::iri(NODE)?),
        )?;
        let object = match wanted {
            Wanted::Nodes => self.expression.clone(),
            Wanted::Number => {
                let number = Self::blank("number")?;
                shapes.state(
                    number.clone(),
                    &format!("{EXPRESSIONS}count"),
                    self.expression.clone(),
                )?;
                number
            }
            Wanted::IsOnly(node) => {
                let [is_only, first, second] = ["is-only", "first", "second"].map(Self::blank);
                let (is_only, first, second) = (is_only?, first?, second?);
                let [value, rest] = ["first", "rest"].map(|name| format!("{RDF}{name}"));
                let end = Term::Iri(Self::iri(&format!("{RDF}nil"))?);
                shapes.state(
                    is_only.clone(),
                    &format!("{FUNCTIONS}sameTerm"),
                    first.clone(),
                )?;
                shapes.state(first.clone(), &value, self.expression.clone())?;
                shapes.state(first, &rest, second.clone())?;
                shapes.state(second.clone(), &value, (*node).clone())?;
                shapes.state(second, &rest, end)?;
                is_only
            }
        };
        shapes.state(rule.clone(), &shacl("object"), object)?;
        // A rule without a shape has no focus node.
        if let Some(focus) = &self.focus {
            let shape = Term::Iri(Self::iri(SHAPE)?);
            let class = Term::Iri(Self::iri(&shacl("NodeShape"))?);
            shapes.state(shape.clone(), &format!("{RDF}type"), class)?;
            shapes.state(shape.clone(), &shacl("targetNode"), focus.clone())?;
            shapes.state(shape, &shacl("rule"), rule)?;
        }
        Ok(shapes.0)
    }
    fn subject(statement: &Quad) -> Term {
        match statement.triple().subject() {
            Subject::Iri(iri) => Term::Iri(iri.clone()),
            Subject::BlankNode(node) => Term::BlankNode(node.clone()),
            Subject::Extension(never) => match *never {},
        }
    }
    fn iri(text: &str) -> Result<Iri<String>, Answer> {
        let iri = Iri::parse(text).map(Iri::from);
        iri.map_err(|error| Answer::error(ProductErrorKind::Internal, error.to_string()))
    }
    fn blank(name: &str) -> Result<Term, Answer> {
        let node = BlankNodeId::try_new(Self::iri(RULE)?, name.to_owned());
        node.map(Term::BlankNode)
            .map_err(|error| Answer::error(ProductErrorKind::Internal, error.to_string()))
    }
    /// The node at the end of the way.
    fn find(data: &[Quad], way: &Pointer) -> Result<Term, Answer> {
        let start = Term::Iri(Self::iri(way.start.as_str())?);
        way.path.iter().try_fold(start, |node, property: &IriText| {
            let mut known = data.iter().filter(|statement| {
                statement.triple().predicate().as_str() == property.as_str()
                    && Self::subject(statement) == node
            });
            let next = known
                .next()
                .map(|statement| statement.triple().object().clone());
            next.ok_or_else(|| {
                let why = format!("the document has no {property} there");
                Answer::error(ProductErrorKind::Internal, why)
            })
        })
    }
}

/// The shapes graph of one question.
#[derive(Default)]
struct Shapes(ShapesGraph);
impl Shapes {
    fn state(&mut self, subject: Term, property: &str, object: Term) -> Result<(), Answer> {
        let stated = self.0.insert(subject, Evaluation::iri(property)?, object);
        stated
            .map(|_| ())
            .map_err(|error| Answer::error(ProductErrorKind::Limit, error.to_string()))
    }
}
