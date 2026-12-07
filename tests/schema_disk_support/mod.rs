pub mod graph;
mod store;
use crate::source_support::Fixture;
use inference_engine::{
    entailment::{Rdfs12FragmentError, Rdfs12SchemaEntailment, Rdfs12SchemaOutcome},
    reasoning::ReasoningStore,
};
use oxigraph::store::Store;
use std::{io, path::Path, sync::Arc};
use tokio::task;
pub const SOURCE: &str = "urn:schema:source";
const TARGET: &str = "urn:schema:target";
const FOREIGN: &str = "urn:schema:foreign";
pub struct Case {
    pub fixture: Fixture,
    // bounded: at most nine synthetic schema/data/description roots and one nested quote.
    pub rows: Vec<[u64; 3]>,
    pub goal: [u64; 3],
    pub bridge: [u64; 3],
    pub positive: [u64; 3],
}
impl Case {
    pub fn new() -> Self {
        let mut fixture = Fixture::new();
        let a = fixture.iri("urn:native:a");
        let b = fixture.iri("urn:native:b");
        let p = fixture.iri("urn:native:p");
        let q = fixture.iri("urn:native:q");
        let r = fixture.iri("urn:native:r");
        let class = fixture.iri("urn:native:C");
        let sup = fixture.iri("urn:native:D");
        let sp = fixture.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
        let domain = fixture.iri("http://www.w3.org/2000/01/rdf-schema#domain");
        let range = fixture.iri("http://www.w3.org/2000/01/rdf-schema#range");
        Self {
            fixture,
            rows: vec![
                [a, p, b],
                [p, sp, q],
                [r, domain, class],
                [q, domain, class],
                [q, range, sup],
                [class, 2, sup],
            ],
            goal: [a, r, b],
            bridge: [q, sp, r],
            positive: [a, q, b],
        }
    }
    pub async fn nested() -> Self {
        let mut case = Self::new();
        let a = case.fixture.blank(0, "source").unwrap();
        let x = case.fixture.blank(1, "target").unwrap();
        let p = case.rows[0][1];
        let q = case.positive[1];
        let b = case.rows[0][2];
        let quote = case.fixture.quoted([a, p, b]).await;
        let target = case.fixture.quoted([x, p, b]).await;
        case.rows.push([a, p, quote]);
        case.goal = [x, q, target];
        case
    }
    pub fn reification() -> Self {
        let mut case = Self::new();
        let first = case.fixture.iri("urn:native:description1");
        let second = case.fixture.iri("urn:native:description2");
        let property = case.fixture.iri("urn:native:description-property");
        let value = case.fixture.iri("urn:native:description-value");
        let subject = case.fixture.iri("urn:native:described-subject");
        let predicate = case.fixture.iri("urn:native:described-predicate");
        let object = case.fixture.iri("urn:native:described-object");
        let statement = case
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement");
        let s = case
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#subject");
        let p = case
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate");
        let o = case
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#object");
        case.rows = vec![
            [first, 1, statement],
            [first, s, subject],
            [first, p, predicate],
            [first, o, object],
            [second, 1, statement],
            [second, s, subject],
            [second, p, predicate],
            [second, o, object],
            [first, property, value],
        ];
        case.goal = [second, property, value];
        case.bridge = case.goal;
        case.positive = case.goal;
        case
    }
    pub fn declaration(relation: &str) -> Self {
        let mut case = Self::new();
        let p = case.rows[0][1];
        let a = case.rows[5][0];
        let b = case.rows[5][2];
        let relation = case
            .fixture
            .iri(&format!("http://www.w3.org/2000/01/rdf-schema#{relation}"));
        let class = case
            .fixture
            .iri("http://www.w3.org/2000/01/rdf-schema#Class");
        let legacy = case
            .fixture
            .iri("http://www.w3.org/2000/01/rdf-schema#Property");
        case.rows = vec![
            [a, 1, class],
            [a, 2, b],
            [b, 1, class],
            [p, 1, legacy],
            [p, relation, a],
        ];
        case.goal = [p, relation, b];
        case.bridge = case.goal;
        case.positive = case.goal;
        case
    }
    pub fn membership() -> Self {
        let mut case = Self::new();
        let a = case.rows[0][0];
        let b = case.rows[0][2];
        let member = case
            .fixture
            .iri("http://www.w3.org/2000/01/rdf-schema#member");
        let numbered = case
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
        case.rows = vec![[a, member, b]];
        case.goal = [a, numbered, b];
        case.bridge = case.goal;
        case.positive = case.goal;
        case
    }
    pub fn subclass() -> Self {
        let mut case = Self::new();
        let x = case.rows[5][0];
        let y = case.rows[5][2];
        let middle = case.fixture.iri("urn:native:subclass-middle");
        let class = case
            .fixture
            .iri("http://www.w3.org/2000/01/rdf-schema#Class");
        let domain = case
            .fixture
            .iri("http://www.w3.org/2000/01/rdf-schema#domain");
        case.rows = vec![[x, 1, class], [1, domain, y], [x, 2, middle]];
        case.goal = [x, 2, y];
        case.bridge = [middle, 2, y];
        case.positive = case.goal;
        case
    }
}
pub async fn prepare(path: &Path, case: &Case) -> io::Result<()> {
    let path = path.to_owned();
    let rows = case.rows.clone();
    let goal = case.goal;
    let bridge = case.bridge;
    assert!(rows.len() <= 12); // bounded: immutable synthetic schema/description fixture data only.
    // Audited async boundary: initialize/flush/close the actual RocksDB store.
    task::spawn_blocking(move || {
        let db = Store::open(path).map_err(io::Error::other)?;
        for row in rows {
            db.insert(&graph::quad(row, &graph::name(SOURCE)))
                .map_err(io::Error::other)?;
        }
        db.insert(&graph::quad(goal, &graph::name(TARGET)))
            .map_err(io::Error::other)?;
        db.insert(&graph::quad(bridge, &graph::name(FOREIGN)))
            .map_err(io::Error::other)?;
        db.flush().map_err(io::Error::other)
    })
    .await
    .map_err(io::Error::other)?
}
pub async fn bridge(path: &Path, row: [u64; 3], present: bool) -> io::Result<()> {
    let path = path.to_owned();
    // Audited async boundary: durable selected-source mutation, followed by close.
    task::spawn_blocking(move || {
        let db = Store::open(path).map_err(io::Error::other)?;
        let quad = graph::quad(row, &graph::name(SOURCE));
        if present {
            db.insert(&quad)
        } else {
            db.remove(&quad)
        }
        .map_err(io::Error::other)?;
        db.flush().map_err(io::Error::other)
    })
    .await
    .map_err(io::Error::other)?
}
pub struct Attempt {
    pub outcome: Result<Rdfs12SchemaOutcome<u64>, Rdfs12FragmentError<u64, io::Error>>,
    pub source_rows: usize,
    pub generalized_scratch: bool,
    pub goal_in_closure: bool,
}
pub async fn run(
    path: &Path,
    mut case: Case,
    checker: &Rdfs12SchemaEntailment,
    epoch: u32,
    foreign_scratch: bool,
    mutate_base: bool,
) -> io::Result<Attempt> {
    let path = path.to_owned();
    // Audited async boundary: opening an existing RocksDB store can read disk.
    let db = Arc::new(
        task::spawn_blocking(move || Store::open(path).map_err(io::Error::other))
            .await
            .map_err(io::Error::other)??,
    );
    let source_name = graph::name(&format!("urn:schema:attempt:{epoch}:source"));
    let target_name = graph::name(&format!("urn:schema:attempt:{epoch}:target"));
    store::freeze(&db, &graph::name(SOURCE), &source_name).await?;
    store::freeze(&db, &graph::name(TARGET), &target_name).await?;
    let active = graph::name(&format!("urn:schema:attempt:{epoch}:scratch"));
    store::freeze(&db, &source_name, &active).await?;
    if foreign_scratch || mutate_base {
        let db = db.clone();
        let active = active.clone();
        let bridge = case.bridge;
        let positive = case.positive;
        let goal = case.goal;
        // Audited async boundary: controlled mutations test exact graph/snapshot isolation.
        task::spawn_blocking(move || {
            if foreign_scratch {
                db.insert(&graph::quad(bridge, &active))
                    .map_err(io::Error::other)?;
            }
            if mutate_base {
                db.insert(&graph::quad(bridge, &graph::name(SOURCE)))
                    .map_err(io::Error::other)?;
                db.remove(&graph::quad(goal, &graph::name(TARGET)))
                    .map_err(io::Error::other)?;
                db.insert(&graph::quad(positive, &graph::name(TARGET)))
                    .map_err(io::Error::other)?;
            }
            Ok::<_, io::Error>(())
        })
        .await
        .map_err(io::Error::other)??;
    }
    // Metadata has a capped shared dictionary, but contains no relation facts.
    // All membership, rule snapshots and consequences below use the native store.
    case.fixture.store.inner.asserted.clear();
    let Fixture {
        store: metadata,
        access,
    } = case.fixture;
    let source = graph::Graph::new(&db, source_name);
    let target = graph::Graph::new(&db, target_name);
    let mut scratch = store::Scratch::new(&db, active, metadata);
    let outcome = checker.run(&source, &mut scratch, &target, &access).await;
    let source_rows = {
        let db = db.clone();
        task::spawn_blocking(move || graph::count(&db, &graph::name(SOURCE)))
            .await
            .map_err(io::Error::other)??
    };
    // A nested source object receives a generalized resource-subject consequence.
    // Backing key encoding retains it instead of projecting it out of reasoning.
    let generalized_scratch = if case.rows.len() == 7 {
        let quote = case.rows[6][2];
        let resource = scratch
            .resolve_iri("http://www.w3.org/2000/01/rdf-schema#Resource")
            .await?;
        scratch.contains(&[quote, 1, resource]).await?
    } else {
        false
    };
    let goal_in_closure = scratch.contains(&case.goal).await?;
    drop(source);
    drop(target);
    drop(scratch);
    // Audited async boundary: the final native handle flushes and closes here.
    task::spawn_blocking(move || {
        if Arc::strong_count(&db) != 1 {
            return Err(io::Error::other("native reader escaped the attempt"));
        }
        db.flush().map_err(io::Error::other)?;
        drop(db);
        Ok(())
    })
    .await
    .map_err(io::Error::other)??;
    Ok(Attempt {
        outcome,
        source_rows,
        generalized_scratch,
        goal_in_closure,
    })
}
