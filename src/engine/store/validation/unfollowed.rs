//! Statements that ask for shapes from elsewhere, which nothing is loaded for.
use crate::engine::{
    id::{GraphId, Id},
    store::{EncodedTerm, Handle, View, key::KeyRange},
};
use std::io;

const SHAPES_GRAPH: &str = "http://www.w3.org/ns/shacl#shapesGraph";
const IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";

/// The statements with one such property.
#[derive(Clone, Debug)]
pub(crate) struct Unfollowed {
    /// The first one, in N-Triples syntax.
    pub subject: String,
    pub property: &'static str,
    pub object: String,
    pub graph: Option<String>,
    pub count: u64,
}
impl Unfollowed {
    /// What it means for the shapes.
    pub fn message(&self) -> String {
        let others = match self.count {
            1 => String::new(),
            count => format!(" There are {count} such statements."),
        };
        format!("Nothing is loaded from here, so its shapes are not used.{others}")
    }
}
/// Finds them in the graphs of a run.
pub(crate) struct Links {
    // bounded: two.
    found: Vec<Link>,
}
struct Link {
    property: &'static str,
    id: Id,
    first: Option<(GraphId, [Id; 2])>,
    count: u64,
}
impl Links {
    /// Look for `sh:shapesGraph`, and for `owl:imports` if that is wanted.
    pub async fn new(storage: &Handle, with_imports: bool) -> io::Result<Self> {
        let properties = [SHAPES_GRAPH, IMPORTS];
        let properties = &properties[..1 + usize::from(with_imports)];
        let mut batch = storage.batch();
        for property in properties {
            batch.encoded(&EncodedTerm::iri(property)?)?;
        }
        let ids = storage.0.lexicon.known(batch).await?;
        let known = properties.iter().zip(ids);
        let links = known.filter_map(|(property, id)| {
            Some(Link {
                property,
                id: id?,
                first: None,
                count: 0,
            })
        });
        Ok(Self {
            found: links.collect(),
        })
    }
    pub async fn look(&mut self, graph: GraphId, statements: &View) -> io::Result<()> {
        for link in &mut self.found {
            for run in statements.runs() {
                let mut rows = run.keys.range(KeyRange::prefix(&[link.id.number()]));
                while let Some(rows) = rows.next().await? {
                    let [_, object, subject] = rows[0].fields().map(Id::from_number);
                    link.first.get_or_insert((graph, [subject, object]));
                    link.count += rows.len() as u64;
                }
            }
        }
        Ok(())
    }
    pub async fn finish(self, storage: &Handle) -> io::Result<Vec<Unfollowed>> {
        // bounded: two.
        let mut all = Vec::new();
        for link in self.found {
            let Some((graph, [subject, object])) = link.first else {
                continue;
            };
            all.push(Unfollowed {
                subject: storage.text(subject).await?.to_string(),
                property: link.property,
                object: storage.text(object).await?.to_string(),
                graph: match graph.name() {
                    Some(name) => Some(storage.text(name).await?.to_string()),
                    None => None,
                },
                count: link.count,
            });
        }
        Ok(all)
    }
}
impl Handle {
    /// The imports in what is loaded, whose graphs do not matter.
    pub async fn imports(&self) -> io::Result<Vec<Unfollowed>> {
        let mut links = Links::new(self, true).await?;
        links.found.retain(|link| link.property == IMPORTS);
        let mut after = None;
        while let Some(mut graph) = self.next_graph(after).await? {
            after = Some(graph.name);
            links.look(GraphId::DEFAULT, &graph.stated_view()).await?;
        }
        links.finish(self).await
    }
}
