//! Rules for a few nodes and properties, made at random. The tests of the library use them too.
use super::{Choice, Reader};
use inference_engine::shacl::ShapesGraph;
use rdf_structural_model::{Quad, Subject, Term};
use std::collections::BTreeSet;

mod base;
pub mod condition;
mod filters;
pub mod paths;
mod solutions;
mod values;
pub use condition::Shape;

pub const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
pub const BELOW: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const SH: &str = "http://www.w3.org/ns/shacl#";
pub const BASE: &str = "urn:graph:base";

/// What the rules of a case are made of.
trait Parts {
    fn property(&mut self) -> &'static str;
    fn node(&mut self) -> String;
    /// Some of them are in no statement of the data.
    fn any_node(&mut self) -> String;
    fn class(&mut self) -> &'static str;
}
impl Parts for Choice {
    fn property(&mut self) -> &'static str {
        self.of(&["<urn:p>", "<urn:q>", "<urn:r>", "<urn:p>", "<urn:q>", "a"])
    }
    fn node(&mut self) -> String {
        format!("<urn:n{}>", self.below(5))
    }
    fn any_node(&mut self) -> String {
        format!("<urn:n{}>", self.below(7))
    }
    fn class(&mut self) -> &'static str {
        self.of(&["<urn:C>", "<urn:D>", "<urn:E>"])
    }
}
#[derive(Debug)]
pub struct Rule {
    pub layer: usize,
    pub order: usize,
    pub once: bool,
    pub query: String,
    /// `None` for a rule of no shape.
    pub targets: Option<Vec<Target>>,
    pub conditions: Vec<Shape>,
    /// The shapes that are classes, among those of the case.
    pub classes: Vec<usize>,
}
/// What the rules of a comparison have beside ordinary queries.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Extra {
    Nothing,
    Conditions,
    Paths,
    Values,
    Filters,
    /// What becomes no other rules.
    Solutions,
    /// Any of them, with a part that reads the statements of the input alone.
    Base,
}
/// The classes that are shapes, too. The second one is below the first one.
pub const CLASSES: [&str; 2] = ["urn:C", "urn:D"];
#[derive(Debug)]
pub enum Target {
    Class(&'static str),
    SubjectsOf(&'static str),
    ObjectsOf(&'static str),
    Node(String),
}
impl Rule {
    fn new(choice: &mut Choice, extra: Extra) -> Self {
        let targets = (choice.below(3) > 0).then(|| {
            let targets = (0..=choice.below(2)).map(|_| match choice.below(4) {
                0 | 1 => Target::Class(choice.class()),
                2 => match choice.below(2) {
                    0 => Target::SubjectsOf("<urn:p>"),
                    _ => Target::ObjectsOf("<urn:q>"),
                },
                _ => Target::Node(choice.any_node()),
            });
            targets.collect()
        });
        let once = choice.below(5) == 0;
        let [a, b, c, d] = [(); 4].map(|()| choice.property());
        // Without a focus node, the first variable is one like all others.
        let this = if targets.is_some() { "$this" } else { "?x" };
        let (node, class) = (choice.node(), choice.class());
        let base = format!("GRAPH <{BASE}>");
        let query = match choice.below(if once { 14 } else { 12 }) {
            0 => format!("{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y }}"),
            1 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {b} ?y . ?y {c} ?z }}"),
            2 => format!("{{ ?y {a} {this} }} WHERE {{ {this} {b} ?y }}"),
            3 => format!("{{ {this} a {class} }} WHERE {{ {this} {b} ?y }}"),
            4 | 5 => format!(
                "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y FILTER NOT EXISTS {{ {this} {c} ?z }} }}"
            ),
            6 => format!(
                "{{ {this} {a} {node} }} WHERE {{ {this} {b} ?y
                   FILTER NOT EXISTS {{ ?y {c} ?z . ?z {d} {this} FILTER (?z != ?y) }} }}"
            ),
            7 => format!(
                "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y
                   FILTER NOT EXISTS {{ {base} {{ {this} {c} ?z }} }} }}"
            ),
            8 | 9 => format!(
                "{{ {this} {a} ?n }} WHERE {{
                   {{ SELECT {this} (COUNT(DISTINCT ?y) AS ?n) WHERE {{ {this} {b} ?y }} GROUP BY {this} }} }}"
            ),
            10 => format!(
                "{{ {this} {a} ?z }} WHERE {{
                   {{ SELECT {this} (COUNT(DISTINCT ?y) AS ?n) WHERE {{ {this} {b} ?y }} GROUP BY {this} }}
                   {this} {c} ?z . FILTER (?n < 3) }}"
            ),
            11 => format!(
                "{{ {this} {a} <urn:few> }} WHERE {{
                   {{ SELECT {this} (COUNT(DISTINCT ?y) AS ?n) WHERE {{ {this} {b} ?y }} GROUP BY {this} }}
                   FILTER (?n = 2) FILTER NOT EXISTS {{ {this} {c} {node} }} }}"
            ),
            // A new node for each solution.
            _ => format!("{{ {this} {a} _:new . _:new {c} ?y }} WHERE {{ {this} {b} ?y }}"),
        };
        let kind = match extra {
            Extra::Base => [
                Extra::Nothing,
                Extra::Paths,
                Extra::Values,
                Extra::Solutions,
            ][choice.below(4)],
            extra => extra,
        };
        let query = match kind {
            Extra::Paths if choice.below(3) > 0 => paths::query(choice, this),
            Extra::Values if choice.below(3) > 0 => values::query(choice, this, once),
            Extra::Filters if choice.below(3) > 0 => filters::query(choice, this),
            Extra::Solutions if choice.below(3) > 0 => solutions::query(choice, this, once),
            _ => query,
        };
        let query = match extra {
            Extra::Base if choice.below(4) > 0 => base::part(choice, &query),
            _ => query,
        };
        let query = format!("CONSTRUCT {query}");
        let mut conditions = Vec::new();
        let mut classes = Vec::new();
        if extra == Extra::Conditions && choice.below(4) > 0 {
            for _ in 0..1 + choice.below(2) {
                match choice.below(5) {
                    0 => classes.push(choice.below(2)),
                    _ => conditions.push(Shape::new(choice, None, 2)),
                }
            }
        }
        Self {
            conditions,
            classes,
            layer: choice.below(2),
            order: choice.below(3),
            once,
            query,
            targets,
        }
    }
    /// Whether it can matter when it runs.
    pub fn has_order(&self) -> bool {
        let parts = [
            "FILTER (",
            "NOT EXISTS {",
            "COUNT",
            "OPTIONAL",
            "UNION",
            "LIMIT",
        ];
        self.once || parts.iter().any(|part| self.query.contains(part))
    }
    /// The statements about the rule, as rule number `place`.
    fn statements(&self, place: usize) -> String {
        let rule = format!("<urn:rule{place}>");
        let query = self.query.replace('\n', " ");
        let mut text = format!(
            "{rule} <{TYPE}> <{SH}SPARQLRule> .\n{rule} <{SH}construct> \"{query}\" .\n\
             {rule} <{SH}layer> \"{}\"^^<{INTEGER}> .\n{rule} <{SH}order> \"{}\"^^<{INTEGER}> .\n",
            self.layer, self.order
        );
        if self.once {
            let boolean = "http://www.w3.org/2001/XMLSchema#boolean";
            text += &format!("{rule} <{SH}runOnce> \"true\"^^<{boolean}> .\n");
        }
        for (number, shape) in self.conditions.iter().enumerate() {
            let name = format!("urn:condition{place}_{number}");
            text += &format!("{rule} <{SH}condition> <{name}> .\n");
            shape.statements(&name, &mut text);
        }
        for class in &self.classes {
            text += &format!("{rule} <{SH}condition> <{}> .\n", CLASSES[*class]);
        }
        let Some(targets) = &self.targets else {
            return text;
        };
        // Each target is in a shape of its own, and the rule is still one.
        for (number, target) in targets.iter().enumerate() {
            let shape = format!("<urn:shape{place}_{number}>");
            text += &format!("{shape} <{TYPE}> <{SH}NodeShape> .\n{shape} <{SH}rule> {rule} .\n");
            let (kind, value) = match target {
                Target::Class(class) => ("targetClass", *class),
                Target::SubjectsOf(property) => ("targetSubjectsOf", *property),
                Target::ObjectsOf(property) => ("targetObjectsOf", *property),
                Target::Node(node) => ("targetNode", node.as_str()),
            };
            text += &format!("{shape} <{SH}{kind}> {value} .\n");
        }
        text
    }
}

pub fn line(quad: &Quad) -> String {
    let show = |term: &Term| match term {
        Term::Iri(iri) => format!("<{iri}>"),
        Term::BlankNode(node) => format!("_:{}", node.label()),
        Term::Literal(literal) => format!(
            "\"{}\"^^<{}>",
            literal.lexical(),
            literal.metadata().datatype()
        ),
        term => panic!("no rule makes {term:?}"),
    };
    let triple = quad.triple();
    let subject = match triple.subject() {
        Subject::Iri(iri) => format!("<{iri}>"),
        Subject::BlankNode(node) => format!("_:{}", node.label()),
        Subject::Extension(never) => match *never {},
    };
    format!(
        "{subject} <{}> {} .\n",
        triple.predicate(),
        show(triple.object())
    )
}
/// Facts whose blank nodes all look the same, sorted.
pub fn alike(facts: impl Iterator<Item = String>) -> Vec<String> {
    let same = |term: &str| match term.starts_with("_:") {
        true => "_:".to_owned(),
        false => term.to_owned(),
    };
    let facts = facts.map(|fact| fact.split(' ').map(same).collect::<Vec<_>>().join(" "));
    let mut facts: Vec<_> = facts.collect();
    facts.sort_unstable();
    facts
}
/// Some data, and rules for it.
#[derive(Debug)]
pub struct Case {
    /// Each statement once, on a line of its own.
    pub data: BTreeSet<String>,
    pub rules: Vec<Rule>,
    /// Those that are classes.
    pub classes: Vec<Shape>,
}
impl Case {
    pub fn new(number: u64, extra: Extra) -> Self {
        let choice = &mut Choice(number);
        let mut data = Self::random_data(choice);
        if extra == Extra::Paths {
            data += &paths::known();
        }
        let rules = (0..2 + choice.below(4)).map(|_| Rule::new(choice, extra));
        let rules = rules.collect();
        let classes = 0..if extra == Extra::Conditions { 2 } else { 0 };
        Self {
            data: data.lines().map(str::to_owned).collect(),
            rules,
            classes: classes.map(|_| Shape::new(choice, None, 1)).collect(),
        }
    }
    pub fn text(&self) -> String {
        self.data.iter().map(|line| format!("{line}\n")).collect()
    }
    fn random_data(choice: &mut Choice) -> String {
        let mut data = format!("<urn:D> <{BELOW}> <urn:C> .\n");
        for _ in 0..6 + choice.below(9) {
            let (subject, object) = (choice.node(), choice.node());
            data += &match choice.below(4) {
                0 => format!("{subject} <{TYPE}> {} .\n", choice.class()),
                1 => format!("{subject} <urn:q> \"{}\"^^<{INTEGER}> .\n", choice.below(3)),
                _ => format!(
                    "{subject} {} {object} .\n",
                    choice.of(&["<urn:p>", "<urn:q>"])
                ),
            };
        }
        if choice.below(4) == 0 {
            // A rule can also learn that a class is below another one.
            data += "<urn:E> <urn:p> <urn:D> .\n";
        }
        data
    }
    pub fn shapes(&self) -> ShapesGraph {
        let Self { rules, classes, .. } = self;
        let mut text: String = rules
            .iter()
            .zip(0..)
            .map(|(r, n)| r.statements(n))
            .collect();
        for (name, shape) in CLASSES.iter().zip(classes) {
            shape.statements(name, &mut text);
            text += &format!("<{name}> <{TYPE}> <{SH}ShapeClass> .\n");
        }
        if !classes.is_empty() {
            text += &format!("<{}> <{BELOW}> <{}> .\n", CLASSES[1], CLASSES[0]);
        }
        // The queries can have `a`, and the statements cannot.
        let text = text.replace("Of> a .", &format!("Of> <{TYPE}> ."));
        let mut graph = ShapesGraph::default();
        for quad in Reader::new().quads(&text) {
            let triple = quad.triple();
            let Subject::Iri(subject) = triple.subject().clone() else {
                panic!("{text}");
            };
            let (predicate, object) = (triple.predicate().clone(), triple.object().clone());
            graph.insert(Term::Iri(subject), predicate, object).unwrap();
        }
        graph
    }
}
