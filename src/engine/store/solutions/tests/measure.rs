use super::{Data, prepared, variables};
use crate::{
    engine::{
        Settings,
        delivery::Nowhere,
        id::Id,
        store::{EncodedTerm, Handle},
    },
    sparql_syntax::query::Prebound,
};
use std::{num::NonZeroUsize, sync::Arc, time::Instant};

const NODES: u64 = 1_000_000;

/// A million nodes with a class, a number and a link. Every tenth has no number.
async fn many(settings: Settings) -> Data {
    let storage = Handle::open(settings, || Ok(Arc::new(Nowhere))).unwrap();
    let (sender, batches) = tokio::sync::mpsc::channel(2);
    let loading = tokio::spawn({
        let storage = storage.clone();
        async move { storage.load(batches).await }
    });
    let nodes: Vec<_> = (0..NODES).collect();
    for part in nodes.chunks(5_000) {
        let mut batch = storage.batch();
        let mut iri = |name: String| {
            let term = EncodedTerm::iri(&format!("http://example.org/{name}")).unwrap();
            batch.encoded(&term).unwrap()
        };
        let mut rows = Vec::new();
        for node in part {
            let subject = iri(format!("n{node}"));
            rows.push([subject, iri("a".to_owned()), iri("C".to_owned())]);
            let next = iri(format!("n{}", (node * 7919) % NODES));
            rows.push([subject, iri("link".to_owned()), next]);
            if node % 10 > 0 {
                let value = iri(format!("v{}", node % 1000));
                rows.push([subject, iri("p".to_owned()), value]);
            }
        }
        for row in rows {
            batch.state(row, None);
        }
        sender.send(tokio::spawn(async { batch })).await.unwrap();
    }
    drop(sender);
    loading.await.unwrap().unwrap();
    let mut graph = storage.next_graph(None).await.unwrap().unwrap();
    Data::of(storage, &mut graph).await
}
/// Run it alone and in a release build, with `/usr/bin/time -l` for the memory. `BUDGET` is the
/// number of MiB, and without `QUERY` all queries run.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_million_starts() {
    let setting = |name| std::env::var(name).ok();
    let budget = setting("BUDGET").map(|budget| budget.parse::<u64>().unwrap() << 20);
    let settings = Settings {
        memory: budget,
        workers: NonZeroUsize::new(4),
        ..Settings::default()
    };
    let started = Instant::now();
    let data = many(settings).await;
    println!("loaded in {:.2} s", started.elapsed().as_secs_f64());
    let prebound = Prebound {
        columns: variables(&["this"]),
        ..Prebound::default()
    };
    let queries = [
        "SELECT $this ?v { $this :p ?v }",
        "SELECT $this { FILTER NOT EXISTS { $this :p ?v } }",
        "SELECT $this { OPTIONAL { $this :p ?v } FILTER(!BOUND(?v)) }",
        "SELECT $this ?w { $this :link ?n . ?n :p ?w FILTER(?w = :v7) }",
        "SELECT $this ?n { $this :link/:link ?n }",
        "SELECT $this ?v { $this :p ?v } LIMIT 1",
        "SELECT $this ?v { $this :p ?v } ORDER BY DESC(?v) LIMIT 1",
        "SELECT $this ?v { $this :p ?v } ORDER BY ?v",
        "SELECT $this (COUNT(?v) AS ?n) { $this :p ?v } GROUP BY $this",
        "SELECT $this (MAX(?v) AS ?n) { $this :p ?v } GROUP BY $this HAVING(COUNT(*) > 0)",
        "SELECT DISTINCT $this ?v { $this :p ?v }",
        "SELECT $this ?v { $this :p|:link ?v }",
        "SELECT $this ?v { $this :p|:link ?v } LIMIT 1",
        "SELECT $this ?v { $this :p|:link ?v } ORDER BY ?v LIMIT 1",
        "CONSTRUCT { ?v :of $this } { $this :p ?v }",
        "CONSTRUCT { $this :has [ :v ?v ] } { $this :p ?v }",
        "CONSTRUCT { [] :v 1 } { $this :p|:link [] }",
    ];
    let chosen = setting("QUERY").map(|place| place.parse::<usize>().unwrap());
    for (place, query) in queries.iter().enumerate() {
        if chosen.is_some_and(|chosen| chosen != place) {
            continue;
        }
        let plan = prepared(query, &prebound).unwrap();
        // Those of a class, as targets are.
        let class = prepared("SELECT ?x { ?x :a :C }", &Prebound::default()).unwrap();
        let none = data.starts(0, &[vec![]]).await;
        let nodes = super::Solutions::of(&class, &data.statements, none).await;
        let nodes = nodes.unwrap();
        let mut starts = data.statements.starts(1);
        let mut rows = nodes.read();
        while let Some(block) = rows.next().await.unwrap() {
            // bounded: one block of rows.
            let nodes: Vec<_> = block.map(|row| Id::from_number(row[1])).collect();
            for node in nodes {
                starts.push(&[node]).await.unwrap();
            }
        }
        let count = nodes.count();
        let started = Instant::now();
        let found = match query.starts_with("CONSTRUCT") {
            true => super::Solutions::constructed(&plan, &data.statements, starts).await,
            false => super::Solutions::of(&plan, &data.statements, starts).await,
        };
        println!(
            "{count} starts, {} rows in {:.2} s: {query}",
            found.unwrap().count(),
            started.elapsed().as_secs_f64()
        );
    }
}
