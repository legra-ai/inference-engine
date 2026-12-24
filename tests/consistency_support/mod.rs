//! Random graphs with facts that contradict each other, and what plain joins find in them.
#![allow(dead_code, reason = "each test uses some of this")]
use super::{
    naive::{Naive, Triple},
    owl_support::Numbers,
    same_as_support::{Generator, Names, Statements, ZEROS, all_rules, close, contradicts},
};
use rdf_reasoning::OwlContradictionRuleId as Rule;
use std::collections::{BTreeMap, BTreeSet};

pub const SHACL: &str = "http://www.w3.org/ns/shacl#";
pub const ISSUE: &str = "<https://ekgf.org/ontology/data-quality#";
pub const RULES: &str = "rdfs-core,owl-relational,owl-equality,owl-consistency";

/// What a report says about one contradiction: the constraint, the statement and what it
/// contradicts.
pub type Finding = (String, Triple, Option<u64>);

/// The inconsistencies of a report.
pub fn findings(report: &str, names: &mut Names) -> BTreeSet<Finding> {
    let mut results = BTreeMap::<&str, BTreeMap<&str, &str>>::new();
    for line in report.lines() {
        let line = line.trim_end_matches(" .");
        let (s, rest) = line.split_once(' ').unwrap();
        let (p, o) = rest.split_once(' ').unwrap();
        if let Some(name) = p.trim_matches(['<', '>']).strip_prefix(SHACL) {
            results.entry(s).or_default().insert(name, o);
        }
    }
    let mut all = BTreeSet::new();
    for result in results.values() {
        let Some(constraint) = result.get("sourceConstraintComponent") else {
            continue;
        };
        let constraint = constraint.strip_prefix(ISSUE).unwrap();
        // What the rules do not use is no inconsistency.
        if constraint == "StatementWithoutEffect>" {
            assert_eq!(result["resultSeverity"], format!("<{SHACL}Info>"));
            continue;
        }
        let statement = ["focusNode", "resultPath", "value"].map(|name| names.of(result[name]));
        let contradicted = result.get("sourceConstraint").map(|term| names.of(term));
        let finding = (
            constraint.trim_end_matches('>').to_owned(),
            statement,
            contradicted,
        );
        assert!(all.insert(finding), "a contradiction is reported twice");
    }
    all
}
/// What the premises of a rule are reported as.
pub fn finding(rule: Rule, premises: &[Triple]) -> Finding {
    let (constraint, statement, contradicted) = match rule {
        Rule::EqDiff1 => ("SameAndDifferent", 0, None),
        Rule::PrpIrp => ("IrreflexivePropertyWithSelf", 1, None),
        Rule::PrpAsyp => ("AsymmetricPropertyBothWays", 1, None),
        Rule::PrpPdw => ("DisjointPropertiesSharePair", 1, Some(premises[0][2])),
        Rule::CaxDw => ("MemberOfDisjointClasses", 1, Some(premises[0][2])),
        Rule::ClsCom => ("MemberOfClassAndComplement", 1, Some(premises[0][2])),
        Rule::ClsNothing2 => ("MemberOfNothing", 0, None),
        Rule::PrpNpa1 | Rule::PrpNpa2 => ("DeniedStatementHolds", 3, Some(premises[0][0])),
        Rule::ClsMaxc1 | Rule::ClsMaxqc1 | Rule::ClsMaxqc2 => {
            ("ValueWhereNoneAllowed", 3, Some(premises[0][0]))
        }
    };
    (constraint.to_owned(), premises[statement], contradicted)
}
/// One of the equal ways to say the same: with one name for each class of equal terms,
/// and one of the two directions of a symmetric rule.
pub fn canonical((kind, statement, other): Finding, names: &BTreeMap<u64, u64>) -> Finding {
    let name = |term: u64| names.get(&term).copied().unwrap_or(term);
    let ([s, p, o], other) = (statement.map(name), other.map(name));
    match (kind.as_str(), other) {
        ("AsymmetricPropertyBothWays", _) => (kind, [s, p, o].min([o, p, s]), None),
        ("DisjointPropertiesSharePair", Some(q)) => (kind, [s, p.min(q), o], Some(p.max(q))),
        ("MemberOfDisjointClasses" | "MemberOfClassAndComplement", Some(d)) => {
            (kind, [s, p, o.min(d)], Some(o.max(d)))
        }
        _ => (kind, [s, p, o], other),
    }
}
/// The least member of the class of each term. An output has the fact that a name equals a
/// literal in one direction only, as RDF has no literals as subjects. It never says that two
/// literals have one value.
pub fn least_names(names: &mut Names, closure: &BTreeSet<Triple>) -> BTreeMap<u64, u64> {
    let same_as = names.of(&Statements::expand("owl:sameAs"));
    let stated = closure.iter().filter(|[_, p, _]| *p == same_as).copied();
    let mut equal: Vec<_> = stated.collect();
    let mut values = BTreeMap::new();
    let numbers = names.values();
    for [_, _, o] in closure {
        if let Some(number) = numbers.get(o) {
            equal.push([*values.entry(number).or_insert(*o), same_as, *o]);
        }
    }
    let mut least = BTreeMap::new();
    loop {
        let mut changed = false;
        for [s, _, o] in &equal {
            let known = [s, o].map(|term| least.get(term).copied().unwrap_or(*term));
            let name = known[0].min(known[1]);
            for term in [s, o] {
                changed |= least.insert(*term, name) != Some(name);
            }
        }
        if !changed {
            return least;
        }
    }
}

/// A number that is not 0, and literals that are not a number of things.
const OTHERS: [&str; 5] = [
    "\"1\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>",
    "\"0\"^^<http://www.w3.org/2001/XMLSchema#double>",
    "\"0\"",
    "\"zero\"^^<http://www.w3.org/2001/XMLSchema#integer>",
    "\"0\"^^<urn:dt>",
];

/// Every construct that the rules read, over few names. In some graphs terms are equal,
/// also those that the rules name.
pub fn contradictions(seed: u64) -> Statements {
    let mut numbers = Numbers(seed);
    let equal = numbers.below(2) == 0;
    let size = 20 + numbers.below(30) as usize;
    let mut g = Generator { numbers, names: 9 };
    let mut graph = Statements::default();
    for _ in 0..size {
        let (x, p, c) = (g.resource(), g.property(), g.class());
        match g.numbers.below(22) {
            0 => {
                let kinds = ["owl:IrreflexiveProperty", "owl:AsymmetricProperty"];
                graph.add(&p, "rdf:type", g.pick(&kinds));
            }
            1 => graph.add(&p, "owl:propertyDisjointWith", &g.property()),
            2 => graph.add(&c, "owl:disjointWith", &g.class()),
            3 => graph.add(&c, "owl:complementOf", &g.class()),
            4 => graph.add(&c, "rdfs:subClassOf", g.pick(&["owl:Nothing", "urn:c0"])),
            5 | 6 => {
                graph.add(&x, "owl:sourceIndividual", &g.resource());
                graph.add(&x, "owl:assertionProperty", &p);
                let target = g.pick(&["owl:targetIndividual", "owl:targetValue"]);
                graph.add(&x, target, &g.object());
            }
            7 | 8 => {
                let restriction = g.class();
                graph.add(&restriction, "owl:onProperty", &p);
                let most = g.pick(&["owl:maxCardinality", "owl:maxQualifiedCardinality"]);
                let zero = g.numbers.below(3) > 0;
                let number = if zero {
                    g.pick(&ZEROS)
                } else {
                    g.pick(&OTHERS)
                };
                graph.add(&restriction, most, number);
                let class = [&*c, "owl:Thing"][g.numbers.below(2) as usize];
                graph.add(&restriction, "owl:onClass", class);
            }
            9 => graph.add(&c, "rdfs:subClassOf", &g.class()),
            10 => graph.add(&p, "rdfs:subPropertyOf", &g.property()),
            11 => graph.add(&p, "rdf:type", "owl:SymmetricProperty"),
            12 if equal => graph.add(&x, "owl:sameAs", &g.resource()),
            13 if equal => {
                let name = g.pick(&["owl:Nothing", "owl:disjointWith", "owl:complementOf"]);
                graph.add("urn:other", "owl:sameAs", name);
                graph.add(&c, "urn:other", &g.class());
                graph.add(&x, "rdf:type", "urn:other");
            }
            14 if equal => graph.add(&c, "owl:sameAs", &g.class()),
            15..19 => graph.add(&x, "rdf:type", &c),
            _ => graph.add(&x, &p, &g.object()),
        }
    }
    graph
}
/// The findings that the closure of the flat rules has, by plain joins. `None` if equal
/// terms contradict each other.
pub fn expected(graph: &Statements, names: &mut Names) -> Option<BTreeSet<Finding>> {
    let blocks = RULES.split(',').map(|name| name.parse().unwrap());
    let mut rules = all_rules(&blocks.collect());
    let facts = graph.facts(names);
    let closure = close(&rules, names, &facts);
    if contradicts(names, &closure) {
        return None;
    }
    let least = least_names(names, &closure);
    let checks: Vec<_> = Rule::ALL
        .iter()
        .map(|rule| (*rule, rule.definition()))
        .collect();
    rules.rules = checks.iter().map(|(_, rule)| rule.clone()).collect();
    let zeros = ZEROS.map(|literal| names.of(literal));
    let naive = Naive::new(&rules, |iri| names.iri(iri));
    let mut findings = BTreeSet::new();
    for (rule, definition) in &checks {
        for premises in naive.matches(definition, &closure, |term| zeros.contains(&term)) {
            findings.insert(canonical(finding(*rule, &premises), &least));
        }
    }
    // Nothing in the closure is stated to be different from itself.
    findings.retain(|(kind, ..)| kind != "SameAndDifferent");
    Some(findings)
}
