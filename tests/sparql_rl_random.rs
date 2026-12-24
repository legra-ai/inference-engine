//! Random positive rules through the command, against an evaluation that tries every match.
#![cfg(feature = "cli")]
use std::collections::{BTreeMap, BTreeSet};

mod sparql_rl_command_support;
use sparql_rl_command_support::{PREFIXES, Scene};

/// A term of the data or of a rule.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Term {
    Name(String),
    Variable(String),
    Triple(Box<Triple>),
}
type Triple = [Term; 3];
type Facts = BTreeSet<Triple>;
type Bindings = BTreeMap<String, Term>;

impl Term {
    fn text(&self) -> String {
        match self {
            Self::Name(name) => format!(":{name}"),
            Self::Variable(name) => format!("?{name}"),
            Self::Triple(triple) => format!("<<( {} )>>", Self::texts(triple)),
        }
    }
    fn texts(triple: &Triple) -> String {
        triple.each_ref().map(Self::text).join(" ")
    }
    fn with(&self, change: &impl Fn(&Self) -> Self) -> Self {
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
struct Rule {
    head: Triple,
    body: Vec<Triple>,
}
impl Rule {
    fn text(&self) -> String {
        let body = self.body.iter().map(Term::texts);
        let body: Vec<_> = body.collect();
        format!(
            "RULE {{ {} }} WHERE {{ {} }}\n",
            Term::texts(&self.head),
            body.join(" . ")
        )
    }
    fn solutions(&self, facts: &Facts) -> Vec<Bindings> {
        let mut solutions = vec![Bindings::new()];
        for pattern in &self.body {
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
            solutions = next;
        }
        solutions
    }
    fn fixpoint(rules: &[Self], facts: &mut Facts) {
        loop {
            let before = facts.len();
            for rule in rules {
                for bindings in rule.solutions(facts) {
                    let value = |term: &Term| match term {
                        Term::Variable(name) => bindings[name].clone(),
                        term => term.clone(),
                    };
                    facts.insert(rule.head.each_ref().map(|term| term.with(&value)));
                }
            }
            if facts.len() == before {
                return;
            }
        }
    }
}

/// Repeatable random choices.
struct Choices(u64);
impl Choices {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % end
    }
    fn name(&mut self) -> Term {
        Term::Name(format!("n{}", self.below(6)))
    }
    fn property(&mut self) -> Term {
        Term::Name(["p", "q"][self.below(2) as usize].to_owned())
    }
    /// A triple with a triple term in it now and then. Each property has either names or
    /// triple terms as objects, so that no variable stands for a triple term.
    fn triple(&mut self, depth: u64, term: &mut impl FnMut(&mut Self) -> Term) -> Triple {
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
    fn rule(&mut self) -> Rule {
        // bounded: at most three patterns of a test.
        let mut used = BTreeSet::new();
        let mut body = Vec::new();
        for _ in 0..=self.below(2) {
            body.push(self.triple(0, &mut |choices| {
                if choices.below(12) == 0 {
                    return choices.name();
                }
                let name = ["a", "b", "c", "d"][choices.below(4) as usize];
                used.insert(name);
                Term::Variable(name.to_owned())
            }));
        }
        let used: Vec<_> = used.into_iter().collect();
        let mut term = || match used.len() as u64 {
            0 => self.name(),
            count => Term::Variable(used[self.below(count) as usize].to_owned()),
        };
        let (subject, object) = (term(), term());
        Rule {
            head: [subject, self.property(), object],
            body,
        }
    }
}

/// Reads the output, whose terms all have short names.
fn read(facts: &BTreeSet<String>) -> Facts {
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

#[test]
fn random_rules_match_a_naive_evaluation() {
    let mut choices = Choices(20_261_224);
    let mut productive = 0;
    for round in 0..40 {
        let data: Facts = (0..24)
            .map(|_| choices.triple(0, &mut Choices::name))
            .collect();
        let rules: Vec<_> = (0..=choices.below(4)).map(|_| choices.rule()).collect();
        let equal: Vec<_> = (0..choices.below(3))
            .map(|_| [choices.name(), choices.name()])
            .collect();
        let mut lines: Vec<_> = data.iter().map(|fact| Term::texts(fact) + " .\n").collect();
        for [a, b] in &equal {
            lines.push(format!("{} owl:sameAs {} .\n", a.text(), b.text()));
        }
        let scene = Scene::new(&[("d.ttl", &lines.concat())]);
        for place in (1..lines.len()).rev() {
            lines.swap(place, choices.below(place as u64 + 1) as usize);
        }
        scene.write("shuffled.ttl", &format!("{PREFIXES}{}", lines.concat()));
        let text: String = rules.iter().map(Rule::text).collect();
        scene.write("r.srl", &format!("{PREFIXES}{text}"));

        let mut expected = data.clone();
        Rule::fixpoint(&rules, &mut expected);
        productive += usize::from(expected.len() > data.len());
        let without = |facts: &BTreeSet<String>| {
            let facts = facts.iter().filter(|fact| !fact.contains("owl:sameAs"));
            read(&facts.cloned().collect())
        };
        let plain = scene.facts(&["--rules", "r.srl", "d.ttl"]);
        assert_eq!(without(&plain), expected, "round {round}: {text}");
        let small = ["--max-memory", "1", "--rules", "r.srl", "shuffled.ttl"];
        assert_eq!(scene.facts(&small), plain, "round {round}: {text}");

        // With equal names, the facts are those of the smallest name of each class.
        let names = (0..6).map(|name| Term::Name(format!("n{name}")));
        let mut smallest: BTreeMap<_, _> = names.map(|name| (name.clone(), name)).collect();
        for _ in 0..6 {
            for [a, b] in &equal {
                let least = smallest[a].clone().min(smallest[b].clone());
                smallest.insert(a.clone(), least.clone());
                smallest.insert(b.clone(), least);
            }
        }
        let in_classes = |triple: &Triple| {
            let name = |term: &Term| smallest.get(term).unwrap_or(term).clone();
            triple.each_ref().map(|term| term.with(&name))
        };
        let merged = |facts: &Facts| -> Facts { facts.iter().map(&in_classes).collect() };
        let mut expected = merged(&data);
        let own: Vec<_> = rules
            .iter()
            .map(|rule| Rule {
                head: in_classes(&rule.head),
                body: rule.body.iter().map(&in_classes).collect(),
            })
            .collect();
        Rule::fixpoint(&own, &mut expected);
        for input in ["d.ttl", "shuffled.ttl"] {
            let found = scene.facts(&["--rules", "owl-equality,r.srl", input]);
            assert_eq!(
                merged(&without(&found)),
                expected,
                "round {round}: {text}{equal:?}"
            );
        }
    }
    assert!(
        productive >= 25,
        "only {productive} rule sets derive something"
    );
}
