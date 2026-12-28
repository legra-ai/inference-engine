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
    shacl::DisallowedSeverities,
    shacl::{Purpose, tests::graph},
};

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
