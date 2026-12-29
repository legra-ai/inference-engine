//! What the drafts decide for rules whose queries the store evaluates.
use super::inferred;
use crate::shacl::tests::graph;

const DECLARED: &str = ": a sh:ShapesGraph ;
    sh:declare [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] .\n";

/// Statements in short, such as `a p b . a q 1`, where `sub` and `same` are terms of RDFS and OWL.
fn statements(short: &str) -> String {
    let term = |term: &str| match term {
        "a:" => "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>".to_owned(),
        "sub:" => "<http://www.w3.org/2000/01/rdf-schema#subClassOf>".to_owned(),
        "same:" => "<http://www.w3.org/2002/07/owl#sameAs>".to_owned(),
        "shape:" => "<http://www.w3.org/ns/shacl#shape>".to_owned(),
        "_:" => term.to_owned(),
        number if number.parse::<u64>().is_ok() => {
            format!("\"{number}\"^^<http://www.w3.org/2001/XMLSchema#integer>")
        }
        name => format!("<http://example.org/{name}>"),
    };
    let lines = short.split(" . ").map(|line| {
        let terms: Vec<_> = line.split_whitespace().map(term).collect();
        format!("{} .\n", terms.join(" "))
    });
    lines.collect()
}
/// A rule of a shape, or of none.
struct Asked<'a> {
    shape: Option<&'a str>,
    query: &'a str,
    /// Other statements about the rule, and other rules.
    more: &'a str,
    sets: &'a [&'a str],
}
impl<'a> Asked<'a> {
    const fn of(shape: &'a str, query: &'a str) -> Self {
        Self {
            shape: Some(shape),
            query,
            more: "",
            sets: &[],
        }
    }
    const fn global(query: &'a str) -> Self {
        Self {
            shape: None,
            ..Self::of("", query)
        }
    }
    const fn with(self, more: &'a str) -> Self {
        Self { more, ..self }
    }
    #[track_caller]
    fn check(&self, data: &str, expected: &str) {
        let Self { query, more, .. } = self;
        let shape = self.shape.map(|shape| format!(":S {shape} ; sh:rule :R ."));
        let shape = shape.unwrap_or_default();
        let text = format!(
            "{DECLARED}{shape} :R a sh:SPARQLRule ; sh:construct \"\"\"CONSTRUCT {query}\"\"\" {more} ."
        );
        let runtime = tokio::runtime::Runtime::new().unwrap();
        for memory in [None, Some(1 << 20)] {
            let data = statements(data);
            let run = inferred(&data, graph(&text), self.sets, memory);
            let found = runtime.block_on(run);
            let mut expected: Vec<_> = match expected {
                "" => Vec::new(),
                expected => statements(expected)
                    .lines()
                    .map(|line| format!("{line}\n"))
                    .collect(),
            };
            expected.sort_unstable();
            assert_eq!(found, Some(expected), "{query} {memory:?}");
        }
    }
}

const SUBJECTS: &str = "sh:targetSubjectsOf :p";

#[test]
fn a_query_runs_for_each_focus_node() {
    let first = "{ $this :first ?y } { $this :p ?y } ORDER BY ?y LIMIT 1";
    let data = "a p 3 . a p 2 . b p 5 . b p 7";
    Asked::of(SUBJECTS, first).check(data, "a first 2 . b first 5");
    // Without a shape it runs once, and `$this` is like any other variable.
    Asked::global(first).check(data, "a first 2");
    // Each node once, whatever makes it a target.
    let count = "{ $this :n ?n } { { SELECT $this (COUNT(?y) AS ?n) {
        OPTIONAL { $this :p ?y } } GROUP BY $this } }";
    let targets = "sh:targetSubjectsOf :p ; sh:targetNode :a, :c ; sh:targetClass :C";
    let data = "a p 1 . a a: D . D sub: C . d a: C . e shape: S";
    Asked::of(targets, count).check(data, "a n 1 . c n 0 . d n 0 . e n 0");
    // The template has the value of `$this`, also if the inner `SELECT` leaves out its name.
    let without = "{ $this :n ?n } { SELECT (COUNT(?y) AS ?n) { $this :p ?y } }";
    Asked::of(targets, without).check(data, "a n 1 . c n 0 . d n 0 . e n 0");
    // A shape without targets.
    Asked::of("a sh:NodeShape", first).check("a p 1", "");
}
#[test]
fn new_facts_are_there_for_the_next_step() {
    let query = "{ $this :up ?z . ?y a :C } { $this :p ?y OPTIONAL { ?y :up ?u } \
                 BIND (COALESCE(?u, ?y) AS ?z) }";
    // The first solution of `a` is without a value, and what it gave stays.
    Asked::of("sh:targetClass :C", query).check(
        "a a: C . a p b . b p c",
        "b a: C . c a: C . a up b . a up c . b up c",
    );
}
#[test]
fn another_value_is_another_solution() {
    let query = "{ $this :has [ :v 1 ] } { $this :p ?y OPTIONAL { ?y :q ?z } }";
    let later = ". :Later a sh:SPARQLRule ; sh:order 1 ;
        sh:construct \"CONSTRUCT { ?y :q 7 } { ?x :p ?y }\"";
    let asked = Asked::of(SUBJECTS, query);
    asked.check("a p b", "a has _: . _: v 1");
    // The node of the solution without a value stays.
    asked
        .with(later)
        .check("a p b", "a has _: . a has _: . _: v 1 . _: v 1 . b q 7");
    let once = "; sh:runOnce true . :Later a sh:SPARQLRule ;
        sh:construct \"CONSTRUCT { ?y :q 7 } { ?x :p ?y }\"";
    Asked::of(SUBJECTS, query)
        .with(once)
        .check("a p b", "a has _: . _: v 1 . b q 7");
}
#[test]
fn a_condition_leaves_out_other_nodes() {
    let query = "{ $this a :Good } { OPTIONAL { $this :q ?z } }";
    let condition = "; sh:condition [ sh:property [ sh:path :p ; sh:maxCount 1 ] ]";
    Asked::of(SUBJECTS, query)
        .with(condition)
        .check("a p 1 . b p 1 . b p 2", "a a: Good");
    // Another rule with the same condition has other target nodes.
    let shared = "; sh:condition :One . :One sh:property [ sh:path :p ; sh:maxCount 1 ] .
        :T sh:targetNode :c ; sh:rule [ a sh:SPARQLRule ; sh:condition :One ;
            sh:construct \"CONSTRUCT { $this a :Also } { OPTIONAL { $this :q ?z } }\" ]";
    Asked::of(SUBJECTS, query)
        .with(shared)
        .check("a p 1 . b p 1 . b p 2", "a a: Good . c a: Also");
}
#[test]
fn a_template_gives_values() {
    let template = "{ $this ?to ?y ; :label ?label } { $this ?from ?y OPTIONAL { ?y :q ?z } }";
    let text = |more: &str| {
        format!(
            ". :R sh:deactivated true . :T a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ;
             sh:parameter [ sh:path :from ], [ sh:path :to ],
                 [ sh:path :label ; sh:optional true ] ;
             sh:construct \"CONSTRUCT {template}\" .
             :U sh:targetSubjectsOf :p ; sh:rule [ a :T ; :from :p ; :to :s {more} ]"
        )
    };
    let asked = |more| {
        let more = text(more);
        Asked::global("{ } { }").with(&more).check(
            "a p b",
            match more.contains(":label 5") {
                true => "a s b . a label 5",
                false => "a s b",
            },
        );
    };
    asked("");
    asked("; :label 5");
}
#[test]
fn templates_can_have_everything_or_nothing_open() {
    let minus = "{ :all :is :there . :x ?p ?y } { ?x ?p ?y MINUS { ?x :q ?y } }";
    Asked::global(minus).check("a p 1 . a q 2", "all is there . x p 1 . x is there");
    let literal = "{ ?y :of $this . 5 :of $this } { $this :p ?y OPTIONAL { $this :q ?z } }";
    Asked::of(SUBJECTS, literal).check("a p 1 . a p b", "b of a");
}
#[test]
fn equal_terms_are_one_for_a_query() {
    let query = "{ $this :r ?y } { OPTIONAL { $this :q ?y } }";
    let mut asked = Asked::of("sh:targetNode :b", query);
    asked.sets = &["owl-equality"];
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let shapes = format!(
        "{DECLARED}:S sh:targetNode :b ; sh:rule [ a sh:SPARQLRule ; sh:construct \"CONSTRUCT {query}\" ] ."
    );
    let data = statements("a same: b . a q c");
    let run = inferred(&data, graph(&shapes), asked.sets, None);
    let found = runtime.block_on(run).unwrap();
    let has = |fact: &str| found.contains(&statements(fact));
    assert!(has("a r c") || has("b r c"), "{found:?}");
}
