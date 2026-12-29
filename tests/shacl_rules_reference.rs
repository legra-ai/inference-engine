//! Rules of SHACL have the results that a literal reading of the standard gives.
//!
//! The other side does exactly what the draft says, with another SPARQL engine: it runs every
//! query for every focus node in each iteration, and knows no order in which that is not needed.
#![cfg(feature = "cli")]
#[path = "shacl_rules_reference/cases.rs"]
mod cases;
#[path = "shacl_rules_reference/conforming.rs"]
mod conforming;
mod engine_support;
use cases::{BASE, BELOW, Case, Extra, Rule, Shape, TYPE, Target, alike, line};
use engine_support::{Batches, Choice, Reader};
use inference_engine::engine::{Collected, Engine, FindingKind, RuleSet, RunEnd};
use oxigraph::{
    model::{GraphName, NamedNode, Quad as OxQuad, Term as OxTerm, Triple, Variable},
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use std::collections::{BTreeMap, BTreeSet};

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
            let query = SparqlEvaluator::new().parse_query(&for_reference(&rule.query));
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
/// The same query, with other words for two steps that say the same by the standard.
fn for_reference(query: &str) -> String {
    let set = "{ SELECT DISTINCT ?v ?other { ?v !(a|<urn:p>) ?other } } ?other ";
    let query = query.replace(cases::paths::OTHER, set);
    ["$this", "?x"].iter().fold(query, |query, this| {
        let both = format!("{{ {this} <urn:p> ?v }} UNION {{ {this} <urn:q> ?v }}");
        query.replace(&cases::paths::either(this), &both)
    })
}

fn engine(sets: &[&str]) -> Engine {
    Engine::new().rule_sets(sets.iter().map(|name| name.parse::<RuleSet>().unwrap()))
}
async fn compare(sets: &[&str], extra: Extra, count: u64) {
    let (mut inferred, mut useful, mut endless) = (0, 0, 0);
    for number in 0..count {
        let case = Case::new(number, extra);
        let (data, rules) = (case.text(), &case.rules);
        let run = engine(sets).shapes(case.shapes());
        let entailment = (!sets.is_empty()).then(|| engine(sets));
        let reference = Reference::new(&data, case.classes, entailment);
        if !reference.run(rules).await {
            endless += 1;
            continue;
        }
        let quads = Reader::new().quads(&data);
        let mut results = Collected::default();
        let end = run.run(Batches::new(&quads, 100), &mut results).await;
        let end = end.unwrap_or_else(|error| panic!("{number}: {error}\n{data}{rules:#?}"));
        assert!(matches!(end, RunEnd::Complete(_)));
        let mut findings = results.findings.iter();
        let refused = findings.find(|finding| finding.kind == FindingKind::UnusedRules);
        assert!(refused.is_none(), "{number}: {refused:#?}");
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
        let expected = alike(expected.filter(|fact| !case.data.contains(fact.trim_end())));
        inferred += ours.len();
        useful += u64::from(!ours.is_empty() && rules.iter().any(Rule::has_order));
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
            "case {number}, too many:\n{}missing:\n{}for:\n{data}{rules:#?}",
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
    compare(&[], Extra::Paths, 800).await;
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
#[tokio::test]
async fn filters_hold_wherever_they_are_tested() {
    compare(&[], Extra::Filters, 4000).await;
}
#[tokio::test]
async fn queries_that_become_no_rules_run_before_each_step() {
    compare(&[], Extra::Solutions, 1500).await;
}
#[tokio::test]
async fn parts_of_queries_read_what_is_stated() {
    compare(&[], Extra::Base, 1500).await;
}
#[tokio::test]
async fn what_is_entailed_is_not_stated() {
    compare(&["rdfs-core"], Extra::Base, 400).await;
}
#[tokio::test]
async fn queries_see_what_is_entailed() {
    compare(&["rdfs-core"], Extra::Solutions, 400).await;
}
