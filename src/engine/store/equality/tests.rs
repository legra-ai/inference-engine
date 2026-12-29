//! Classes of terms with tables of every size.
mod keys;
mod spellings;
use super::{EdgeRow, Identity, Pairs, Ranks, components::Components};
use crate::engine::{
    id::{Id, TermClass},
    store::{Env, derive::environment},
};
use rdf_reasoning::{
    NumericIdentityPolicy, Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet,
};
use std::{collections::BTreeMap, sync::Arc};

/// Terms of every kind that a representative is chosen by.
fn term(number: u64) -> u64 {
    let literal = RdfMappedDatatype::Default(Rdf12Datatype::String);
    let class = match number % 11 {
        0 => TermClass::Literal(Some(literal)),
        1 => TermClass::Triple,
        2 => TermClass::Blank,
        _ => TermClass::Iri,
    };
    Id::new(number + 1, class).unwrap().number()
}
/// The same classes by relabelling every term again and again.
fn naive(ranks: &Ranks, edges: &[[u64; 2]]) -> Vec<[u64; 2]> {
    let mut names: BTreeMap<u64, u64> = edges.iter().flatten().map(|t| (*t, *t)).collect();
    loop {
        let mut changed = false;
        for [a, b] in edges {
            let [first, second] = ranks.first(names[a], names[b]);
            changed |= first != second;
            names.insert(*a, first);
            names.insert(*b, first);
        }
        if !changed {
            let renames = names.into_iter().filter(|(term, name)| term != name);
            return renames.map(|(term, name)| [term, name]).collect();
        }
    }
}
async fn classes(env: &Arc<Env>, ranks: &Ranks, edges: &[[u64; 2]], limit: usize) -> Pairs {
    let rows: Vec<EdgeRow> = edges.iter().map(|[a, b]| [*a, *b, 0, *a, *b]).collect();
    let mut session = env.sort();
    session.extend(&rows).await.unwrap();
    let edges = session.finish().await.unwrap();
    let components = Components { env, ranks, limit };
    components.of(&edges).await.unwrap()
}
async fn rows(pairs: &Pairs) -> Vec<[u64; 2]> {
    let mut rows = pairs.cursor();
    let mut all = Vec::new();
    while let Some(rows) = rows.next().await.unwrap() {
        all.extend_from_slice(rows);
    }
    all
}

/// Which classes with a contradiction are too large is the same in every run with this
/// budget, whatever else the run has in memory.
#[tokio::test]
async fn the_size_of_a_table_does_not_depend_on_what_is_held() {
    let env = environment(4, Some(100 << 20));
    let limit = Ranks::table_limit(&env);
    env.budget.hold(1 << 40);
    assert_eq!(Ranks::table_limit(&env), limit);
    let one_worker = environment(1, Some(100 << 20));
    assert_eq!(Ranks::table_limit(&one_worker), limit);
}

#[tokio::test]
async fn classes_do_not_depend_on_how_many_terms_fit_in_a_table() {
    let env = environment(2, Some(1 << 20));
    let identity = Identity {
        policy: NumericIdentityPolicy::XsdValueSpaces,
        map: RdfMappedDatatypeSet::with_defaults([]),
    };
    let ranks = Ranks::new([Id::from_number(term(5))].into_iter(), identity);
    let scattered = |i: u64, n: u64| (i * 7919 + 13) % n;
    let chain = (0..400).map(|i| [term(i), term(i + 1)]).collect::<Vec<_>>();
    let shuffled = (0..400).map(|i| chain[scattered(i, 400) as usize]);
    let star = (1..300).map(|i| [term(7), term(i + 7)]);
    let random = (0..500).map(|i| [term(scattered(i, 701)), term(scattered(3 * i + 1, 701))]);
    for edges in [
        Vec::new(),
        chain.clone(),
        shuffled.collect(),
        star.collect(),
        random.filter(|[a, b]| a != b).collect(),
    ] {
        let expected = naive(&ranks, &edges);
        for limit in [1, 2, 3, 16, 100, 10_000] {
            let found = classes(&env, &ranks, &edges, limit).await;
            assert_eq!(rows(&found).await, expected, "a table of {limit}");
        }
    }
}
