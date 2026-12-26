//! Nodes that say something about statements.
use super::{check, shapes_of, triples, validate};
use crate::engine::Settings;

const DATA: &str =
    ":a :p :x ~ :r1 ~ :r2 , :y ~ :r1 , :z . :b :p :x . :r1 :source :s . :a :q :x ~ :r3 .
    :r3 :source :s . :r4 rdf:reifies :x , \"no triple\" , <<( :a :p :nowhere )>> .";

fn shape(more: &str) -> String {
    format!(
        ":S sh:targetNode :a, :b ; sh:property [ sh:path :p ; {more} ] .
         :T sh:property [ sh:path :source ; sh:minCount 1 ] .
         :Off sh:nodeKind sh:Literal ; sh:deactivated true ."
    )
}

#[tokio::test]
async fn each_reifier_has_to_conform() {
    let found = check(&shape("sh:reifierShape :T"), DATA).await;
    assert_eq!(found, ["<a> <x>"]);
    let required = shape("sh:reifierShape :T ; sh:reificationRequired true");
    assert_eq!(
        check(&required, DATA).await,
        ["<a> <x>", "<a> <z>", "<b> <x>"]
    );
    // Nothing can be wrong with a reifier, but it still has to be there.
    let required = shape("sh:reifierShape :Off ; sh:reificationRequired true");
    assert_eq!(check(&required, DATA).await, ["<a> <z>", "<b> <x>"]);
    let no_data = ":a :p :x , :y .";
    assert_eq!(check(&required, no_data).await, ["<a> <x>", "<a> <y>"]);
    assert!(
        check(&shape("sh:reifierShape :T"), no_data)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn each_reifier_is_a_result() {
    let shapes = shapes_of(&shape("sh:reifierShape [ sh:nodeKind sh:BlankNode ]"));
    let found = validate(Settings::default(), &[(None, &triples(DATA))], &shapes).await;
    let times: Vec<_> = found
        .iter()
        .map(|((.., value), times)| (value.as_deref().unwrap(), *times))
        .collect();
    let expected = [("<http://example.org/x>", 2), ("<http://example.org/y>", 1)];
    assert_eq!(times, expected);
}

#[tokio::test]
async fn a_statement_can_have_more_reifiers_than_a_block() {
    use std::fmt::Write as _;
    const COUNT: u64 = 10_000;
    let mut data = ":a :p :x , :y .".to_owned();
    for number in 0..COUNT {
        writeln!(data, ":n{number} rdf:reifies <<( :a :p :x )>> .").unwrap();
    }
    let shapes = shapes_of(&shape("sh:reifierShape :T"));
    let found = validate(Settings::default(), &[(None, &triples(&data))], &shapes).await;
    assert_eq!(found.into_values().collect::<Vec<_>>(), [COUNT]);
}
