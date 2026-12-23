//! Random graphs with lists whose members exclude each other, and what is found in them by
//! looking at every member.
use super::{
    consistency_support::Finding,
    naive::{Naive, Triple},
    owl_support,
    same_as_support::{Generator, Names, Statements},
};
use datalog_structural_model::Program;
use inference_engine::reasoning::OwlPairRule;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

/// Something with a list, as it was made.
pub struct List {
    kind: &'static str,
    members: Vec<String>,
}
pub struct Data {
    pub graph: Statements,
    pub lists: Vec<List>,
}
const KINDS: [(&str, &str); 4] = [
    ("owl:AllDifferent", "owl:members"),
    ("owl:AllDifferent", "owl:distinctMembers"),
    ("owl:AllDisjointProperties", "owl:members"),
    ("owl:AllDisjointClasses", "owl:members"),
];
impl Data {
    pub fn list(&mut self, kind: usize, members: Vec<String>) {
        let (kind, property) = KINDS[kind];
        let number = self.lists.len();
        let cell = |place: usize| match place {
            _ if place == members.len() => "rdf:nil".to_owned(),
            _ => format!("urn:l{number}-{place}"),
        };
        for (place, member) in members.iter().enumerate() {
            self.graph.add(&cell(place), "rdf:first", member);
            self.graph.add(&cell(place), "rdf:rest", &cell(place + 1));
        }
        let node = format!("urn:n{number}");
        self.graph.add(&node, "rdf:type", kind);
        self.graph.add(&node, property, &cell(0));
        self.lists.push(List { kind, members });
    }
    /// Few names with types, statements and lists. Some terms are equal if `equal` is set.
    pub fn random(seed: u64, equal: bool) -> Self {
        let numbers = owl_support::Numbers(seed);
        let mut g = Generator { numbers, names: 9 };
        let mut data = Self {
            graph: Statements::default(),
            lists: Vec::new(),
        };
        for _ in 0..12 + g.numbers.below(30) {
            let (x, p, c) = (g.resource(), g.property(), g.class());
            match g.numbers.below(12) {
                0 => data.graph.add(&c, "rdfs:subClassOf", &g.class()),
                1 => data.graph.add(&p, "rdfs:subPropertyOf", &g.property()),
                2 => data.graph.add(&p, "rdfs:domain", &c),
                3 if equal => data.graph.add(&x, "owl:sameAs", &g.resource()),
                4 if equal => data.graph.add(&c, "owl:sameAs", &g.class()),
                5 if equal => data.graph.add(&p, "owl:sameAs", &g.property()),
                3..6 => data.graph.add(&x, "owl:sameAs", &g.resource()),
                6..9 => data.graph.add(&x, "rdf:type", &c),
                _ => data.graph.add(&x, &p, &g.object()),
            }
        }
        for _ in 0..1 + g.numbers.below(4) {
            // Different terms contradict equal ones, and then there is less to compare.
            let kind = if equal {
                2 + g.numbers.below(2) as usize
            } else {
                g.numbers.below(4) as usize
            };
            let members = (0..g.numbers.below(5)).map(|_| match kind {
                2 => g.property(),
                3 => g.class(),
                _ => g.resource(),
            });
            let members = members.collect();
            data.list(kind, members);
        }
        data
    }
    /// What the members of each list have in common in a closure, by looking at every
    /// member. A term of several members counts for each of them but the last.
    pub fn expected(&self, names: &mut Names, closure: &BTreeSet<Triple>) -> BTreeSet<Finding> {
        let mut name = |text: &str| names.of(&Statements::expand(text));
        let [rdf_type, same_as] = ["rdf:type", "owl:sameAs"].map(&mut name);
        let mut all = BTreeSet::new();
        for list in &self.lists {
            let members: Vec<_> = list.members.iter().map(|member| name(member)).collect();
            let mut places = BTreeMap::<[u64; 2], Vec<u64>>::new();
            for member in &members {
                for [s, p, o] in closure {
                    let about = match list.kind {
                        "owl:AllDisjointClasses" if [p, o] == [&rdf_type, member] => [*s, 0],
                        "owl:AllDisjointProperties" if p == member => [*s, *o],
                        _ => continue,
                    };
                    places.entry(about).or_default().push(*member);
                }
            }
            for ([s, o], members) in places {
                for pair in members.windows(2) {
                    all.insert(if list.kind == "owl:AllDisjointClasses" {
                        let kind = "MemberOfDisjointClasses".to_owned();
                        (kind, [s, rdf_type, pair[0]], Some(pair[1]))
                    } else {
                        let kind = "DisjointPropertiesSharePair".to_owned();
                        (kind, [s, pair[0], o], Some(pair[1]))
                    });
                }
            }
            if list.kind == "owl:AllDifferent" {
                for (place, first) in members.iter().enumerate() {
                    for second in &members[place + 1..] {
                        let fact = [*first, same_as, *second];
                        if closure.contains(&fact) {
                            all.insert(("SameAndDifferent".to_owned(), fact, None));
                        }
                    }
                }
            }
        }
        all
    }
    /// What the rules of the recommendation match, for every pair.
    pub fn pairs(&self, names: &mut Names, closure: &BTreeSet<Triple>) -> BTreeSet<Finding> {
        let rules = OwlPairRule::ALL.into_iter().flat_map(|rule| {
            let lengths = (2..=4).filter_map(NonZeroUsize::new);
            lengths.flat_map(move |length| {
                rule.clause().rules(length).unwrap().map(move |r| (rule, r))
            })
        });
        let rules: Vec<_> = rules.collect();
        let program = Program {
            rules: rules.iter().map(|(_, rule)| rule.clone()).collect(),
        };
        let naive = Naive::new(&program, |iri| names.iri(iri));
        let mut all = BTreeSet::new();
        for (rule, definition) in &rules {
            for premises in naive.matches(definition, closure, |_| false) {
                let [first, second] = premises.last_chunk().unwrap();
                all.insert(match rule {
                    OwlPairRule::PrpAdp => (
                        "DisjointPropertiesSharePair".to_owned(),
                        *first,
                        Some(second[1]),
                    ),
                    OwlPairRule::CaxAdc => (
                        "MemberOfDisjointClasses".to_owned(),
                        *first,
                        Some(second[2]),
                    ),
                    _ => ("SameAndDifferent".to_owned(), *second, None),
                });
            }
        }
        all
    }
}
