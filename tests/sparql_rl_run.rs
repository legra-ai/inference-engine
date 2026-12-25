//! Rule sets of SPARQL 1.2 RL that the engine runs, and those that it refuses.
mod support;
use inference_engine::{
    reasoning::{Evidence, ReasoningError, ReasoningStore, RuleReference, TripleSource},
    reasoning::{Reasoner, RuleBlock, RuleSelection, TripleCursor},
    sparql_rl::{
        ExecutableRuleSet, ExecutionError, ParseOptions, RuleLimits, RuleSet, RuleSource,
        UnsupportedConstruct,
    },
};
use std::collections::{BTreeMap, BTreeSet};
use support::{Store, limits};

const PREFIXES: &str = "PREFIX : <http://example/>\n\
    PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n\
    PREFIX owl: <http://www.w3.org/2002/07/owl#>\n";

fn parse(text: &str) -> RuleSet {
    let text = [PREFIXES, text].concat();
    RuleSet::parse(&text, &ParseOptions::default(), &RuleLimits::standard()).unwrap()
}
fn executable(set: RuleSet) -> Result<ExecutableRuleSet, ExecutionError> {
    let limits = RuleLimits::standard();
    set.check(&limits).unwrap().executable(&limits)
}
/// A store that knows every term, with the triples of a `DATA` block.
async fn store(data: &str) -> Store {
    let mut store = Store {
        structure: Some(BTreeMap::new()),
        ..Store::default()
    };
    let data = executable(parse(&format!("DATA {{ {data} }}"))).unwrap();
    Reasoner::for_program(data.program().clone(), limits(4096, 8, 4096))
        .run(&mut store)
        .await
        .unwrap();
    store.asserted = std::mem::take(&mut store.inferred);
    store.evidence.clear();
    store
}
fn names(store: &Store) -> BTreeMap<u64, &str> {
    let names = store.iris.iter();
    names.map(|(name, term)| (*term, name.as_str())).collect()
}
/// What was inferred, without the namespace of the example.
fn inferred(store: &Store) -> BTreeSet<String> {
    let names = names(store);
    let name = |term: &u64| match *term {
        support::TYPE => "a".to_owned(),
        support::SUBCLASS => "subClassOf".to_owned(),
        other => names[&other]
            .replace("<http://example/", "<")
            .replace("http://example/", ""),
    };
    let facts = store.inferred.iter();
    let facts = facts.map(|fact| fact.each_ref().map(name).join(" "));
    facts.collect()
}
/// Run rules over data. Reading only new facts in each round has to give the same.
async fn run(data: &str, rules: &str) -> BTreeSet<String> {
    let rules = executable(parse(rules)).unwrap();
    let reasoner = Reasoner::for_program(rules.program().clone(), limits(4096, 64, 1_000_000));
    let mut results = Vec::new();
    for hide_additions in [false, true] {
        let mut store = store(data).await;
        store.hide_additions = hide_additions;
        let report = reasoner.run(&mut store).await.unwrap();
        assert_eq!(report.inferred, store.inferred.len() as u64);
        results.push(inferred(&store));
    }
    assert_eq!(results[0], results[1]);
    results.swap_remove(0)
}
fn set<const N: usize>(facts: [&str; N]) -> BTreeSet<String> {
    facts.map(str::to_owned).into()
}

#[tokio::test]
async fn rules_can_use_their_own_conclusions() {
    let found = run(
        ":a :next :b . :b :next :c . :c :next :d",
        "RULE { ?x :before ?y } WHERE { ?x :next ?y }
         RULE { ?x :before ?z } WHERE { ?x :before ?y . ?y :next ?z }",
    )
    .await;
    let expected = [
        "a before b",
        "a before c",
        "a before d",
        "b before c",
        "b before d",
        "c before d",
    ];
    assert_eq!(found, set(expected));
}

#[tokio::test]
async fn a_head_can_have_several_triples_and_literals() {
    let found = run(
        ":a :age 17 ; :says \"17\"",
        "RULE { ?x a :Minor ; :label \"line\\nand \\\"quote\\\"\"@en ; :max 18.0 }
         WHERE { ?x :age 17 }",
    )
    .await;
    let decimal = "a max \"18.0\"^^<http://www.w3.org/2001/XMLSchema#decimal>";
    let text = "a label \"line\\nand \\\"quote\\\"\"@en";
    assert_eq!(found, set(["a a Minor", decimal, text]));
}

#[tokio::test]
async fn paths_and_blank_nodes_in_a_body_match() {
    let data = ":a :parent :b . :c :parent :b . :b :name \"B\"";
    let rules = "RULE { ?x :parentName ?n } WHERE { ?x :parent/:name ?n }
         RULE { ?x :sibling ?y } WHERE { ?x :parent/^:parent ?y }
         RULE { :someone :has :parent } WHERE { [] :parent [] }";
    let found = run(data, rules).await;
    let expected = [
        "a parentName \"B\"",
        "c parentName \"B\"",
        "a sibling a",
        "a sibling c",
        "c sibling a",
        "c sibling c",
        "someone has parent",
    ];
    assert_eq!(found, set(expected));
}

#[tokio::test]
async fn data_blocks_and_rules_without_a_body_are_facts() {
    let rules = "DATA { :a :next :b , _:x . _:x :next [ :p 1 ] }
         RULE { :rule :states true } WHERE {}
         RULE { ?x :reaches ?z } WHERE { ?x :next ?y . ?y :next ?z }";
    let found = run(":b :next :c", rules).await;
    let node = "_:#1";
    let expected = [
        "a next b",
        "a next _:x",
        &format!("_:x next {node}"),
        &format!("{node} p \"1\"^^<http://www.w3.org/2001/XMLSchema#integer>"),
        "rule states \"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>",
        "a reaches c",
        &format!("a reaches {node}"),
    ];
    assert_eq!(found, set(expected));
}

#[tokio::test]
async fn patterns_look_into_triple_terms() {
    let data = ":x :says <<( :a :knows :b )>> . :y :says <<( :a :likes :b )>> .
         :z :says :a . :a :age 5 . :c :age 6 .
         :n :says <<( :a :knows <<( :c :likes :a )>> )>>";
    // The triple term is found by the order of the text, and against it.
    let rules = "RULE { ?w :claimsAbout ?s } WHERE { ?w :says <<( ?s :knows ?o )>> }
         RULE { ?w :aged ?n } WHERE { ?s :age ?n . ?w :says <<( ?s ?p ?o )>> }
         RULE { ?w :nested ?n } WHERE { ?w :says <<( ?s ?p <<( ?t :likes ?s )>> )>> . ?t :age ?n }
         RULE { ?w :exactly true } WHERE { ?w :says <<( :a :likes :b )>> }
         RULE { :r :states <<( :a :b :c )>> } WHERE { :z :says :a }";
    let found = run(data, rules).await;
    let five = "\"5\"^^<http://www.w3.org/2001/XMLSchema#integer>";
    let expected = [
        "x claimsAbout a",
        "n claimsAbout a",
        &format!("x aged {five}"),
        &format!("y aged {five}"),
        &format!("n aged {five}"),
        "n nested \"6\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        "y exactly \"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>",
        "r states <<( <a> <b> <c> )>>",
    ];
    assert_eq!(found, set(expected));
}

#[tokio::test]
async fn a_store_that_cannot_take_terms_apart_ends_the_run() {
    let rules = executable(parse(
        "RULE { ?s :p ?o } WHERE { ?x :says <<( ?s :p ?o )>> }",
    ));
    let program = rules.unwrap().program().clone();
    let reasoner = Reasoner::for_program(program, limits(64, 8, 4096));
    let mut known = store(":x :says :y").await;
    known.structure = None;
    let error = reasoner.run(&mut known).await.unwrap_err();
    assert!(
        matches!(error, ReasoningError::UnknownTripleTerm),
        "{error}"
    );

    let rules = executable(parse("RULE { ?s :p 1 } WHERE { ?s :p :o }")).unwrap();
    let reasoner = Reasoner::for_program(rules.program().clone(), limits(64, 8, 4096));
    let error = reasoner.run(&mut known).await.unwrap_err();
    assert!(
        matches!(error, ReasoningError::UnsupportedConstant),
        "{error}"
    );
}

#[tokio::test]
async fn a_proof_names_the_rule_of_the_text() {
    let text = "DATA { :a :p :b }
         RULE <http://example/first> { ?x :q ?y } WHERE { ?x :p ?y }
         RULE { ?x :r ?y ; :s ?t } WHERE { ?x :q ?y ; :says <<( ?y :p ?t )>> }";
    let rules = executable(parse(text)).unwrap();
    let mut store = store(":a :says <<( :b :p :c )>>").await;
    let reasoner = Reasoner::for_program(rules.program().clone(), limits(64, 8, 4096));
    reasoner.run(&mut store).await.unwrap();
    let mut proofs = BTreeMap::new();
    for proof in &store.evidence {
        let Evidence::Rule { rule, premises } = &proof.evidence else {
            panic!("every fact has a rule or is data");
        };
        let predicate = names(&store)[&proof.triple[1]].to_owned();
        let label = rules.rule(*rule).map(ToString::to_string);
        proofs.insert(predicate, (*rule, label, premises.iter().count()));
    }
    let of = |name: &str| proofs[&format!("http://example/{name}")].clone();
    assert_eq!(of("p"), (RuleReference::Data, None, 0));
    let first = "the rule <http://example/first> at line 5, column 10";
    assert_eq!(of("q").1.as_deref(), Some(first));
    // Both triples have one rule. What a triple term consists of is no premise.
    assert_eq!(of("r"), of("s"));
    assert_eq!(of("r").1.as_deref(), Some("the rule at line 6, column 10"));
    assert_eq!(of("r").2, 2);
}

#[tokio::test]
async fn several_texts_are_one_rule_set() {
    let first = "DATA { _:x :p :a } RULE { ?x :r ?y } WHERE { ?x :q ?y }";
    let second = "DATA { _:x :p :b , [] } RULE { ?x :q ?y } WHERE { ?x :p ?y }";
    let set = RuleSet::union([
        (RuleSource::new("first.srl"), parse(first)),
        (RuleSource::new("second.srl"), parse(second)),
    ]);
    let labels: Vec<_> = set.labels().map(|label| label.to_string()).collect();
    assert_eq!(labels[0], "the rule at line 4, column 20 of first.srl");
    assert_eq!(labels[1], "the rule at line 4, column 25 of second.srl");
    let rules = executable(set).unwrap();
    let mut store = store("").await;
    let reasoner = Reasoner::for_program(rules.program().clone(), limits(64, 8, 4096));
    reasoner.run(&mut store).await.unwrap();
    let found = inferred(&store);
    // The same label in two texts is two blank nodes.
    assert!(
        found.contains("_:0#x r a") && found.contains("_:1#x r b"),
        "{found:?}"
    );
    assert_eq!(found.len(), 9);
}

#[tokio::test]
async fn rules_of_a_text_and_named_rules_share_a_fixpoint() {
    let rules = "RULE { ?x a :Parent } WHERE { ?x :child ?y }
         RULE { ?x :greets ?x } WHERE { ?x a :Person }";
    let rules = executable(parse(rules)).unwrap();
    let mut store = store(":a :child :b").await;
    let more = [":Parent", ":Person"].map(|name| name.replace(':', "http://example/"));
    let [parent, person] = more.map(|name| store.iri(&name));
    store.asserted.insert([parent, support::SUBCLASS, person]);
    let named = RuleSelection::default().with(RuleBlock::RdfsCore);
    let reasoner = Reasoner::for_rules(&named, limits(4096, 64, 1_000_000));
    let reasoner = reasoner.with_program(rules.program());
    assert_eq!(reasoner.profile(), None);
    reasoner.run(&mut store).await.unwrap();
    let found = inferred(&store);
    assert!(
        found.contains("a a Person") && found.contains("a greets a"),
        "{found:?}"
    );
    // The rows of the store are what they were.
    let rows = store.snapshot().await.unwrap();
    let mut rows = TripleSource::scan(&rows, [None; 3]).await.unwrap();
    let mut count = 0;
    while rows.next().await.unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, store.asserted.len() + store.inferred.len());
}

#[test]
fn what_cannot_run_yet_is_refused_by_name_and_place() {
    use UnsupportedConstruct as U;
    let cases = [
        // A NOT hides nothing that cannot run.
        (
            "RULE { ?x :p 1 } WHERE { ?x :q 1\n NOT GROUND { ?x :r 1 } }",
            U::Ground,
            "GROUND",
            5,
        ),
        (
            "RULE { [] :p ?x } WHERE { ?x :q 1\n NOT { ?x :r 1 } }",
            U::NewBlankNode,
            "a blank node in the head",
            4,
        ),
        (
            "RULE { :a :p <<( ?x :p 1 )>> } WHERE { ?x :q 1\n NOT { ?x :r 1 } }",
            U::NewTripleTerm,
            "a triple term with a variable in the head",
            4,
        ),
        (
            "RULE { ?x :p ?n } WHERE { ?x :q ?y\n GROUP BY ?x { ?x :r ?z } [ ?n := COUNT(*) ] }",
            U::Group,
            "GROUP",
            5,
        ),
        (
            "RULE { ?x :p 1 } WHERE GROUND { ?x :q 1 }",
            U::Ground,
            "GROUND",
            4,
        ),
        (
            "RULE { [] :p ?x } WHERE { ?x :q 1 }",
            U::NewBlankNode,
            "a blank node in the head",
            4,
        ),
        (
            "RULE { :a :p <<( ?x :p 1 )>> } WHERE { ?x :q 1 }",
            U::NewTripleTerm,
            "a triple term with a variable in the head",
            4,
        ),
        // A rule that concludes nothing is not skipped either.
        (
            "RULE {} WHERE { ?x :q ?y\n GROUP BY ?x { ?x :r ?z } [ ?n := COUNT(*) ] }",
            U::Group,
            "GROUP",
            5,
        ),
    ];
    for (text, expected, name, line) in cases {
        let known = format!("RULE {{ ?x :ok 1 }} WHERE {{ ?x :q 1 }} {text}");
        for text in [text, &known] {
            let error = executable(parse(text)).unwrap_err();
            let ExecutionError::Unsupported {
                position,
                construct,
                ..
            } = &error
            else {
                panic!("{text}: {error}");
            };
            assert_eq!((*construct, position.line()), (expected, line), "{text}");
            let message = error.to_string();
            assert!(
                message.starts_with(&format!("line {line}, column ")),
                "{message}"
            );
            assert!(
                message.contains("in the rule at line 4, column "),
                "{message}"
            );
            assert!(
                message.contains(&format!(", {name} is not supported yet")),
                "{message}"
            );
        }
    }
}

/// Only the engine knows the texts of terms, so a store of the caller cannot run these.
#[tokio::test]
async fn a_store_without_rounds_of_its_own_refuses_calculations() {
    for part in [
        "FILTER(?y > 1)",
        "SET(?z := ?y + 1)",
        "NOT { ?x :r ?z FILTER(?z > 1) }",
    ] {
        let rules = format!("RULE {{ ?x :p ?y }} WHERE {{ ?x :q ?y {part} }}");
        let rules = executable(parse(&rules)).unwrap();
        let mut store = store(":a :q 2").await;
        let reasoner = Reasoner::for_program(rules.program().clone(), limits(4096, 8, 4096));
        let error = reasoner.run(&mut store).await.unwrap_err();
        assert!(
            matches!(error, ReasoningError::UnsupportedCalculation),
            "{part}: {error}"
        );
        assert!(store.inferred.is_empty());
    }
}
