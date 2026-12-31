//! Triple rules of SHACL give what a plain evaluation of their node expressions gives.
//!
//! The other side evaluates each expression to a list, for one focus node after the other, as
//! the text of the standard says.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Choice, Reader};
use inference_engine::{
    engine::{Collected, Engine, FindingKind, RunEnd},
    shacl::ShapesGraph,
};
use rdf_structural_model::{Quad, Subject, Term};
use std::collections::BTreeSet;

const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const FIRST: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#first>";
const REST: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#rest>";
const NIL: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#nil>";
const BELOW: &str = "<http://www.w3.org/2000/01/rdf-schema#subClassOf>";
const TRUE: &str = "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>";
const FALSE: &str = "\"false\"^^<http://www.w3.org/2001/XMLSchema#boolean>";
const SH: &str = "http://www.w3.org/ns/shacl#";
const SHNEX: &str = "http://www.w3.org/ns/shacl-node-expr#";
const IS_IRI: &str = "<http://www.w3.org/ns/sparql#isIRI>";

fn integer(value: usize) -> String {
    format!("\"{value}\"^^<http://www.w3.org/2001/XMLSchema#integer>")
}

#[derive(Clone, Debug)]
enum Path {
    Property(&'static str),
    Inverse(Box<Path>),
    Sequence(Vec<Path>),
    Alternative(Vec<Path>),
    ZeroOrOne(Box<Path>),
    ZeroOrMore(Box<Path>),
    OneOrMore(Box<Path>),
}
#[derive(Clone, Debug)]
enum Expression {
    Constant(String),
    Empty,
    Focus,
    List(Vec<String>),
    Path(Path, Option<Box<Expression>>),
    Exists(Box<Expression>),
    If(
        Box<Expression>,
        Option<Box<Expression>>,
        Option<Box<Expression>>,
    ),
    Distinct(Box<Expression>),
    Concat(Vec<Expression>),
    Count(Box<Expression>),
    IsIri(Box<Expression>),
    Instances(Vec<&'static str>),
    /// A function of SPARQL that can have a result although an argument is an error.
    WithErrors(&'static str, Vec<Expression>),
}
/// The nodes, or a failure.
type Nodes = Result<Vec<String>, ()>;

impl Path {
    fn new(choice: &mut Choice, depth: usize) -> Self {
        let parts = |choice: &mut Choice| {
            let parts = (0..2 + choice.below(2)).map(|_| Self::new(choice, depth - 1));
            parts.collect()
        };
        match choice.below(if depth == 0 { 4 } else { 11 }) {
            0..4 => Self::Property(choice.of(&["<urn:p>", "<urn:p>", "<urn:q>", TYPE])),
            4 | 5 => Self::Inverse(Box::new(Self::new(choice, depth - 1))),
            6 => Self::Sequence(parts(choice)),
            7 => Self::Alternative(parts(choice)),
            8 => Self::ZeroOrOne(Box::new(Self::new(choice, depth - 1))),
            9 => Self::ZeroOrMore(Box::new(Self::new(choice, depth - 1))),
            _ => Self::OneOrMore(Box::new(Self::new(choice, depth - 1))),
        }
    }
    fn from(&self, data: &Data, node: &str, is_inverse: bool) -> BTreeSet<String> {
        match self {
            Self::Property(property) => {
                let facts = data.0.iter().filter(|[_, known, _]| known == property);
                let ends = facts.map(|[s, _, o]| if is_inverse { [o, s] } else { [s, o] });
                let ends = ends.filter(|[from, _]| *from == node);
                ends.map(|[_, to]| to.clone()).collect()
            }
            Self::Inverse(path) => path.from(data, node, !is_inverse),
            Self::Sequence(paths) => {
                let mut nodes = BTreeSet::from([node.to_owned()]);
                let mut paths: Vec<_> = paths.iter().collect();
                if is_inverse {
                    paths.reverse();
                }
                for path in paths {
                    let next = nodes.iter().flat_map(|n| path.from(data, n, is_inverse));
                    nodes = next.collect();
                }
                nodes
            }
            Self::Alternative(paths) => {
                let paths = paths.iter();
                paths.flat_map(|p| p.from(data, node, is_inverse)).collect()
            }
            Self::ZeroOrOne(path) => {
                let mut nodes = path.from(data, node, is_inverse);
                nodes.insert(node.to_owned());
                nodes
            }
            Self::ZeroOrMore(path) => {
                let mut nodes = BTreeSet::from([node.to_owned()]);
                loop {
                    let next = nodes.iter().flat_map(|n| path.from(data, n, is_inverse));
                    let all: BTreeSet<_> = nodes.iter().cloned().chain(next).collect();
                    if all == nodes {
                        return nodes;
                    }
                    nodes = all;
                }
            }
            Self::OneOrMore(path) => {
                let more = Self::ZeroOrMore(path.clone());
                let first = path.from(data, node, is_inverse);
                let nodes = first.iter().flat_map(|n| more.from(data, n, is_inverse));
                nodes.collect()
            }
        }
    }
}
impl Expression {
    fn constant(choice: &mut Choice) -> String {
        match choice.below(8) {
            0 => integer(choice.below(3)),
            1 => TRUE.to_owned(),
            2 => "<urn:p>".to_owned(),
            _ => format!("<urn:n{}>", choice.below(5)),
        }
    }
    fn new(choice: &mut Choice, depth: usize) -> Self {
        let inner = |choice: &mut Choice| Box::new(Self::new(choice, depth - 1));
        match choice.below(if depth == 0 { 7 } else { 21 }) {
            0 => Self::Constant(Self::constant(choice)),
            1 => match choice.below(3) {
                0 => Self::Empty,
                _ => Self::List(
                    (0..=choice.below(3))
                        .map(|_| Self::constant(choice))
                        .collect(),
                ),
            },
            2 => Self::Focus,
            3 => {
                let classes = 1 + choice.below(2);
                let classes = (0..classes).map(|_| choice.of(&["<urn:C>", "<urn:D>"]));
                Self::Instances(classes.collect())
            }
            4..7 => Self::Path(Path::new(choice, 2), None),
            7 | 8 => Self::Path(Path::new(choice, 1), Some(inner(choice))),
            9 | 10 => Self::Exists(inner(choice)),
            11 | 12 => {
                let condition = match choice.below(4) {
                    0 => inner(choice),
                    _ => Box::new(Self::Exists(inner(choice))),
                };
                let branches = choice.below(3);
                let then = (branches != 1).then(|| inner(choice));
                let otherwise = (branches != 2).then(|| inner(choice));
                Self::If(condition, then, otherwise)
            }
            13 => Self::Distinct(inner(choice)),
            14 => Self::Concat((0..choice.below(4)).map(|_| *inner(choice)).collect()),
            15 | 16 => Self::Count(inner(choice)),
            17 | 18 => Self::IsIri(inner(choice)),
            _ => {
                let functions = [
                    ("coalesce", 1 + choice.below(3)),
                    ("logical-and", 2),
                    ("logical-or", 2),
                    ("if", 3),
                ];
                let (name, arguments) = functions[choice.below(4)];
                let arguments = (0..arguments).map(|_| *inner(choice)).collect();
                Self::WithErrors(name, arguments)
            }
        }
    }
    /// What SPARQL says about these functions. No node and several are an error for them.
    fn with_errors(name: &str, values: &[Option<String>]) -> Option<String> {
        let truth = |value: &Option<String>| match value.as_deref()? {
            TRUE => Some(true),
            FALSE => Some(false),
            // A number other than zero, and a text that is not empty.
            text if text.starts_with('"') => Some(text != integer(0)),
            _ => None,
        };
        let of = |holds| Some(if holds { TRUE } else { FALSE }.to_owned());
        let decided = |decides| {
            let sides = [&values[0], &values[1]].map(truth);
            match sides.contains(&Some(decides)) {
                true => of(decides),
                false if sides.contains(&None) => None,
                false => of(!decides),
            }
        };
        match name {
            "coalesce" => values.iter().flatten().next().cloned(),
            "logical-and" => decided(false),
            "logical-or" => decided(true),
            _ => values[if truth(&values[0])? { 1 } else { 2 }].clone(),
        }
    }
    fn nodes(&self, data: &Data, focus: Option<&String>) -> Nodes {
        let truth = |holds| Ok(vec![if holds { TRUE } else { FALSE }.to_owned()]);
        Ok(match self {
            Self::Constant(node) => vec![node.clone()],
            Self::Empty => Vec::new(),
            Self::Focus => vec![focus.ok_or(())?.clone()],
            Self::List(nodes) => nodes.clone(),
            Self::Path(path, start) => {
                let starts = match start {
                    Some(start) => start.nodes(data, focus)?,
                    None => vec![focus.ok_or(())?.clone()],
                };
                match &starts[..] {
                    [] => Vec::new(),
                    [start] => path.from(data, start, false).into_iter().collect(),
                    _ => return Err(()),
                }
            }
            Self::Exists(inner) => return truth(!inner.nodes(data, focus)?.is_empty()),
            Self::If(condition, then, otherwise) => {
                let branch = match condition.nodes(data, focus)? == [TRUE] {
                    true => then,
                    false => otherwise,
                };
                match branch {
                    Some(branch) => branch.nodes(data, focus)?,
                    None => Vec::new(),
                }
            }
            Self::Distinct(inner) => {
                let mut seen = BTreeSet::new();
                let mut nodes = inner.nodes(data, focus)?;
                nodes.retain(|node| seen.insert(node.clone()));
                nodes
            }
            Self::Concat(members) => {
                let members = members.iter().map(|member| member.nodes(data, focus));
                members.collect::<Result<Vec<_>, _>>()?.concat()
            }
            Self::Count(inner) => vec![integer(inner.nodes(data, focus)?.len())],
            Self::IsIri(inner) => match &inner.nodes(data, focus)?[..] {
                [] => Vec::new(),
                [node] => return truth(node.starts_with('<')),
                _ => return Err(()),
            },
            Self::Instances(classes) => {
                let nodes = classes.iter().flat_map(|class| data.instances(class));
                nodes.collect::<BTreeSet<_>>().into_iter().collect()
            }
            Self::WithErrors(name, arguments) => {
                let values = arguments.iter().map(|one| {
                    let nodes = one.nodes(data, focus).ok()?;
                    let [node] = &nodes[..] else { return None };
                    Some(node.clone())
                });
                let values: Vec<_> = values.collect();
                vec![Self::with_errors(name, &values).ok_or(())?]
            }
        })
    }
}

/// Writes shapes as statements.
#[derive(Default)]
struct Writer {
    text: String,
    nodes: usize,
}
impl Writer {
    fn blank(&mut self) -> String {
        self.nodes += 1;
        format!("_:b{}", self.nodes)
    }
    fn add(&mut self, subject: &str, property: &str, object: &str) {
        self.text += &format!("{subject} {property} {object} .\n");
    }
    fn node(&mut self, parts: &[(String, String)]) -> String {
        let node = self.blank();
        for (property, value) in parts {
            self.add(&node, property, value);
        }
        node
    }
    fn list(&mut self, members: &[String]) -> String {
        members.iter().rev().fold(NIL.to_owned(), |rest, member| {
            self.node(&[(FIRST.to_owned(), member.clone()), (REST.to_owned(), rest)])
        })
    }
    fn path(&mut self, path: &Path) -> String {
        let (name, value) = match path {
            Path::Property(property) => return (*property).to_owned(),
            Path::Sequence(paths) => {
                let paths: Vec<_> = paths.iter().map(|path| self.path(path)).collect();
                return self.list(&paths);
            }
            Path::Inverse(path) => ("inversePath", self.path(path)),
            Path::ZeroOrOne(path) => ("zeroOrOnePath", self.path(path)),
            Path::ZeroOrMore(path) => ("zeroOrMorePath", self.path(path)),
            Path::OneOrMore(path) => ("oneOrMorePath", self.path(path)),
            Path::Alternative(paths) => {
                let paths: Vec<_> = paths.iter().map(|path| self.path(path)).collect();
                ("alternativePath", self.list(&paths))
            }
        };
        self.node(&[(format!("<{SH}{name}>"), value)])
    }
    fn expression(&mut self, expression: &Expression) -> String {
        let parts = match expression {
            Expression::Constant(node) => return node.clone(),
            Expression::List(nodes) => return self.list(nodes),
            // There is no variable with this name, so it gives nothing.
            Expression::Empty => vec![("var", "\"other\"".to_owned())],
            Expression::Focus => vec![("var", "\"focusNode\"".to_owned())],
            Expression::Path(path, start) => {
                let path = ("pathValues", self.path(path));
                let start = start
                    .as_ref()
                    .map(|start| ("focusNode", self.expression(start)));
                [path].into_iter().chain(start).collect()
            }
            Expression::Exists(inner) => vec![("exists", self.expression(inner))],
            Expression::Distinct(inner) => vec![("distinct", self.expression(inner))],
            Expression::Count(inner) => vec![("count", self.expression(inner))],
            Expression::IsIri(inner) => {
                let argument = self.expression(inner);
                let arguments = self.list(&[argument]);
                return self.node(&[(IS_IRI.to_owned(), arguments)]);
            }
            Expression::WithErrors(name, arguments) => {
                let arguments: Vec<_> = arguments.iter().map(|one| self.expression(one)).collect();
                let arguments = self.list(&arguments);
                return self.node(&[(format!("<http://www.w3.org/ns/sparql#{name}>"), arguments)]);
            }
            Expression::If(condition, then, otherwise) => {
                let condition = ("if", self.expression(condition));
                let then = then.as_ref().map(|then| ("then", self.expression(then)));
                let otherwise = otherwise
                    .as_ref()
                    .map(|other| ("else", self.expression(other)));
                [condition]
                    .into_iter()
                    .chain(then)
                    .chain(otherwise)
                    .collect()
            }
            Expression::Concat(members) => {
                let members: Vec<_> = members.iter().map(|one| self.expression(one)).collect();
                vec![("concat", self.list(&members))]
            }
            Expression::Instances(classes) => {
                let classes: Vec<_> = classes.iter().map(|class| (*class).to_owned()).collect();
                vec![("instancesOf", self.list(&classes))]
            }
        };
        let parts = parts.into_iter();
        let parts: Vec<_> = parts
            .map(|(name, value)| (format!("<{SHNEX}{name}>"), value))
            .collect();
        self.node(&parts)
    }
}

struct Data(BTreeSet<[String; 3]>);
impl Data {
    fn new(choice: &mut Choice) -> Self {
        let mut facts = BTreeSet::from([["<urn:D>", BELOW, "<urn:C>"].map(str::to_owned)]);
        for _ in 0..5 + choice.below(8) {
            let [subject, object] = [(); 2].map(|()| format!("<urn:n{}>", choice.below(5)));
            let [property, object] = match choice.below(5) {
                0 => [
                    TYPE.to_owned(),
                    choice.of(&["<urn:C>", "<urn:D>"]).to_owned(),
                ],
                1 => ["<urn:p>".to_owned(), integer(choice.below(3))],
                2 => ["<urn:p>".to_owned(), "\"x\"".to_owned()],
                _ => [choice.of(&["<urn:p>", "<urn:q>"]).to_owned(), object],
            };
            facts.insert([subject, property, object]);
        }
        Self(facts)
    }
    fn instances(&self, class: &str) -> Vec<String> {
        let is_of = |known: &str| known == class || (known, class) == ("<urn:D>", "<urn:C>");
        let facts = self.0.iter().filter(|[_, p, o]| p == TYPE && is_of(o));
        facts.map(|[subject, ..]| subject.clone()).collect()
    }
}
/// A triple rule, and the property whose values it is for, if it belongs to a shape.
#[derive(Debug)]
struct Rule {
    parts: [Option<Expression>; 3],
    target: Option<&'static str>,
}
impl Rule {
    fn new(choice: &mut Choice) -> Self {
        let target = choice.below(6) > 0;
        let target = target.then(|| choice.of(&["<urn:p>", "<urn:q>"]));
        let subject = (choice.below(3) == 0).then(|| Expression::new(choice, 1));
        let predicate = match choice.below(4) {
            0 => Expression::new(choice, 1),
            1 => Expression::List(vec!["<urn:r>".to_owned(), "<urn:s>".to_owned()]),
            _ => Expression::Constant("<urn:r>".to_owned()),
        };
        let object = (choice.below(12) > 0).then(|| Expression::new(choice, 3));
        let parts = [subject, Some(predicate), object];
        Self { parts, target }
    }
    fn shapes(&self) -> String {
        let mut writer = Writer::default();
        writer.add("<urn:rule>", TYPE, &format!("<{SH}TripleRule>"));
        // What it counts is then not changed by what it infers.
        writer.add("<urn:rule>", &format!("<{SH}runOnce>"), TRUE);
        for (part, name) in self.parts.iter().zip(["subject", "predicate", "object"]) {
            if let Some(part) = part {
                let node = writer.expression(part);
                writer.add("<urn:rule>", &format!("<{SH}{name}>"), &node);
            }
        }
        if let Some(target) = self.target {
            writer.add("<urn:shape>", &format!("<{SH}targetObjectsOf>"), target);
            writer.add("<urn:shape>", &format!("<{SH}rule>"), "<urn:rule>");
        }
        writer.text
    }
    /// The nodes that it is for. A global rule runs once, without one.
    fn focus_nodes<'d>(&self, data: &'d Data) -> Vec<Option<&'d String>> {
        let Some(target) = self.target else {
            return vec![None];
        };
        let facts = data.0.iter().filter(|[_, property, _]| property == target);
        let nodes: BTreeSet<_> = facts.map(|[.., object]| object).collect();
        nodes.into_iter().map(Some).collect()
    }
    /// The facts that it infers, or a failure.
    fn facts(&self, data: &Data) -> Result<BTreeSet<[String; 3]>, ()> {
        let mut found = BTreeSet::new();
        for focus in self.focus_nodes(data) {
            let part = |part: &Option<Expression>| match part {
                Some(expression) => expression.nodes(data, focus),
                None => Ok(focus.into_iter().cloned().collect()),
            };
            let [subjects, predicates, objects] = &self.parts;
            let [subjects, predicates, objects] =
                [part(subjects)?, part(predicates)?, part(objects)?];
            for subject in &subjects {
                for predicate in &predicates {
                    let is_triple = subject.starts_with('<') && predicate.starts_with('<');
                    for object in objects.iter().filter(|_| is_triple) {
                        found.insert([subject, predicate, object].map(String::clone));
                    }
                }
            }
        }
        found.retain(|fact| !data.0.contains(fact));
        Ok(found)
    }
}
fn shown(quad: &Quad) -> [String; 3] {
    let show = |term: &Term| match term {
        Term::Iri(iri) => format!("<{iri}>"),
        Term::Literal(literal) => match literal.metadata().datatype().as_str() {
            "http://www.w3.org/2001/XMLSchema#string" => format!("\"{}\"", literal.lexical()),
            datatype => format!("\"{}\"^^<{datatype}>", literal.lexical()),
        },
        term => panic!("no rule makes {term:?}"),
    };
    let Subject::Iri(subject) = quad.triple().subject() else {
        panic!("no rule makes a blank node");
    };
    let predicate = quad.triple().predicate();
    [
        format!("<{subject}>"),
        format!("<{predicate}>"),
        show(quad.triple().object()),
    ]
}
fn graph(text: &str) -> ShapesGraph {
    let mut graph = ShapesGraph::default();
    for quad in Reader::new().quads(text) {
        let triple = quad.triple();
        let subject = match triple.subject() {
            Subject::Iri(iri) => Term::Iri(iri.clone()),
            Subject::BlankNode(node) => Term::BlankNode(node.clone()),
            Subject::Extension(never) => match *never {},
        };
        let (predicate, object) = (triple.predicate().clone(), triple.object().clone());
        graph.insert(subject, predicate, object).unwrap();
    }
    graph
}

#[tokio::test]
async fn expressions_give_what_the_standard_says() {
    let [mut same, mut unsupported, mut failed, mut early] = [0; 4];
    for case in 0..2000 {
        let choice = &mut Choice(case);
        let data = Data::new(choice);
        let rule = Rule::new(choice);
        let lines = data.0.iter().map(|fact| fact.join(" ") + " .\n");
        let mut lines = lines.collect::<String>();
        let mut engine = Engine::new().rule_sets([]);
        // The engine has to find all parts of the expressions if they are among the inputs.
        match case % 2 {
            0 => lines += &rule.shapes(),
            _ => engine = engine.shapes(graph(&rule.shapes())),
        }
        let quads = Reader::new().quads(&lines);
        let mut results = Collected::default();
        let end = engine.run(Batches::new(&quads, 100), &mut results).await;
        let expected = rule.facts(&data);
        let refusal = match end {
            Ok(end) => {
                assert!(matches!(end, RunEnd::Complete(_)));
                let mut findings = results.findings.iter();
                let unused = findings.find(|f| f.kind == FindingKind::UnusedRules);
                unused.map(|finding| finding.message.clone())
            }
            Err(error) => Some(error.to_string()),
        };
        if let Some(message) = refusal {
            if message.contains("is not supported yet") {
                unsupported += 1;
            } else {
                let shown = || format!("{message} in {case}:\n{}{rule:#?}", rule.shapes());
                assert!(message.contains(" fails: "), "{}", shown());
                // A rule that fails for every node is refused, also if there is none.
                let is_unused = rule.focus_nodes(&data).is_empty();
                assert!(expected.is_err() || is_unused, "{}", shown());
                failed += usize::from(expected.is_err());
                early += usize::from(expected.is_ok());
            }
            continue;
        }
        let found: BTreeSet<_> = results.facts.iter().map(shown).collect();
        let shown = || format!("{case}:\n{}{rule:#?}", rule.shapes());
        let expected = expected.unwrap_or_else(|()| panic!("no failure in {}", shown()));
        assert_eq!(found, expected, "{}", shown());
        same += usize::from(!found.is_empty());
    }
    println!(
        "{same} with facts, {unsupported} not supported, {failed} fail, {early} have no focus node"
    );
    assert!(same > 500, "enough cases have to show something");
}
