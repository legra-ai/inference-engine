//! Random graphs with equal terms, and what the plain rules say about them.
#![allow(dead_code, reason = "each test uses some of this")]
pub mod spellings;
use super::{
    naive::{Naive, Triple},
    owl_support::{Numbers, OWL, RDF, RDFS},
};
use datalog_structural_model::Program;
use inference_engine::reasoning::{RuleBlock, RuleSelection};
use rdf_reasoning::RuleId;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    num::NonZeroUsize,
    path::Path,
    process::{Command, Output},
};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// Terms in the syntax of N-Triples, by number.
#[derive(Default)]
pub struct Names {
    numbers: BTreeMap<String, u64>,
    texts: Vec<String>,
}
impl Names {
    pub fn of(&mut self, text: &str) -> u64 {
        // The command names the blank nodes of its first input so.
        let text = text.replace("_:input0_", "_:");
        *self.numbers.entry(text.clone()).or_insert_with(|| {
            self.texts.push(text);
            self.texts.len() as u64 - 1
        })
    }
    pub fn iri(&mut self, iri: &str) -> u64 {
        self.of(&format!("<{iri}>"))
    }
    pub fn text(&self, term: u64) -> &str {
        &self.texts[term as usize]
    }
    /// Whether RDF has a place for a triple.
    pub fn is_rdf(&self, [s, p, _]: &Triple) -> bool {
        !self.text(*s).starts_with('"') && self.text(*p).starts_with('<')
    }
    /// A number for each value, for the literals that have one.
    pub fn values(&mut self) -> BTreeMap<u64, usize> {
        let literals = LITERALS.iter().map(|(text, _)| *text);
        // bounded: the constants of this file.
        let literals: Vec<_> = literals.chain(ONES).chain(ZEROS).collect();
        let mut numbers = BTreeMap::new();
        let mut values = BTreeMap::new();
        for literal in literals {
            let literal = self.of(literal);
            if let Some(value) = self.value(literal) {
                let next = numbers.len();
                values.insert(literal, *numbers.entry(value).or_insert(next));
            }
        }
        values
    }
    /// The value of a literal. Literals of `urn:dt` have none that is known.
    pub fn value(&self, term: u64) -> Option<&'static str> {
        let text = self.text(term);
        if ONES.contains(&text) {
            return Some("1");
        }
        if ZEROS.contains(&text) {
            return Some("0");
        }
        let known = LITERALS.iter().find(|(known, _)| *known == text);
        known.and_then(|(_, value)| *value)
    }
}
/// Literals, and names for their values.
pub const LITERALS: [(&str, Option<&str>); 10] = [
    (
        "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        Some("1"),
    ),
    (
        "\"01\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        Some("1"),
    ),
    (
        "\"1.0\"^^<http://www.w3.org/2001/XMLSchema#decimal>",
        Some("1"),
    ),
    (
        "\"2\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        Some("2"),
    ),
    (
        "\"1\"^^<http://www.w3.org/2001/XMLSchema#double>",
        Some("1e0"),
    ),
    ("\"1\"", Some("text 1")),
    ("\"x\"@en", Some("x in en")),
    ("\"x\"@en--ltr", Some("x in en, ltr")),
    ("\"a\"^^<urn:dt>", None),
    ("\"b\"^^<urn:dt>", None),
];

/// Literals that are the number 1.
pub const ONES: [&str; 4] = [
    LITERALS[0].0,
    LITERALS[1].0,
    LITERALS[2].0,
    "\"1\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>",
];
/// Literals that are the number 0.
pub const ZEROS: [&str; 4] = [
    "\"0\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>",
    "\"00\"^^<http://www.w3.org/2001/XMLSchema#integer>",
    "\"-0.0\"^^<http://www.w3.org/2001/XMLSchema#decimal>",
    "\"+0\"^^<http://www.w3.org/2001/XMLSchema#byte>",
];

/// Statements in the syntax of N-Triples.
#[derive(Clone, Default)]
pub struct Statements(pub BTreeSet<[String; 3]>);
impl Statements {
    pub fn add(&mut self, s: &str, p: &str, o: &str) {
        self.0.insert([s, p, o].map(Self::expand));
    }
    /// Names of known vocabularies, `urn:` IRIs, and other terms as they are.
    pub fn expand(name: &str) -> String {
        for (prefix, space) in [("rdf:", RDF), ("rdfs:", RDFS), ("owl:", OWL), ("xsd:", XSD)] {
            if let Some(local) = name.strip_prefix(prefix) {
                return format!("<{space}{local}>");
            }
        }
        if name.starts_with("urn:") {
            return format!("<{name}>");
        }
        name.to_owned()
    }
    pub fn text(&self) -> String {
        let mut text = String::new();
        for [s, p, o] in &self.0 {
            writeln!(text, "{s} {p} {o} .").unwrap();
        }
        text
    }
    pub fn facts(&self, names: &mut Names) -> BTreeSet<Triple> {
        let rows = self.0.iter();
        rows.map(|row| row.each_ref().map(|t| names.of(t)))
            .collect()
    }
}

/// The names that a random graph uses.
pub struct Generator {
    pub numbers: Numbers,
    /// How many names of each kind there are.
    pub names: u64,
}
impl Generator {
    pub fn resource(&mut self) -> String {
        let number = self.numbers.below(self.names);
        match self.numbers.below(4) {
            0 => format!("_:b{number}"),
            _ => format!("urn:x{number}"),
        }
    }
    pub fn object(&mut self) -> String {
        if self.numbers.below(5) == 0 {
            return LITERALS[self.numbers.below(LITERALS.len() as u64) as usize]
                .0
                .to_owned();
        }
        self.resource()
    }
    pub fn property(&mut self) -> String {
        format!("urn:p{}", self.numbers.below((self.names / 3).max(2)))
    }
    pub fn class(&mut self) -> String {
        format!("urn:c{}", self.numbers.below((self.names / 3).max(2)))
    }
    /// A class of which a member has at most one value of some kind, or is told from
    /// others by its values.
    pub fn at_most_one(&mut self, graph: &mut Statements) {
        let class = self.class();
        if self.numbers.below(2) == 0 {
            let length = 1 + self.numbers.below(2);
            let number = graph.0.len();
            let cell = |i: u64| match i {
                i if i == length => "rdf:nil".to_owned(),
                i => format!("urn:key{number}-{i}"),
            };
            graph.add(&class, "owl:hasKey", &cell(0));
            for i in 0..length {
                graph.add(&cell(i), "rdf:first", &self.property());
                graph.add(&cell(i), "rdf:rest", &cell(i + 1));
            }
            return;
        }
        let maximum = LITERALS[self.numbers.below(4) as usize].0;
        graph.add(&class, "owl:onProperty", &self.property());
        if self.numbers.below(2) == 0 {
            graph.add(&class, "owl:maxCardinality", maximum);
        } else {
            graph.add(&class, "owl:maxQualifiedCardinality", maximum);
            let of = match self.numbers.below(2) {
                0 => "owl:Thing".to_owned(),
                _ => self.class(),
            };
            graph.add(&class, "owl:onClass", &of);
        }
    }
    pub fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.numbers.below(from.len() as u64) as usize]
    }
}

pub fn program(rules: &RuleSelection, keep: impl Fn(RuleId) -> bool) -> Program {
    let rules = rules.rules().filter(|rule| keep(*rule));
    Program {
        rules: rules.map(|rule| rule.definition()).collect(),
    }
}
/// Every rule of a selection, with those for keys of one and two properties.
pub fn all_rules(rules: &RuleSelection) -> Program {
    let mut program = program(rules, |_| true);
    let lists = rules.list_rules().flat_map(|rule| {
        let lengths = (1..=2).filter_map(NonZeroUsize::new);
        lengths.flat_map(move |length| rule.rules(length).unwrap())
    });
    program.rules.extend(lists);
    let singles = rules.cardinality_rules().map(|rule| rule.definition());
    program.rules.extend(singles);
    program
}
/// The plain evaluation of a program.
pub fn naive<'a>(program: &'a Program, names: &mut Names) -> Naive<'a> {
    let ones = ONES.map(|literal| names.of(literal));
    let values = names.values();
    Naive::new(program, |iri| names.iri(iri))
        .with_ones(ones.into())
        .with_values(values)
}
pub fn close(program: &Program, names: &mut Names, facts: &BTreeSet<Triple>) -> BTreeSet<Triple> {
    naive(program, names).close(facts)
}

/// How stderr counts equalities that contradict something: one, or more.
pub const EQUALITIES: [&str; 2] = ["1 equality of", "equalities of"];
/// The rules of [`blocks`], and every fact for each term.
pub const EXPANDED: [&str; 4] = [
    "--rules",
    "rdfs-core,owl-relational,owl-equality",
    "--same-as",
    "expanded",
];
pub const OPTIONS: [&[&str]; 4] = [
    &["--workers", "1"],
    &["--workers", "5"],
    &["--workers", "16"],
    &["--max-memory", "1"],
];
pub fn command(input: &Path, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--no-metadata", "--output-format", "nt"])
        .args(options)
        .arg(input)
        .output()
        .unwrap()
}
/// The facts of the output, which has each once.
pub fn found(output: &[u8], names: &mut Names) -> BTreeSet<Triple> {
    let text = std::str::from_utf8(output).unwrap();
    let mut facts = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim_end_matches(" .");
        let (s, rest) = line.split_once(' ').unwrap();
        let (p, o) = rest.split_once(' ').unwrap();
        let fact = [s, p, o].map(|term| names.of(term));
        assert!(facts.insert(fact), "{line} is written twice");
    }
    facts
}

pub fn blocks() -> RuleSelection {
    let blocks = [
        RuleBlock::RdfsCore,
        RuleBlock::OwlRelational,
        RuleBlock::OwlEquality,
    ];
    blocks.into_iter().collect()
}
/// Data with equal resources, properties, classes and literals, and in some graphs
/// with other names for the terms that the rules read.
pub fn equalities(seed: u64) -> Statements {
    let mut numbers = Numbers(seed);
    let names = [4, 6, 10][numbers.below(3) as usize];
    let size = [8, 14, 24][numbers.below(3) as usize];
    let mut g = Generator { numbers, names };
    let renamed = g.numbers.below(3) == 0;
    let mut graph = Statements::default();
    while graph.0.len() < size {
        let (x, p, c) = (g.resource(), g.property(), g.class());
        match g.numbers.below(24) {
            20 | 21 => g.at_most_one(&mut graph),
            22 | 23 => graph.add(&x, "rdf:type", &c),
            0..3 => graph.add(&x, "owl:sameAs", &g.object()),
            3 => graph.add(&p, "owl:sameAs", &g.property()),
            4 => graph.add(&c, "owl:sameAs", &g.class()),
            5 | 6 => {
                let kinds = [
                    "owl:FunctionalProperty",
                    "owl:InverseFunctionalProperty",
                    "owl:TransitiveProperty",
                    "owl:SymmetricProperty",
                ];
                graph.add(&p, "rdf:type", g.pick(&kinds));
            }
            7 => graph.add(&c, "rdfs:subClassOf", &g.class()),
            8 => {
                let property = g.pick(&["rdfs:domain", "rdfs:range"]);
                graph.add(&p, property, &c);
            }
            9 => graph.add(&p, "owl:inverseOf", &g.property()),
            10 => graph.add(&p, "rdfs:subPropertyOf", "owl:sameAs"),
            11 => graph.add(&x, "rdf:type", &c),
            12 if renamed => {
                let same = g.pick(&[
                    "owl:FunctionalProperty",
                    "owl:InverseFunctionalProperty",
                    "owl:TransitiveProperty",
                    "owl:sameAs",
                    "owl:differentFrom",
                    "rdf:type",
                ]);
                let other = [x, p, c][g.numbers.below(3) as usize].clone();
                graph.add(&other, "owl:sameAs", same);
            }
            13 if g.numbers.below(4) == 0 => graph.add(&x, "owl:differentFrom", &g.resource()),
            _ => graph.add(&x, &p, &g.object()),
        }
    }
    graph
}
/// Terms that a closure makes equal although they are different.
pub fn contradicts(names: &mut Names, closure: &BTreeSet<Triple>) -> bool {
    let same_as = names.of(&Statements::expand("owl:sameAs"));
    let different = names.of(&Statements::expand("owl:differentFrom"));
    closure.iter().any(|[s, p, o]| {
        let values = [names.value(*s), names.value(*o)];
        let unlike = values.iter().all(Option::is_some) && values[0] != values[1];
        *p == same_as && (unlike || closure.contains(&[*s, different, *o]))
    })
}
/// A statement for each line, in some order.
pub fn shuffled(text: &str, seed: u64) -> String {
    let mut numbers = Numbers(seed);
    let mut lines: Vec<_> = text.lines().collect();
    for last in (1..lines.len()).rev() {
        lines.swap(last, numbers.below(last as u64 + 1) as usize);
    }
    lines.join("\n") + "\n"
}
/// The terms that each named one is equal to, by the only facts that say so.
pub fn classes(names: &mut Names, facts: &BTreeSet<Triple>) -> BTreeMap<u64, BTreeSet<u64>> {
    let same_as = names.of(&Statements::expand("owl:sameAs"));
    let mut classes = BTreeMap::<u64, BTreeSet<u64>>::new();
    for [s, p, o] in facts.iter().filter(|[s, _, o]| s != o) {
        if *p == same_as {
            let (name, member) = if names.text(*o).starts_with('"') {
                (s, o)
            } else {
                (o, s)
            };
            classes.entry(*name).or_default().insert(*member);
        }
    }
    classes
}
