//! Datalog over triples in the plainest way: no order, no index but one, no memory of
//! what was read before. It shares nothing with the engine but the program.
use datalog_structural_model::{Atom, Literal, Program, Rule, Term};
use inference_engine::reasoning::{Evidence, Inference, RuleReference};
use std::collections::{BTreeMap, BTreeSet};

pub type Triple = [u64; 3];
type Values<'a> = BTreeMap<&'a str, u64>;

pub struct Naive<'a> {
    program: &'a Program,
    // bounded: the constants of one test program.
    constants: BTreeMap<String, u64>,
}
/// Facts, also by predicate.
#[derive(Default)]
struct Facts {
    all: BTreeSet<Triple>,
    by_predicate: BTreeMap<u64, Vec<Triple>>,
}
impl Facts {
    fn insert(&mut self, fact: Triple) -> bool {
        let new = self.all.insert(fact);
        if new {
            self.by_predicate.entry(fact[1]).or_default().push(fact);
        }
        new
    }
}
impl<'a> Naive<'a> {
    /// `iri` gives the term for the IRI of a constant.
    pub fn new(program: &'a Program, mut iri: impl FnMut(&str) -> u64) -> Self {
        let mut constants = BTreeMap::new();
        for rule in &program.rules {
            let body = rule.body.iter().filter_map(|literal| match literal {
                Literal::Positive(atom) => Some(atom),
                _ => None,
            });
            for term in rule
                .head
                .as_atom()
                .into_iter()
                .chain(body)
                .flat_map(|a| &a.terms)
            {
                if let Term::Constant(name) = term {
                    constants.insert(name.as_str().to_owned(), iri(name.as_str()));
                }
            }
        }
        Self { program, constants }
    }
    fn parts(rule: &Rule) -> (&Atom, Vec<&Atom>) {
        let head = rule.head.as_atom().expect("a head of one atom");
        let body = rule.body.iter().map(|literal| match literal {
            Literal::Positive(atom) => atom,
            _ => panic!("only positive premises"),
        });
        (head, body.collect())
    }
    fn value(&self, term: &Term, values: &Values) -> Option<u64> {
        match term {
            Term::Constant(name) => Some(self.constants[name.as_str()]),
            Term::Variable(name) => values.get(name.as_str()).copied(),
            _ => panic!("only constants and variables"),
        }
    }
    /// The premises of every match of a rule. An atom with one term holds for the terms
    /// that `is_zero` accepts, and is no premise.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn matches(
        &self,
        rule: &'a Rule,
        facts: &BTreeSet<Triple>,
        is_zero: impl Fn(u64) -> bool,
    ) -> Vec<Vec<Triple>> {
        let mut known = Facts::default();
        for fact in facts {
            known.insert(*fact);
        }
        let body: Vec<_> = rule
            .body
            .iter()
            .map(|literal| match literal {
                Literal::Positive(atom) => atom,
                _ => panic!("only positive premises"),
            })
            .collect();
        let (atoms, zeros): (Vec<_>, Vec<_>) =
            body.into_iter().partition(|atom| atom.terms.len() == 3);
        let mut all = vec![Values::new()];
        for atom in &atoms {
            all = self.extend(atom, &known, all);
        }
        all.retain(|values| {
            let mut zeros = zeros.iter().map(|atom| self.value(&atom.terms[0], values));
            zeros.all(|zero| is_zero(zero.expect("a safe rule")))
        });
        let premise = |atom: &Atom, values: &Values| {
            std::array::from_fn(|i| self.value(&atom.terms[i], values).expect("a safe rule"))
        };
        let premises = |values| atoms.iter().map(|atom| premise(atom, values)).collect();
        all.iter().map(premises).collect()
    }
    fn bind<'b>(&self, atom: &'b Atom, fact: &Triple, values: &Values<'b>) -> Option<Values<'b>> {
        let mut values = values.clone();
        for (term, found) in atom.terms.iter().zip(fact) {
            match (self.value(term, &values), term) {
                (Some(value), _) if value == *found => {}
                (None, Term::Variable(name)) => {
                    values.insert(name.as_str(), *found);
                }
                _ => return None,
            }
        }
        Some(values)
    }
    fn extend<'b>(&self, atom: &'b Atom, facts: &Facts, all: Vec<Values<'b>>) -> Vec<Values<'b>> {
        let mut next = Vec::new();
        for values in all {
            let mut visit = |fact| next.extend(self.bind(atom, fact, &values));
            match self.value(&atom.terms[1], &values) {
                Some(p) => facts
                    .by_predicate
                    .get(&p)
                    .into_iter()
                    .flatten()
                    .for_each(visit),
                None => facts.all.iter().for_each(&mut visit),
            }
        }
        next
    }
    fn head(&self, rule: &'a Rule, values: &Values) -> Triple {
        let terms = &Self::parts(rule).0.terms;
        std::array::from_fn(|i| self.value(&terms[i], values).expect("a safe rule"))
    }
    /// Every fact that follows from some facts, and these.
    pub fn close(&self, facts: &BTreeSet<Triple>) -> BTreeSet<Triple> {
        let mut known = Facts::default();
        for fact in facts {
            known.insert(*fact);
        }
        loop {
            let mut new = Vec::new();
            for rule in &self.program.rules {
                let mut all = vec![Values::new()];
                for atom in Self::parts(rule).1 {
                    all = self.extend(atom, &known, all);
                }
                new.extend(all.iter().map(|values| self.head(rule, values)));
            }
            if !new
                .into_iter()
                .fold(false, |any, fact| known.insert(fact) | any)
            {
                return known.all;
            }
        }
    }
    /// Check that the premises of each proof were known before, and that the rule that
    /// it names gives its conclusion from exactly these.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn check_proofs(&self, asserted: &BTreeSet<Triple>, proofs: &[Inference<u64>]) {
        let mut known = asserted.clone();
        for proof in proofs {
            let Evidence::Rule { rule, premises } = &proof.evidence else {
                panic!("{proof:?} is not from a rule");
            };
            let rule = match rule {
                RuleReference::Program(index) => self.program.rules[index.get()].clone(),
                RuleReference::Catalogue(id) => id.definition(),
                RuleReference::Contradiction(id) => panic!("{id:?} derives nothing"),
            };
            let body = Self::parts(&rule).1;
            assert_eq!(body.len(), premises.as_slice().len(), "{proof:?}");
            let mut values = Values::new();
            for (atom, fact) in body.into_iter().zip(premises) {
                assert!(known.contains(fact), "{proof:?}");
                values = self.bind(atom, fact, &values).expect("a premise matches");
            }
            let terms = &Self::parts(&rule).0.terms;
            let head = terms.iter().map(|term| self.value(term, &values).unwrap());
            assert!(head.eq(proof.triple), "{proof:?}");
            assert!(known.insert(proof.triple), "{proof:?} is not new");
        }
    }
}
