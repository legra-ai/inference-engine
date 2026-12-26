//! SHACL rules with expected and temporary facts give what a plain evaluation gives.
//!
//! The other side goes through the steps of the standard with sets of facts. With RDFS, every
//! set is closed first, and the result is what follows from the facts that stay.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Choice, Reader};
use inference_engine::engine::{Collected, Engine, FindingKind, RuleSet, RunEnd};
use rdf_structural_model::{Quad, Subject, Term};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

const SH: &str = "http://www.w3.org/ns/shacl#";
const SHNEX: &str = "http://www.w3.org/ns/shacl-node-expr#";
const SPARQL: &str = "http://www.w3.org/ns/sparql#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const REIFIES: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies>";
const TEMPORARY: &str = "<http://www.w3.org/ns/shacl#tempTriple>";
const TRUE: &str = "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>";
const BELOW: &str = "<http://www.w3.org/2000/01/rdf-schema#subPropertyOf>";
const NODES: [&str; 4] = ["<urn:a>", "<urn:b>", "<urn:c>", "<urn:d>"];
const REIFIERS: [&str; 3] = ["<urn:r>", "<urn:s>", "<urn:t>"];
const PROPERTIES: [&str; 4] = ["<urn:p>", "<urn:q>", "<urn:v>", "<urn:w>"];
/// Some more, of which shapes calculate values.
const CALCULATED: [&str; 2] = ["<urn:e>", "<urn:f>"];

/// The statements of a case.
#[derive(Default)]
struct Text {
    lines: String,
    nodes: usize,
}
impl Text {
    fn about(&mut self, node: &str, rows: &[(String, String)]) {
        for (property, value) in rows {
            self.lines += &format!("{node} <{property}> {value} .\n");
        }
    }
    /// A blank node with some properties.
    fn node(&mut self, rows: &[(String, String)]) -> String {
        self.nodes += 1;
        let node = format!("_:n{}", self.nodes);
        self.about(&node, rows);
        node
    }
    fn list(&mut self, members: &[String]) -> String {
        members
            .iter()
            .rev()
            .fold(format!("<{RDF}nil>"), |rest, member| {
                let first = (format!("{RDF}first"), member.clone());
                self.node(&[first, (format!("{RDF}rest"), rest)])
            })
    }
}

type Fact = [String; 3];
type Facts = BTreeSet<Fact>;
type Values = BTreeMap<&'static str, String>;

fn fact(parts: [&str; 3]) -> Fact {
    parts.map(str::to_owned)
}
/// Facts with variables, such as `?x`.
type Pattern = [&'static str; 3];

#[derive(Clone, Debug)]
enum Expression {
    Constant(&'static str),
    Path(&'static str),
    /// `STR` of the one node of a path.
    Text(&'static str),
    /// Whether a path leads to exactly `<urn:a>`, and if so, this node.
    If(&'static str, &'static str),
}
#[derive(Debug)]
struct Shape {
    property: &'static str,
    /// Its focus nodes are the subjects of this property.
    target: &'static str,
    /// Or else the values of this property for them.
    inside: Option<&'static str>,
    values: Option<Expression>,
    default: Option<Expression>,
}
#[derive(Debug)]
struct Rule {
    layer: usize,
    order: usize,
    expected: Option<&'static str>,
    head: Vec<Pattern>,
    /// A reifier, for this fact, and whether it is temporary.
    reified: Option<(&'static str, Pattern, bool)>,
    body: Vec<Pattern>,
}
#[derive(Debug)]
struct Case {
    data: Facts,
    shapes: Vec<Shape>,
    rules: Vec<Rule>,
    is_rdfs: bool,
}

impl Expression {
    fn new(choice: &mut Choice) -> Self {
        let path = choice.of(&PROPERTIES);
        match choice.below(6) {
            0 => Self::Constant(choice.of(&NODES)),
            1 | 2 => Self::Text(path),
            3 => Self::If(path, choice.of(&NODES)),
            _ => Self::Path(path),
        }
    }
    /// The node that stands for it.
    fn write(&self, text: &mut Text) -> String {
        let path = |text: &mut Text, path: &str| {
            text.node(&[(format!("{SHNEX}pathValues"), path.to_owned())])
        };
        match self {
            Self::Constant(node) => (*node).to_owned(),
            Self::Path(property) => path(text, property),
            Self::Text(property) => {
                let argument = path(text, property);
                let arguments = text.list(&[argument]);
                text.node(&[(format!("{SPARQL}str"), arguments)])
            }
            Self::If(property, node) => {
                let argument = path(text, property);
                let arguments = text.list(&[argument, "<urn:a>".to_owned()]);
                let is_it = text.node(&[(format!("{SPARQL}equals"), arguments)]);
                let then = (format!("{SHNEX}then"), (*node).to_owned());
                text.node(&[(format!("{SHNEX}if"), is_it), then])
            }
        }
    }
    /// The nodes, or a failure.
    fn nodes(&self, facts: &Facts, focus: &str) -> Result<BTreeSet<String>, ()> {
        let ends = |property: &str| -> Vec<String> {
            let ends = facts.iter().filter(|[s, p, _]| s == focus && p == property);
            ends.map(|[.., end]| end.clone()).collect()
        };
        let one = |property: &str| match &ends(property)[..] {
            [] => Ok(None),
            [one] => Ok(Some(one.clone())),
            _ => Err(()),
        };
        Ok(match self {
            Self::Constant(node) => BTreeSet::from([(*node).to_owned()]),
            Self::Path(property) => ends(property).into_iter().collect(),
            Self::Text(property) => {
                let text = |node: String| match node.strip_prefix('<') {
                    Some(iri) => format!("\"{}\"", iri.trim_end_matches('>')),
                    None => node,
                };
                one(property)?.map(text).into_iter().collect()
            }
            Self::If(property, node) => {
                let is_it = one(property)?.is_some_and(|end| end == "<urn:a>");
                is_it.then(|| (*node).to_owned()).into_iter().collect()
            }
        })
    }
}
impl Shape {
    fn new(choice: &mut Choice) -> Self {
        let kinds = choice.below(3);
        Self {
            property: choice.of(&CALCULATED),
            target: choice.of(&PROPERTIES),
            inside: (choice.below(3) == 0).then(|| choice.of(&PROPERTIES)),
            values: (kinds != 0).then(|| Expression::new(choice)),
            default: (kinds != 1).then(|| Expression::new(choice)),
        }
    }
    fn write(&self, text: &mut Text) {
        let path = |path: &str| (format!("{SH}path"), path.to_owned());
        let mut rows = vec![path(self.property)];
        for (name, expression) in [("values", &self.values), ("defaultValue", &self.default)] {
            if let Some(expression) = expression {
                rows.push((format!("{SH}{name}"), expression.write(text)));
            }
        }
        let mut shape = text.node(&rows);
        if let Some(inside) = self.inside {
            shape = text.node(&[path(inside), (format!("{SH}property"), shape)]);
        }
        let target = (format!("{SH}targetSubjectsOf"), self.target.to_owned());
        text.node(&[target, (format!("{SH}property"), shape)]);
    }
    /// What it adds to some facts.
    fn facts(&self, facts: &Facts) -> Result<Facts, ()> {
        let target = facts.iter().filter(|[_, p, _]| p == self.target);
        let mut nodes: BTreeSet<_> = target.map(|[s, ..]| s.clone()).collect();
        if let Some(inside) = self.inside {
            let ends = facts
                .iter()
                .filter(|[s, p, _]| p == inside && nodes.contains(s));
            nodes = ends.map(|[.., end]| end.clone()).collect();
        }
        let mut found = Facts::new();
        for focus in nodes {
            let add = |found: &mut Facts, nodes: BTreeSet<String>| {
                let is_subject = focus.starts_with('<');
                for node in nodes.iter().filter(|_| is_subject) {
                    found.insert(fact([&focus, self.property, node]));
                }
            };
            let values = self.values.as_ref();
            let values = values.map(|values| values.nodes(facts, &focus));
            let values = values.transpose()?.unwrap_or_default();
            let has_own = facts
                .iter()
                .any(|[s, p, _]| *s == focus && p == self.property);
            let is_missing = values.is_empty() && !has_own;
            add(&mut found, values);
            if let Some(default) = self.default.as_ref().filter(|_| is_missing) {
                add(&mut found, default.nodes(facts, &focus)?);
            }
        }
        Ok(found)
    }
}
impl Rule {
    fn new(choice: &mut Choice) -> Self {
        let expected = (choice.below(3) == 0).then(|| choice.of(&CALCULATED));
        let read = |choice: &mut Choice| match expected {
            Some(property) if choice.below(3) > 0 => property,
            _ => choice.of(&PROPERTIES),
        };
        let body = match choice.below(4) {
            0 => vec![["?x", read(choice), "?y"], ["?y", read(choice), "?z"]],
            1 => {
                let reifier = choice.of(&REIFIERS);
                vec![["?x", read(choice), "?z"], [reifier, "<urn:note>", "?y"]]
            }
            _ => vec![["?x", read(choice), "?z"]],
        };
        let write = |choice: &mut Choice| match choice.below(8) {
            0 => choice.of(&CALCULATED),
            _ => choice.of(&PROPERTIES),
        };
        let mut head = vec![["?x", write(choice), "?z"]];
        let reified = (choice.below(2) == 0).then(|| {
            // Mostly the fact of the head, or else what the rule reads or another one.
            if choice.below(3) == 0 {
                return (choice.of(&REIFIERS), body[0], choice.below(3) == 0);
            }
            let subject = choice.of(&["?x", "?x", "?x", "<urn:a>"]);
            let property = match choice.below(3) {
                0 => write(choice),
                _ => head[0][1],
            };
            let of = [subject, property, "?z"];
            (choice.of(&REIFIERS), of, choice.below(3) > 0)
        });
        if choice.below(4) == 0 {
            head.push([choice.of(&REIFIERS), "<urn:note>", "?x"]);
        }
        Self {
            layer: choice.below(3),
            order: choice.below(2),
            expected,
            head,
            reified,
            body,
        }
    }
    fn write(&self, name: usize, text: &mut Text) {
        let line = |pattern: &Pattern| pattern.join(" ") + " . ";
        let mut head: String = self.head.iter().map(line).collect();
        if let Some((reifier, of, is_temporary)) = &self.reified {
            head += &format!("{reifier} {REIFIES} <<( {} )>> . ", of.join(" "));
            if *is_temporary {
                head += &format!("{reifier} {TEMPORARY} true . ");
            }
        }
        let body: String = self.body.iter().map(line).collect();
        let integer =
            |number: usize| format!("\"{number}\"^^<http://www.w3.org/2001/XMLSchema#integer>");
        let query = format!("\"CONSTRUCT {{ {head}}} WHERE {{ {body}}}\"");
        let mut rows = vec![
            (format!("{RDF}type"), format!("<{SH}SPARQLRule>")),
            (format!("{SH}layer"), integer(self.layer)),
            (format!("{SH}order"), integer(self.order)),
            (format!("{SH}construct"), query),
        ];
        let expected = self.expected.iter();
        rows.extend(expected.map(|one| (format!("{SH}expectedPredicate"), (*one).to_owned())));
        text.about(&format!("<urn:rule{name}>"), &rows);
    }
    fn matches(&self, facts: &Facts) -> Vec<Values> {
        let mut found = vec![Values::new()];
        for pattern in &self.body {
            let mut longer = Vec::new();
            for values in &found {
                'facts: for fact in facts {
                    let mut values = values.clone();
                    for (part, term) in pattern.iter().copied().zip(fact) {
                        let is_same = match part.starts_with('?') {
                            true => values.entry(part).or_insert_with(|| term.clone()) == term,
                            false => part == term,
                        };
                        if !is_same {
                            continue 'facts;
                        }
                    }
                    longer.push(values);
                }
            }
            found = longer;
        }
        found
    }
    fn facts(&self, facts: &Facts) -> Facts {
        let mut all = Facts::new();
        for values in self.matches(facts) {
            let term = |part: &&str| values.get(part).map_or(*part, String::as_str).to_owned();
            let filled = |pattern: &Pattern| pattern.each_ref().map(term);
            let is_triple = |fact: &Fact| fact[0].starts_with('<');
            all.extend(self.head.iter().map(filled).filter(is_triple));
            if let Some((reifier, of, is_temporary)) = &self.reified {
                let of = filled(of);
                if is_triple(&of) {
                    let of = format!("<<( {} )>>", of.join(" "));
                    all.insert(fact([reifier, REIFIES, &of]));
                }
                if *is_temporary {
                    all.insert(fact([reifier, TEMPORARY, TRUE]));
                }
            }
        }
        all
    }
}
/// What the rules concluded, for the standard's inference graph.
#[derive(Default)]
struct Inferences(Facts);
impl Inferences {
    /// Remove what is said about the reifiers of some triples.
    fn forget(&mut self, triples: &Facts) {
        let reifiers: BTreeSet<_> = triples
            .iter()
            .flat_map(|triple| self.reifiers(triple))
            .collect();
        self.0.retain(|[subject, ..]| !reifiers.contains(subject));
    }
    fn reifiers(&self, triple: &Fact) -> Vec<String> {
        let triple = format!("<<( {} )>>", triple.join(" "));
        let rows = self.0.iter();
        let rows = rows.filter(|[_, p, o]| p == REIFIES && *o == triple);
        rows.map(|[reifier, ..]| reifier.clone()).collect()
    }
    fn forget_temporary(&mut self) {
        let is_marked = |reifier: &String| self.0.contains(&fact([reifier, TEMPORARY, TRUE]));
        let rows = self.0.iter();
        let temporary = rows.filter(|triple| self.reifiers(triple).iter().any(is_marked));
        let temporary: Facts = temporary.cloned().collect();
        self.forget(&temporary);
        self.0.retain(|triple| !temporary.contains(triple));
    }
}
impl Case {
    fn new(choice: &mut Choice) -> Self {
        let mut data = Facts::new();
        for _ in 0..4 + choice.below(6) {
            let property = match choice.below(12) {
                0 => choice.of(&CALCULATED),
                _ => choice.of(&PROPERTIES),
            };
            data.insert(fact([choice.of(&NODES), property, choice.of(&NODES)]));
        }
        let is_rdfs = choice.below(4) == 0;
        if is_rdfs {
            for _ in 0..1 + choice.below(2) {
                let all = [&PROPERTIES[..], &CALCULATED].concat();
                data.insert(fact([choice.of(&all), BELOW, choice.of(&all)]));
            }
        }
        if choice.below(6) == 0 {
            let reified = format!("<<( {} )>>", ["<urn:a>", "<urn:p>", "<urn:b>"].join(" "));
            data.insert(fact([choice.of(&REIFIERS), REIFIES, &reified]));
        }
        Self {
            data,
            shapes: (0..choice.below(4)).map(|_| Shape::new(choice)).collect(),
            rules: (0..1 + choice.below(4))
                .map(|_| Rule::new(choice))
                .collect(),
            is_rdfs,
        }
    }
    fn text(&self) -> String {
        let data = self.data.iter().map(|fact| fact.join(" ") + " .\n");
        let mut text = Text {
            lines: data.collect(),
            nodes: 0,
        };
        self.shapes.iter().for_each(|shape| shape.write(&mut text));
        for (name, rule) in self.rules.iter().enumerate() {
            rule.write(name, &mut text);
        }
        text.lines
    }
    /// The facts and what RDFS adds to them, as far as somebody can see it here.
    fn closed(&self, facts: &Facts) -> Facts {
        let mut all = facts.clone();
        if !self.is_rdfs {
            return all;
        }
        loop {
            let mut new = Vec::new();
            for [below, _, above] in all.iter().filter(|[_, p, _]| p == BELOW) {
                for [subject, property, object] in &all {
                    if property == below {
                        new.push(fact([subject, above, object]));
                    }
                    if property == BELOW && object == below {
                        new.push(fact([subject, BELOW, above]));
                    }
                }
            }
            let before = all.len();
            all.extend(new);
            if all.len() == before {
                return all;
            }
        }
    }
    /// What is inferred, or a failure.
    fn inferred(&self) -> Result<Facts, ()> {
        let mut inferences = Inferences::default();
        for layer in 0..3 {
            let rules: Vec<_> = self.rules.iter().filter(|r| r.layer == layer).collect();
            let mut facts = self.closed(&self.data.union(&inferences.0).cloned().collect());
            let mut expected = Facts::new();
            for shape in &self.shapes {
                if rules
                    .iter()
                    .any(|rule| rule.expected == Some(shape.property))
                {
                    expected.extend(shape.facts(&facts)?);
                }
            }
            expected.retain(|triple| !facts.contains(triple));
            facts.extend(expected.iter().cloned());
            loop {
                facts = self.closed(&facts);
                let found: Facts = rules.iter().flat_map(|rule| rule.facts(&facts)).collect();
                let before = facts.len();
                for triple in found {
                    if !self.data.contains(&triple) {
                        inferences.0.insert(triple.clone());
                    }
                    facts.insert(triple);
                }
                if facts.len() == before {
                    break;
                }
            }
            expected.retain(|triple| !inferences.0.contains(triple));
            inferences.forget(&expected);
        }
        inferences.forget_temporary();
        let all = self.closed(&self.data.union(&inferences.0).cloned().collect());
        Ok(all.difference(&self.data).cloned().collect())
    }
}
fn shown(term: &Term) -> String {
    match term {
        Term::Iri(iri) => format!("<{iri}>"),
        Term::Literal(literal) => match literal.metadata().datatype().as_str() {
            "http://www.w3.org/2001/XMLSchema#string" => format!("\"{}\"", literal.lexical()),
            datatype => format!("\"{}\"^^<{datatype}>", literal.lexical()),
        },
        Term::Triple(triple) => {
            let predicate = triple.predicate();
            let [subject, object] = [node(triple.subject()), shown(triple.object())];
            format!("<<( {subject} <{predicate}> {object} )>>")
        }
        Term::BlankNode(node) => format!("_:{}", node.label()),
        Term::Extension(never) => match *never {},
    }
}
fn node(subject: &Subject) -> String {
    match subject {
        Subject::Iri(iri) => format!("<{iri}>"),
        Subject::BlankNode(node) => format!("_:{}", node.label()),
        Subject::Extension(never) => match *never {},
    }
}
/// The facts about terms of the case: RDFS has more to say about its own.
fn facts(quads: &[Quad]) -> Facts {
    let rows = quads.iter().map(|quad| {
        let triple = quad.triple();
        let predicate = format!("<{}>", triple.predicate());
        [node(triple.subject()), predicate, shown(triple.object())]
    });
    rows.filter(is_seen).collect()
}
fn is_seen([subject, predicate, _]: &Fact) -> bool {
    let known = [REIFIES, TEMPORARY];
    let is_own = predicate.starts_with("<urn:") || known.contains(&predicate.as_str());
    is_own && subject.starts_with("<urn:")
}

#[tokio::test]
async fn nothing_is_left_of_expected_and_temporary_facts() {
    let [mut same, mut failed, mut gone, mut unsupported] = [0; 4];
    for number in 0..600 {
        let choice = &mut Choice(number);
        let case = Case::new(choice);
        let text = case.text();
        let sets = case.is_rdfs.then_some(RuleSet::Rdfs);
        let engine = Engine::new().rule_sets(sets);
        let workers = NonZeroUsize::MIN.saturating_add(choice.below(2));
        let quads = Reader::new().quads(&text);
        let mut results = Collected::default();
        let batches = Batches::new(&quads, 100);
        let end = engine.workers(workers).run(batches, &mut results).await;
        let expected = case.inferred();
        let end = match end {
            Ok(end) => end,
            Err(error) => {
                let message = error.to_string();
                assert!(message.contains(" fails: "), "{number}: {message}\n{text}");
                assert!(expected.is_err(), "{number}: {message}\n{text}");
                failed += 1;
                continue;
            }
        };
        assert!(matches!(end, RunEnd::Complete(_)));
        let mut findings = results.findings.iter();
        let unused = findings.find(|finding| finding.kind == FindingKind::UnusedRules);
        if let Some(unused) = unused {
            // Whether such values are missing needs an absence inside an absence.
            let needs_more = |shape: &Shape| {
                shape.default.is_some() && matches!(shape.values, Some(Expression::If(..)))
            };
            let message = &unused.message;
            let is_known = message.contains("sh:defaultValue is not supported yet");
            assert!(
                is_known && case.shapes.iter().any(needs_more),
                "{number}: {message}\n{text}"
            );
            unsupported += 1;
            continue;
        }
        let expected = expected.unwrap_or_else(|()| panic!("{number} does not fail\n{text}"));
        let expected: Facts = expected.into_iter().filter(is_seen).collect();
        assert_eq!(facts(&results.facts), expected, "{number}:\n{text}");
        same += usize::from(!expected.is_empty());
        gone += usize::from(!expected.is_empty() && text.contains(TEMPORARY));
    }
    println!(
        "{same} with facts, {gone} with temporary ones, {failed} fail, {unsupported} not supported"
    );
    assert!(
        same > 300 && gone > 150 && failed > 5,
        "too few cases show something"
    );
}
