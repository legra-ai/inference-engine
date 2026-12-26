//! The named graphs, and the predicates of the statements.
use super::names::{Meaning, Meanings, Names};
use crate::{
    engine::store::{
        Env,
        emit::QuadRow,
        key::{Key, KeyRange},
        run::{Keys, Run},
    },
    shacl::vocabulary as v,
};
use sort_governor::{ColumnRun, ColumnSession};
use std::{collections::BTreeSet, io, sync::Arc};

/// What the named graphs say about shapes, without the graphs.
pub(super) struct NamedGraphs {
    pub(super) statements: Keys,
    /// The subclasses in graphs with shapes.
    pub(super) subclasses: Keys,
}
impl NamedGraphs {
    pub(super) async fn read(
        env: &Arc<Env>,
        quads: &ColumnRun<QuadRow, 4, Env>,
        names: &Names,
        meanings: &mut Meanings,
    ) -> io::Result<Self> {
        let [rdf_type, below] = [v::TYPE, v::SUBCLASS].map(|name| names.get(name));
        let mut statements = env.sort();
        // The graph, the class, and one below it.
        let mut subclasses: ColumnSession<[u64; 3], 3, Env> = env.sort_few();
        let mut with_shapes: ColumnSession<[u64; 1], 1, Env> = env.sort_few();
        let mut last = [0; 2];
        let mut meaning = Meaning::Nothing;
        let mut rows = quads.cursor();
        while let Some(rows) = rows.next().await? {
            // bounded: one block of rows, as are the other two.
            let mut keys = Vec::new();
            let mut classes = Vec::new();
            let mut graphs = Vec::new();
            for [graph, p, o, s] in rows {
                if last != [*graph, *p] {
                    last = [*graph, *p];
                    meaning = meanings.get(*p).await?;
                    if meaning == Meaning::MakesShape {
                        graphs.push([*graph]);
                    }
                }
                if meaning == Meaning::Nothing {
                    continue;
                }
                keys.push(Key::pack([*p, *o, *s]));
                if Some(*p) == below {
                    classes.push([*graph, *o, *s]);
                } else if Some(*p) == rdf_type && names.is_kind(*o) {
                    graphs.push([*graph]);
                }
            }
            statements.extend(&keys).await?;
            subclasses.extend(&classes).await?;
            with_shapes.extend(&graphs).await?;
        }
        let statements = statements.finish().await?;
        let mut graphs = with_shapes.finish().await?.cursor();
        let mut kept = env.sort_few();
        let mut rows = subclasses.finish().await?.cursor();
        while let Some(rows) = rows.next().await? {
            for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
                let graph = [rows[0][0]];
                let found = graphs.seek(&graph).await?;
                if found.is_some_and(|graphs| graphs[0] == graph) {
                    let below = below.unwrap_or_default();
                    let keys = rows.iter().map(|[_, o, s]| Key::pack([below, *o, *s]));
                    kept.extend(&keys.collect::<Vec<_>>()).await?;
                }
            }
        }
        Ok(Self {
            statements,
            subclasses: kept.finish().await?,
        })
    }
}

/// The predicates of some statements that matter for shapes.
#[derive(Default)]
pub(super) struct Predicates {
    // bounded: the terms of SHACL, and those that somebody took for some.
    by_meaning: BTreeSet<(u64, bool)>,
    pub(super) describing: BTreeSet<u64>,
    /// Those of node expressions and paths.
    pub(super) expressing: BTreeSet<u64>,
    pub(super) has_shapes: bool,
}
impl Predicates {
    pub(super) async fn find(
        runs: &[Arc<Run>],
        names: &Names,
        meanings: &mut Meanings,
    ) -> io::Result<Self> {
        let mut all = Self::default();
        for run in runs {
            let mut next = Key::MIN;
            let mut rows = run.keys.cursor();
            while let Some(rows) = rows.seek(&next).await? {
                let [predicate, ..] = rows[0].fields();
                match meanings.get(predicate).await? {
                    Meaning::MakesShape => {
                        all.by_meaning.insert((predicate, true));
                        all.has_shapes = true;
                    }
                    Meaning::Expresses => _ = all.expressing.insert(predicate),
                    Meaning::Describes => _ = all.describing.insert(predicate),
                    Meaning::Other => _ = all.by_meaning.insert((predicate, false)),
                    Meaning::Structure | Meaning::Nothing => {}
                }
                next = Key::pack([predicate + 1, 0, 0]);
            }
            let Some(rdf_type) = names.get(v::TYPE) else {
                continue;
            };
            for kind in Names::KINDS.iter().filter_map(|kind| names.get(kind)) {
                let mut typed = run.keys.range(KeyRange::prefix(&[rdf_type, kind]));
                all.has_shapes |= typed.fill().await?.is_some();
            }
        }
        Ok(all)
    }
    pub(super) fn of(&self, makes_shape: bool) -> impl Iterator<Item = u64> {
        let all = self.by_meaning.iter();
        all.filter_map(move |(predicate, makes)| (*makes == makes_shape).then_some(*predicate))
    }
}
