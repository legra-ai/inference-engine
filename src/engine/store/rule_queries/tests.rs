use crate::{
    engine::{
        RulesWanted, Settings, ShaclRules,
        store::{
            relation::Relation,
            structures::Column,
            validation::{
                Hierarchy,
                tests::{load, triples},
            },
        },
    },
    reasoning::Layer,
    shacl::DisallowedSeverities,
    shacl::{Purpose, tests::graph},
};
use std::sync::atomic::Ordering;

/// Each round of a recursive rule asks again. What the last round found goes away, or the relation
/// would get longer with each of them.
#[tokio::test]
async fn a_relation_has_only_what_the_last_evaluation_found() {
    let shapes = graph(
        ":S sh:targetSubjectsOf :p ; sh:rule [ a sh:SPARQLRule ; sh:construct \"\"\"
            CONSTRUCT { $this <http://example.org/up> ?y ; <http://example.org/n> 1 }
            { $this <http://example.org/p> ?y OPTIONAL { ?y <http://example.org/up> ?z } }
        \"\"\" ] .",
    );
    let wanted = RulesWanted {
        purpose: Purpose::Inference,
        unvalued: None,
        has_others: false,
        disallowed: DisallowedSeverities::default(),
    };
    let rules = ShaclRules::read(&shapes, Hierarchy::default(), &wanted);
    let Ok(Some(rules)) = rules else {
        panic!("the rule can run");
    };
    let data = triples(":a :p :b . :b :p :c , :d .");
    let storage = load(Settings::default(), &[(None, &data)]).await;
    let program = rules.start(&storage).await.unwrap();
    let program = program.rules.whole();
    let relations: Vec<_> = program.constructed().collect();
    assert_eq!(relations.len(), 2);
    let mut graph = storage.next_graph(None).await.unwrap().unwrap();
    // bounded: the rounds of this test.
    let mut counts = Vec::new();
    for _ in 0..3 {
        graph.evaluate_queries(program).await.unwrap();
        let mut count = 0;
        for (relation, _) in &relations {
            for (_, keys) in graph.structures.iter().flat_map(Relation::runs) {
                let mut rows = keys.range(Column::all(*relation));
                while let Some(rows) = rows.next().await.unwrap() {
                    count += rows.len();
                }
            }
        }
        counts.push(count);
    }
    assert!(counts[0] > 0);
    assert_eq!(counts, [counts[0]; 3]);
}

/// Every step asks about its own condition. The conditions of all others are in the same plan, and
/// must not take a task each time.
#[tokio::test]
async fn a_step_checks_only_the_condition_that_it_asks_about() {
    const RULES: usize = 60;
    let rule = |number| {
        format!(
            ":S{number} sh:targetSubjectsOf :p ; sh:rule [ a sh:SPARQLRule ; sh:order {number} ;
                sh:condition [ sh:property [ sh:path :p ; sh:minCount 1 ] ] ; sh:construct \"\"\"
                CONSTRUCT {{ $this <http://example.org/q{number}> ?y }}
                {{ $this <http://example.org/p> ?y }} \"\"\" ] .\n"
        )
    };
    let shapes = graph(&(0..RULES).map(rule).collect::<String>());
    let wanted = RulesWanted {
        purpose: Purpose::Inference,
        unvalued: None,
        has_others: false,
        disallowed: DisallowedSeverities::default(),
    };
    let rules = ShaclRules::read(&shapes, Hierarchy::default(), &wanted);
    let Ok(Some(rules)) = rules else {
        panic!("the rules can run");
    };
    let storage = load(Settings::default(), &[(None, &triples(":a :p :b ."))]).await;
    let program = rules.start(&storage).await.unwrap();
    let mut graph = storage.next_graph(None).await.unwrap().unwrap();
    let layers = program.rules.layers().iter();
    let mut steps = 0;
    for step in layers.flat_map(Layer::programs) {
        graph.evaluate_queries(step).await.unwrap();
        steps += step.conforming().count();
    }
    assert_eq!(steps, RULES);
    // The shape that stands for the condition, the condition, and its property.
    let checks = storage.0.env.checks.load(Ordering::Relaxed);
    assert_eq!(checks, 3 * RULES);
}

/// The classes of all shapes are in the same plan, too, and the rules of all steps have the same
/// relations.
#[tokio::test]
async fn a_step_looks_up_only_its_own_classes() {
    const RULES: usize = 60;
    let rule = |number| {
        format!(
            ":S{number} sh:targetClass :C{number} ; sh:rule [ a sh:SPARQLRule ;
                sh:order {number} ; sh:condition [ sh:class :D{number} ] ; sh:construct \"\"\"
                CONSTRUCT {{ $this <http://example.org/q> ?y }}
                {{ $this <http://example.org/p> ?y }} \"\"\" ] ,
              [ a sh:SPARQLRule ; sh:order {number} ; sh:construct \"\"\"
                CONSTRUCT {{ $this <http://example.org/r> ?y }}
                {{ $this <http://example.org/p> ?y }} \"\"\" ] .\n"
        )
    };
    let shapes = graph(&(0..RULES).map(rule).collect::<String>());
    let wanted = RulesWanted {
        purpose: Purpose::Inference,
        unvalued: None,
        has_others: false,
        disallowed: DisallowedSeverities::default(),
    };
    let read = || {
        let rules = ShaclRules::read(&shapes, Hierarchy::default(), &wanted);
        rules.ok().flatten().expect("the rules can run")
    };
    let storage = load(Settings::default(), &[(None, &triples(":a :p :b ."))]).await;
    let program = read().start(&storage).await.unwrap();
    let mut graph = storage.next_graph(None).await.unwrap().unwrap();
    let layers = program.rules.layers().iter();
    let mut steps = 0;
    for step in layers.flat_map(Layer::programs) {
        graph.find_subclasses(step).await.unwrap();
        graph.evaluate_queries(step).await.unwrap();
        steps += step.conforming().count();
    }
    assert_eq!(steps, RULES);
    // That of the target and that of the condition in each step, and once those of all rules.
    let lookups = storage.0.env.class_lookups.load(Ordering::Relaxed);
    assert_eq!(lookups, 2 * RULES + RULES);
    // Another rule set has relations of its own.
    let elsewhere = load(Settings::default(), &[(None, &triples(":a :p :b ."))]).await;
    let other = read().start(&elsewhere).await.unwrap();
    let first = other.rules.layers().iter().flat_map(Layer::programs).next();
    graph.find_subclasses(first.unwrap()).await.unwrap();
    let again = storage.0.env.class_lookups.load(Ordering::Relaxed);
    assert_eq!(again, lookups + RULES);
}
