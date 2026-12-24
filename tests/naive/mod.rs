//! Datalog over triples in the plainest way: no order, no index but one, no memory of
//! what was read before. It shares nothing with the engine but the program.
use datalog_structural_model::{Atom, Literal, Program, Rule, Term};
use inference_engine::reasoning::{Evidence, Inference, RuleReference};
use rdf_reasoning::OwlListRuleId;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

pub type Triple = [u64; 3];
type Values<'a> = BTreeMap<&'a str, u64>;

pub struct Naive<'a> {
    program: &'a Program,
    // bounded: the constants of one test program.
    constants: BTreeMap<String, u64>,
    /// The terms for which a premise of one term holds: those with the value 1.
    // bounded: the terms of one test graph.
    ones: BTreeSet<u64>,
    /// A number for the value of each literal that has one.
    // bounded: the literals that tests use.
    values: BTreeMap<u64, usize>,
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
        Self {
            program,
            constants,
            ones: BTreeSet::new(),
            values: BTreeMap::new(),
        }
    }
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn with_ones(self, ones: BTreeSet<u64>) -> Self {
        Self { ones, ..self }
    }
    /// Literals with the same number are equal, by the clause `dt-eq`.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn with_values(self, values: BTreeMap<u64, usize>) -> Self {
        Self { values, ..self }
    }
    /// What `dt-eq` says about the literals of some facts: a given fact for each two of
    /// them with one value.
    pub fn equal_values(&self, facts: &BTreeSet<Triple>) -> Vec<Triple> {
        let Some(same_as) = self.constants.get("http://www.w3.org/2002/07/owl#sameAs") else {
            return Vec::new();
        };
        let literals: BTreeSet<_> = facts.iter().map(|[_, _, o]| *o).collect();
        let valued = literals.iter().filter(|o| self.values.contains_key(o));
        let pairs = valued
            .clone()
            .flat_map(|a| valued.clone().map(move |b| [*a, *b]));
        pairs
            .filter(|[a, b]| a != b && self.values[a] == self.values[b])
            .map(|[a, b]| [a, *same_as, b])
            .collect()
    }
    /// The premises that are facts, and the others.
    fn split(rule: &Rule) -> (Vec<&Atom>, Vec<&Atom>) {
        let body = Self::parts(rule).1;
        body.into_iter().partition(|atom| atom.terms.len() == 3)
    }
    fn holds(&self, ones: &[&Atom], values: &Values) -> bool {
        let mut terms = ones.iter().map(|atom| self.value(&atom.terms[0], values));
        terms.all(|term| self.ones.contains(&term.expect("a safe rule")))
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
    /// Leave out what no later atom asks for. A key of equal members has an astronomical
    /// number of matches, which say the same.
    fn forget<'b, 'c>(
        all: Vec<Values<'b>>,
        later: impl Iterator<Item = &'c Atom>,
    ) -> Vec<Values<'b>> {
        let terms = later.flat_map(|atom| &atom.terms);
        let needed: BTreeSet<_> = terms
            .filter_map(|term| match term {
                Term::Variable(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let keep = |mut values: Values<'b>| {
            values.retain(|name, _| needed.contains(name));
            values
        };
        let distinct: BTreeSet<_> = all.into_iter().map(keep).collect();
        distinct.into_iter().collect()
    }
    fn head(&self, rule: &'a Rule, values: &Values) -> Triple {
        let terms = &Self::parts(rule).0.terms;
        std::array::from_fn(|i| self.value(&terms[i], values).expect("a safe rule"))
    }
    /// Every fact that follows from some facts, and these.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn close(&self, facts: &BTreeSet<Triple>) -> BTreeSet<Triple> {
        self.close_within(facts, usize::MAX)
            .expect("no closure is larger")
    }
    /// The same, or `None` once there are more facts than this.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn close_within(&self, facts: &BTreeSet<Triple>, limit: usize) -> Option<BTreeSet<Triple>> {
        let mut known = Facts::default();
        for fact in facts.iter().copied().chain(self.equal_values(facts)) {
            known.insert(fact);
        }
        loop {
            if known.all.len() > limit {
                return None;
            }
            let mut new = Vec::new();
            for rule in &self.program.rules {
                let mut all = vec![Values::new()];
                let (atoms, ones) = Self::split(rule);
                for (i, atom) in atoms.iter().enumerate() {
                    all = self.extend(atom, &known, all);
                    let later = atoms[i + 1..].iter().chain(&ones).copied();
                    all = Self::forget(all, later.chain([Self::parts(rule).0]));
                }
                all.retain(|values| self.holds(&ones, values));
                new.extend(all.iter().map(|values| self.head(rule, values)));
            }
            if !new
                .into_iter()
                .fold(false, |any, fact| known.insert(fact) | any)
            {
                return Some(known.all);
            }
        }
    }
    /// A rule about a list has the fact that names the list as its first premise, and the
    /// list itself is among the known facts.
    fn check_list_proof(&self, id: OwlListRuleId, proof: &Inference<u64>, known: &Facts) {
        let Evidence::Rule { premises, .. } = &proof.evidence else {
            unreachable!("the caller looked");
        };
        let lengths = (1..=8).filter_map(NonZeroUsize::new);
        let derives = lengths
            .flat_map(|n| id.rules(n).unwrap())
            .any(|rule| self.proves(&rule, premises.as_slice(), known, &proof.triple));
        assert!(derives, "{proof:?}");
    }
    /// Whether a rule about a list concludes a fact from these premises and some list.
    fn proves(&self, rule: &Rule, premises: &[Triple], known: &Facts, fact: &Triple) -> bool {
        let (head, body) = Self::parts(rule);
        let cell = |atom: &&Atom| match &atom.terms[1] {
            Term::Constant(name) => ["first", "rest"].iter().any(|end| {
                let name = name.as_str().strip_suffix(end);
                name.is_some_and(|name| name.ends_with("22-rdf-syntax-ns#"))
            }),
            _ => false,
        };
        let (cells, others): (Vec<_>, Vec<_>) = body.into_iter().partition(cell);
        if others.len() != premises.len() {
            return false;
        }
        let mut values = Values::new();
        for (atom, fact) in others.into_iter().zip(premises) {
            assert!(known.all.contains(fact), "{fact:?} is not known");
            let Some(bound) = self.bind(atom, fact, &values) else {
                return false;
            };
            values = bound;
        }
        let mut all = vec![values];
        for cell in cells {
            all = self.extend(cell, known, all);
        }
        all.iter().any(|values| {
            let mut terms = head.terms.iter().zip(fact);
            terms.all(|(term, known)| self.value(term, values) == Some(*known))
        })
    }
    /// How many proofs are from rules about lists.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn list_proofs(&self, proofs: &[Inference<u64>]) -> usize {
        let of_list = |proof: &&Inference<u64>| {
            matches!(
                proof.evidence,
                Evidence::Rule {
                    rule: RuleReference::List(_),
                    ..
                }
            )
        };
        proofs.iter().filter(of_list).count()
    }
    /// Check that the premises of each proof were known before, and that the rule that
    /// it names gives its conclusion from exactly these.
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn check_proofs(&self, asserted: &BTreeSet<Triple>, proofs: &[Inference<u64>]) {
        let mut known = Facts::default();
        for fact in asserted {
            known.insert(*fact);
        }
        for proof in proofs {
            if let Evidence::EqualValues { rule, literals } = &proof.evidence {
                assert_eq!(rule.name(), "dt-eq");
                assert_eq!(*literals, [proof.triple[0], proof.triple[2]]);
                assert!(self.equal_values(asserted).contains(&proof.triple));
                assert!(known.insert(proof.triple), "{proof:?} is not new");
                continue;
            }
            let Evidence::Rule { rule, premises } = &proof.evidence else {
                panic!("{proof:?} is not from a rule");
            };
            let rule = match rule {
                RuleReference::Program(index) => self.program.rules[index.get()].clone(),
                RuleReference::Catalogue(id) => id.definition(),
                RuleReference::List(id) => {
                    self.check_list_proof(*id, proof, &known);
                    assert!(known.insert(proof.triple), "{proof:?} is not new");
                    continue;
                }
                RuleReference::Cardinality(id) => id.definition(),
                RuleReference::Contradiction(id) => panic!("{id:?} derives nothing"),
                RuleReference::Data => panic!("no program here has data"),
            };
            let (body, ones) = Self::split(&rule);
            assert_eq!(body.len(), premises.as_slice().len(), "{proof:?}");
            let mut values = Values::new();
            for (atom, fact) in body.into_iter().zip(premises) {
                assert!(known.all.contains(fact), "{proof:?}");
                values = self.bind(atom, fact, &values).expect("a premise matches");
            }
            assert!(self.holds(&ones, &values), "{proof:?}");
            let terms = &Self::parts(&rule).0.terms;
            let head = terms.iter().map(|term| self.value(term, &values).unwrap());
            assert!(head.eq(proof.triple), "{proof:?}");
            assert!(known.insert(proof.triple), "{proof:?} is not new");
        }
    }
}
