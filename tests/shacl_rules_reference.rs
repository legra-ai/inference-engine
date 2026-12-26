//! Rules of SHACL have the results that a literal reading of the standard gives.
//!
//! The other side does exactly what the draft says, with another SPARQL engine: it runs every
//! query for every focus node in each iteration, and knows no order in which that is not needed.
#![cfg(feature = "cli")]
#[path = "shacl_rules_reference/condition.rs"]
mod condition;
mod engine_support;
#[path = "shacl_rules_reference/paths.rs"]
mod paths;
#[path = "shacl_rules_reference/values.rs"]
mod values;
use condition::Shape;
use engine_support::{Batches, Choice, Reader};
use inference_engine::{
    engine::{Collected, Engine, FindingKind, RuleSet, RunEnd},
    shacl::ShapesGraph,
};
use oxigraph::{
    model::{GraphName, NamedNode, Quad as OxQuad, Term as OxTerm, Triple, Variable},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use rdf_structural_model::{Quad, Subject, Term};
use std::collections::{BTreeMap, BTreeSet};

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const BELOW: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const SH: &str = "http://www.w3.org/ns/shacl#";
const BASE: &str = "urn:graph:base";

/// What the rules of a case are made of.
trait Parts {
    fn property(&mut self) -> &'static str;
    fn node(&mut self) -> String;
    fn class(&mut self) -> &'static str;
}
impl Parts for Choice {
    fn property(&mut self) -> &'static str {
        self.of(&["<urn:p>", "<urn:q>", "<urn:r>", "<urn:p>", "<urn:q>", "a"])
    }
    fn node(&mut self) -> String {
        format!("<urn:n{}>", self.below(5))
    }
    fn class(&mut self) -> &'static str {
        self.of(&["<urn:C>", "<urn:D>", "<urn:E>"])
    }
}
#[derive(Debug)]
struct Rule {
    layer: usize,
    order: usize,
    once: bool,
    query: String,
    /// `None` for a rule of no shape.
    targets: Option<Vec<Target>>,
    conditions: Vec<Shape>,
    /// The shapes that are classes, among those of the case.
    classes: Vec<usize>,
}
/// What the rules of a comparison have beside ordinary queries.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Extra {
    Nothing,
    Conditions,
    Paths,
    Values,
}
/// The classes that are shapes, too. The second one is below the first one.
const CLASSES: [&str; 2] = ["urn:C", "urn:D"];
#[derive(Debug)]
enum Target {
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
                _ => Target::Node(choice.node()),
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
        let query = match extra {
            Extra::Paths if choice.below(3) > 0 => paths::query(choice, this),
            Extra::Values if choice.below(3) > 0 => values::query(choice, this, once),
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

/// What the draft says, word for word.
struct Reference {
    store: Store,
    classes: Vec<Shape>,
    /// The rule sets that count as entailment, if there are some.
    entailment: Option<Engine>,
}
impl Reference {
    fn iri(text: &str) -> NamedNode {
        NamedNode::new(text.trim_matches(['<', '>'])).unwrap()
    }
    fn new(data: &str, classes: Vec<Shape>, entailment: Option<Engine>) -> Self {
        let store = Store::new().unwrap();
        store
            .load_from_slice(oxigraph::io::RdfFormat::NTriples, data.as_bytes())
            .unwrap();
        for quad in store.iter().map(Result::unwrap).collect::<Vec<_>>() {
            let base = OxQuad {
                graph_name: Self::iri(BASE).into(),
                ..quad
            };
            store.insert(&base).unwrap();
        }
        Self {
            store,
            classes,
            entailment,
        }
    }
    fn facts(&self) -> Vec<Triple> {
        let facts =
            self.store
                .quads_for_pattern(None, None, None, Some(GraphName::DefaultGraph.as_ref()));
        facts.map(|quad| quad.unwrap().into()).collect()
    }
    fn add(&self, facts: impl IntoIterator<Item = Triple>) -> bool {
        let mut is_new = false;
        for fact in facts {
            let quad = fact.in_graph(GraphName::DefaultGraph);
            is_new |= !self.store.contains(&quad).unwrap();
            self.store.insert(&quad).unwrap();
        }
        is_new
    }
    /// Everything that the rule sets infer from the facts.
    async fn entail(&self) {
        let Some(engine) = &self.entailment else {
            return;
        };
        let facts = self.facts();
        let text: String = facts.iter().map(|fact| format!("{fact} .\n")).collect();
        let quads = Reader::new().quads(&text);
        let mut results = Collected::default();
        let end = engine.run(Batches::new(&quads, 100), &mut results).await;
        assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
        let inferred: String = results.facts.iter().map(line).collect();
        let parsed = oxigraph::io::RdfParser::from_format(oxigraph::io::RdfFormat::NTriples);
        let parsed = parsed.lenient().for_slice(inferred.as_bytes());
        self.add(parsed.map(|quad| quad.unwrap().into()));
    }
    fn objects(&self, subject: Option<&OxTerm>, property: &str) -> Vec<(OxTerm, OxTerm)> {
        let property = match property {
            "a" => Self::iri(TYPE),
            property => Self::iri(property),
        };
        let facts = self.facts().into_iter();
        let facts = facts.filter(|fact| fact.predicate == property);
        let facts = facts.map(|fact| (fact.subject.into(), fact.object));
        facts
            .filter(|(own, _)| subject.is_none_or(|wanted| wanted == own))
            .collect()
    }
    fn instances(&self, class: &str) -> BTreeSet<String> {
        let mut classes: BTreeSet<_> = [class.to_owned()].into();
        let below = self.objects(None, BELOW);
        loop {
            let known = classes.len();
            for (class, above) in &below {
                if classes.contains(&above.to_string()) {
                    classes.insert(class.to_string());
                }
            }
            if classes.len() == known {
                break;
            }
        }
        let rows = self.objects(None, "a").into_iter();
        let rows = rows.filter(|(_, class)| classes.contains(&class.to_string()));
        rows.map(|(subject, _)| subject.to_string()).collect()
    }
    fn is_focus_node(&self, rule: &Rule, node: &OxTerm) -> bool {
        let classes = rule
            .classes
            .iter()
            .flat_map(|class| &self.classes[..=*class]);
        let mut conditions = rule.conditions.iter().chain(classes);
        conditions.all(|shape| shape.conforms(node, self))
    }
    fn focus_nodes(&self, targets: &[Target]) -> BTreeSet<String> {
        let mut nodes = BTreeSet::new();
        for target in targets {
            match target {
                Target::Node(node) => _ = nodes.insert(node.clone()),
                Target::SubjectsOf(property) => {
                    let rows = self.objects(None, property).into_iter();
                    nodes.extend(rows.map(|(subject, _)| subject.to_string()));
                }
                Target::ObjectsOf(property) => {
                    let rows = self.objects(None, property).into_iter();
                    nodes.extend(rows.map(|(_, object)| object.to_string()));
                }
                Target::Class(class) => {
                    nodes.extend(self.instances(class));
                }
            }
        }
        nodes
    }
    fn execute(&self, rule: &Rule) -> Vec<Triple> {
        // A blank node keeps its identity only as a term.
        let terms: BTreeMap<String, OxTerm> = self
            .facts()
            .into_iter()
            .flat_map(|fact| [fact.subject.into(), fact.object])
            .map(|term: OxTerm| (term.to_string(), term))
            .collect();
        let nodes = match &rule.targets {
            None => vec![None],
            Some(targets) => {
                let nodes = self.focus_nodes(targets).into_iter();
                nodes
                    .map(|node| {
                        let known = terms.get(&node).cloned();
                        known.unwrap_or_else(|| Self::iri(&node).into())
                    })
                    .filter(|node| self.is_focus_node(rule, node))
                    .map(Some)
                    .collect()
            }
        };
        let mut found = Vec::new();
        for node in nodes {
            let query = SparqlEvaluator::new().parse_query(&paths::without_either(&rule.query));
            let mut query = query.unwrap_or_else(|error| panic!("{error}: {}", rule.query));
            if let Some(node) = node {
                query = query.substitute_variable(Variable::new_unchecked("this"), node);
            }
            let Ok(QueryResults::Graph(triples)) = query.on_store(&self.store).execute() else {
                panic!("{} is no CONSTRUCT", rule.query);
            };
            found.extend(triples.map(Result::unwrap));
        }
        found
    }
    /// One iteration over some rules. Returns whether it inferred something new.
    async fn iterate<'r>(&self, rules: impl Iterator<Item = &'r Rule>) -> bool {
        let mut groups: BTreeMap<usize, Vec<&Rule>> = BTreeMap::new();
        for rule in rules {
            groups.entry(rule.order).or_default().push(rule);
        }
        let mut is_new = false;
        for rules in groups.values() {
            self.entail().await;
            let found: Vec<_> = rules.iter().flat_map(|rule| self.execute(rule)).collect();
            is_new |= self.add(found);
        }
        is_new
    }
    /// Returns whether it came to an end.
    async fn run(&self, rules: &[Rule]) -> bool {
        for layer in 0..2 {
            let of_layer = || rules.iter().filter(move |rule| rule.layer == layer);
            self.iterate(of_layer().filter(|rule| rule.once)).await;
            let mut iterations = 0;
            while self.iterate(of_layer().filter(|rule| !rule.once)).await {
                iterations += 1;
                if iterations > 25 {
                    return false;
                }
            }
        }
        self.entail().await;
        true
    }
}
fn line(quad: &Quad) -> String {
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
fn alike(facts: impl Iterator<Item = String>) -> Vec<String> {
    let same = |term: &str| match term.starts_with("_:") {
        true => "_:".to_owned(),
        false => term.to_owned(),
    };
    let facts = facts.map(|fact| fact.split(' ').map(same).collect::<Vec<_>>().join(" "));
    let mut facts: Vec<_> = facts.collect();
    facts.sort_unstable();
    facts
}
fn data(choice: &mut Choice) -> String {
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
fn shapes(rules: &[Rule], classes: &[Shape]) -> ShapesGraph {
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
fn engine(sets: &[&str]) -> Engine {
    Engine::new().rule_sets(sets.iter().map(|name| name.parse::<RuleSet>().unwrap()))
}
async fn compare(sets: &[&str], extra: Extra, count: u64) {
    let (mut inferred, mut useful, mut endless) = (0, 0, 0);
    for case in 0..count {
        let choice = &mut Choice(case);
        let mut data = data(choice);
        if extra == Extra::Paths {
            data += &paths::known();
        }
        // Each statement once.
        let stated: BTreeSet<_> = data.lines().collect();
        let data: String = stated.iter().map(|line| format!("{line}\n")).collect();
        let rules: Vec<_> = (0..2 + choice.below(4))
            .map(|_| Rule::new(choice, extra))
            .collect();
        let classes = 0..if extra == Extra::Conditions { 2 } else { 0 };
        let classes: Vec<_> = classes.map(|_| Shape::new(choice, None, 1)).collect();
        let run = engine(sets).shapes(shapes(&rules, &classes));
        let reference = Reference::new(&data, classes, (!sets.is_empty()).then(|| engine(sets)));
        if !reference.run(&rules).await {
            endless += 1;
            continue;
        }
        let quads = Reader::new().quads(&data);
        let mut results = Collected::default();
        let end = run.run(Batches::new(&quads, 100), &mut results).await;
        let end = end.unwrap_or_else(|error| panic!("{case}: {error}\n{data}{rules:#?}"));
        assert!(matches!(end, RunEnd::Complete(_)));
        let mut findings = results.findings.iter();
        let refused = findings.find(|finding| finding.kind == FindingKind::UnusedRules);
        assert!(refused.is_none(), "{case}: {refused:#?}");
        let ours = alike(results.facts.iter().map(line));
        let expected = reference.facts().into_iter().map(|fact| {
            let object = match &fact.object {
                OxTerm::Literal(literal) => {
                    format!("\"{}\"^^{}", literal.value(), literal.datatype())
                }
                term => term.to_string(),
            };
            format!("{} {} {object} .\n", fact.subject, fact.predicate)
        });
        let expected = alike(expected.filter(|fact| !stated.contains(fact.trim_end())));
        inferred += ours.len();
        let has_order = |rule: &Rule| {
            rule.once || rule.query.contains("NOT EXISTS {") || rule.query.contains("COUNT")
        };
        useful += u64::from(!ours.is_empty() && rules.iter().any(has_order));
        // Two facts can look the same here.
        let only = |one: &[String], other: &[String]| -> String {
            let mut rest = other.to_vec();
            let only = one.iter().filter(|fact| {
                let place = rest.iter().position(|other| other == *fact);
                place.map(|place| rest.swap_remove(place)).is_none()
            });
            only.map(String::as_str).collect()
        };
        assert!(
            ours == expected,
            "case {case}, too many:\n{}missing:\n{}for:\n{data}{rules:#?}",
            only(&ours, &expected),
            only(&expected, &ours),
        );
    }
    println!("{inferred} facts, {useful} cases with steps and facts, {endless} without an end");
    assert!(useful > count / 2, "most cases have to show something");
}

#[tokio::test]
async fn rules_alone_infer_what_the_draft_says() {
    compare(&[], Extra::Nothing, 600).await;
}
#[tokio::test]
async fn before_each_step_everything_is_entailed() {
    // It has no axioms, which the other side would have to know as well.
    compare(&["rdfs-core"], Extra::Nothing, 300).await;
}
#[tokio::test]
async fn focus_nodes_conform_to_the_conditions() {
    compare(&[], Extra::Conditions, 1000).await;
}
#[tokio::test]
async fn conditions_see_what_is_entailed() {
    compare(&["rdfs-core"], Extra::Conditions, 300).await;
}
#[tokio::test]
async fn paths_lead_where_sparql_says() {
    compare(&[], Extra::Paths, 400).await;
}
#[tokio::test]
async fn paths_follow_what_is_entailed() {
    compare(&["rdfs-core"], Extra::Paths, 120).await;
}
#[tokio::test]
async fn solutions_go_on_without_a_value() {
    compare(&[], Extra::Values, 4000).await;
}
#[tokio::test]
async fn named_rules_see_what_has_no_value() {
    compare(&["rdfs-core"], Extra::Values, 800).await;
}
