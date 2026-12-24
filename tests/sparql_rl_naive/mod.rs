//! Rules and facts of tests, with an evaluation that tries every match. It has nothing of the
//! engine.
use std::collections::{BTreeMap, BTreeSet};

/// A term of the data or of a rule.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Term {
    Name(String),
    Variable(String),
    Triple(Box<Triple>),
}
pub type Triple = [Term; 3];
pub type Facts = BTreeSet<Triple>;
type Bindings = BTreeMap<String, Term>;

impl Term {
    pub fn text(&self) -> String {
        match self {
            Self::Name(name) => format!(":{name}"),
            Self::Variable(name) => format!("?{name}"),
            Self::Triple(triple) => format!("<<( {} )>>", Self::texts(triple)),
        }
    }
    pub fn texts(triple: &Triple) -> String {
        triple.each_ref().map(Self::text).join(" ")
    }
    pub fn with(&self, change: &impl Fn(&Self) -> Self) -> Self {
        match self {
            Self::Triple(triple) => {
                Self::Triple(Box::new(triple.each_ref().map(|term| term.with(change))))
            }
            term => change(term),
        }
    }
    fn matches(&self, term: &Self, bindings: &mut Bindings) -> bool {
        match (self, term) {
            (Self::Variable(name), term) => {
                bindings.entry(name.clone()).or_insert_with(|| term.clone()) == term
            }
            (Self::Triple(pattern), Self::Triple(triple)) => {
                let mut parts = pattern.iter().zip(triple.iter());
                parts.all(|(pattern, term)| pattern.matches(term, bindings))
            }
            (pattern, term) => pattern == term,
        }
    }
}
/// A part of the body of a rule.
#[derive(Clone, Debug)]
pub enum Part {
    Match(Triple),
    /// Patterns that must have no match with the values so far.
    Not(Vec<Triple>),
}
impl Part {
    fn text(&self) -> String {
        match self {
            Self::Match(pattern) => Term::texts(pattern),
            Self::Not(patterns) => {
                let patterns: Vec<_> = patterns.iter().map(Term::texts).collect();
                format!("NOT {{ {} }}", patterns.join(" . "))
            }
        }
    }
    #[allow(dead_code, reason = "not every test program needs it")]
    pub fn map(&self, change: impl Fn(&Triple) -> Triple) -> Self {
        match self {
            Self::Match(pattern) => Self::Match(change(pattern)),
            Self::Not(patterns) => Self::Not(patterns.iter().map(change).collect()),
        }
    }
    /// The solutions that go on after this part. A `NOT` reads `denying`.
    fn extend(&self, solutions: Vec<Bindings>, facts: &Facts, denying: &Facts) -> Vec<Bindings> {
        match self {
            Self::Match(pattern) => {
                let mut next = Vec::new();
                for bindings in &solutions {
                    for fact in facts {
                        let mut bindings = bindings.clone();
                        let mut parts = pattern.iter().zip(fact);
                        if parts.all(|(pattern, term)| pattern.matches(term, &mut bindings)) {
                            next.push(bindings);
                        }
                    }
                }
                next
            }
            Self::Not(patterns) => {
                let is_absent = |bindings: &Bindings| {
                    let mut found = vec![bindings.clone()];
                    for pattern in patterns {
                        found = Self::Match(pattern.clone()).extend(found, denying, denying);
                    }
                    found.is_empty()
                };
                solutions.into_iter().filter(is_absent).collect()
            }
        }
    }
}
#[derive(Clone, Debug)]
pub struct Rule {
    pub head: Triple,
    pub body: Vec<Part>,
}
impl Rule {
    pub fn text(&self) -> String {
        let mut body = String::new();
        for part in &self.body {
            // A point ends a pattern, and none may stand after a NOT.
            let end = match part {
                Part::Match(_) => " . ",
                Part::Not(_) => " ",
            };
            body.push_str(&(part.text() + end));
        }
        format!("RULE {{ {} }} WHERE {{ {body}}}\n", Term::texts(&self.head))
    }
    #[allow(dead_code, reason = "not every test program needs it")]
    pub fn map(&self, change: impl Fn(&Triple) -> Triple) -> Self {
        Self {
            head: change(&self.head),
            body: self.body.iter().map(|part| part.map(&change)).collect(),
        }
    }
    fn conclusions(&self, facts: &Facts, denying: &Facts) -> Facts {
        let mut solutions = vec![Bindings::new()];
        for part in &self.body {
            solutions = part.extend(solutions, facts, denying);
        }
        let conclusions = solutions.iter().map(|bindings| {
            let value = |term: &Term| match term {
                Term::Variable(name) => bindings[name].clone(),
                term => term.clone(),
            };
            self.head.each_ref().map(|term| term.with(&value))
        });
        conclusions.collect()
    }
    /// Apply rules until nothing is new. Every `NOT` reads the facts of the moment, so its
    /// facts must be complete already.
    pub fn fixpoint(rules: &[Self], facts: &mut Facts) {
        loop {
            let before = facts.len();
            for rule in rules {
                let found = rule.conclusions(facts, facts);
                facts.extend(found);
            }
            if facts.len() == before {
                return;
            }
        }
    }
    /// The facts that follow if exactly the facts of `denying` make a `NOT` false. A result
    /// is right if it follows from itself in this way.
    #[allow(dead_code, reason = "not every test program needs it")]
    pub fn supported(rules: &[Self], mut facts: Facts, denying: &Facts) -> Facts {
        loop {
            let before = facts.len();
            for rule in rules {
                let found = rule.conclusions(&facts, denying);
                facts.extend(found);
            }
            if facts.len() == before {
                return facts;
            }
        }
    }
}

/// Repeatable random choices.
pub struct Choices(pub u64);
impl Choices {
    /// How many rounds to do. More of them take long, so somebody has to ask for that.
    pub fn rounds(usual: usize) -> usize {
        let wanted = std::env::var("SPARQL_RL_ROUNDS").ok();
        wanted.map_or(usual, |rounds| rounds.parse().unwrap())
    }
    pub fn below(&mut self, end: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % end
    }
    pub fn name(&mut self) -> Term {
        Term::Name(format!("n{}", self.below(6)))
    }
    fn property(&mut self) -> Term {
        Term::Name(["p", "q"][self.below(2) as usize].to_owned())
    }
    /// A triple with a triple term in it now and then. Each property has either names or
    /// triple terms as objects, so that no variable stands for a triple term.
    pub fn triple(&mut self, depth: u64, term: &mut impl FnMut(&mut Self) -> Term) -> Triple {
        let subject = term(self);
        if depth < 2 && self.below(3) == 0 {
            let property = Term::Name(["says", "nests"][depth as usize].to_owned());
            return [
                subject,
                property,
                Term::Triple(Box::new(self.triple(depth + 1, term))),
            ];
        }
        [subject, self.property(), term(self)]
    }
    /// Patterns over some variables. The ones of the pattern are added to `used`.
    fn pattern(&mut self, used: &mut BTreeSet<&'static str>) -> Triple {
        self.triple(0, &mut |choices| {
            if choices.below(12) == 0 {
                return choices.name();
            }
            let name = ["a", "b", "c", "d"][choices.below(4) as usize];
            used.insert(name);
            Term::Variable(name.to_owned())
        })
    }
    #[allow(dead_code, reason = "not every test program needs it")]
    pub fn rule(&mut self) -> Rule {
        // bounded: at most three patterns of a test.
        let mut used = BTreeSet::new();
        let mut body = Vec::new();
        for _ in 0..=self.below(2) {
            body.push(Part::Match(self.pattern(&mut used)));
        }
        let head = self.head(&used);
        Rule { head, body }
    }
    fn head(&mut self, used: &BTreeSet<&'static str>) -> Triple {
        let used: Vec<_> = used.iter().collect();
        let mut term = || match used.len() as u64 {
            0 => self.name(),
            count => Term::Variable((*used[self.below(count) as usize]).to_owned()),
        };
        let (subject, object) = (term(), term());
        [subject, self.property(), object]
    }
    /// The same pattern about a property of one of the layers before `end`. The first layer
    /// has the properties of the data, and each later one a property of its own.
    fn in_layers(&mut self, triple: Triple, end: u64) -> Triple {
        let layer = self.below(end);
        let [subject, property, object] = triple;
        let is_plain = matches!(&property, Term::Name(name) if name == "p" || name == "q");
        let property = match layer {
            layer if layer > 0 && is_plain => Self::of_layer(layer),
            _ => property,
        };
        [subject, property, object]
    }
    fn of_layer(layer: u64) -> Term {
        Term::Name(format!("layer{layer}"))
    }
    /// A rule for a layer from 1 on. Each `NOT` is about earlier layers, so that they can be
    /// evaluated one after the other.
    pub fn layered_rule(&mut self, layer: u64) -> Rule {
        // bounded: the four variables of a test.
        let mut used = BTreeSet::new();
        let mut body = Vec::new();
        let (positive, negative) = match self.below(8) {
            0 => (0, 1),
            _ => (1 + self.below(2), 1 + self.below(2)),
        };
        for _ in 0..positive {
            let pattern = self.pattern(&mut used);
            body.push(Part::Match(self.in_layers(pattern, layer + 1)));
        }
        for number in 0..negative {
            // A variable that only the NOT has needs a name of its own.
            let own = |term: &Term| match term {
                Term::Variable(name) if !used.contains(name.as_str()) => {
                    Term::Variable(format!("{name}{number}"))
                }
                term => term.clone(),
            };
            let patterns = (0..=self.below(2)).map(|_| {
                let pattern = self.pattern(&mut BTreeSet::new());
                self.in_layers(pattern, layer)
                    .each_ref()
                    .map(|term| term.with(&own))
            });
            body.push(Part::Not(patterns.collect()));
        }
        let [subject, _, object] = self.head(&used);
        Rule {
            head: [subject, Self::of_layer(layer), object],
            body,
        }
    }
}

/// Reads the output, whose terms all have short names.
pub fn read(facts: &BTreeSet<String>) -> Facts {
    fn term<'a>(words: &mut impl Iterator<Item = &'a str>) -> Term {
        match words.next().unwrap() {
            "(" => {
                let parts = std::array::from_fn(|_| term(words));
                assert_eq!(words.next(), Some(")"));
                Term::Triple(Box::new(parts))
            }
            word => Term::Name(word.trim_start_matches(':').to_owned()),
        }
    }
    let facts = facts.iter().map(|fact| {
        let mut words = fact.split_whitespace();
        std::array::from_fn(|_| term(&mut words))
    });
    facts.collect()
}
