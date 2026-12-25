//! Which nodes of the shapes graph are shapes.
use super::{ShapesGraph, vocabulary as v};
use rdf_structural_model::Term;
use std::collections::{HashMap, HashSet};

/// The direct subclasses of each class.
// bounded: by the statements of the shapes graph.
type Below<'g> = HashMap<&'g str, Vec<&'g str>>;

/// The instances of a class and its subclasses, as far as the shapes graph says.
pub(super) struct Instances<'g> {
    graph: &'g ShapesGraph,
    // bounded: by the statements of the shapes graph.
    classes: HashSet<&'g str>,
}
impl<'g> Instances<'g> {
    /// `known` are subclasses that SHACL defines itself.
    fn of(graph: &'g ShapesGraph, below: &Below<'g>, class: &'g str, known: &[&'g str]) -> Self {
        let mut classes = HashSet::from([class]);
        classes.extend(known);
        let mut open: Vec<&str> = classes.iter().copied().collect();
        while let Some(class) = open.pop() {
            for sub in below.get(class).into_iter().flatten() {
                if classes.insert(sub) {
                    open.push(sub);
                }
            }
        }
        Self { graph, classes }
    }
    fn names(classes: &HashSet<&str>, term: &Term) -> bool {
        matches!(term, Term::Iri(iri) if classes.contains(iri.as_str()))
    }
    pub fn has(&self, node: &Term) -> bool {
        let mut types = self.graph.objects(node, v::TYPE);
        types.any(|class| Self::names(&self.classes, class))
    }
}

/// What the types of a node say about it.
pub(super) struct Kinds<'g> {
    pub node_shapes: Instances<'g>,
    pub property_shapes: Instances<'g>,
    pub classes: Instances<'g>,
    pub components: Instances<'g>,
}
impl<'g> Kinds<'g> {
    pub fn new(graph: &'g ShapesGraph) -> Self {
        let mut below = Below::new();
        for subject in graph.subjects() {
            let Term::Iri(class) = subject else { continue };
            for above in graph.objects(subject, v::SUBCLASS) {
                if let Term::Iri(above) = above {
                    below
                        .entry(above.as_str())
                        .or_default()
                        .push(class.as_str());
                }
            }
        }
        Self {
            node_shapes: Instances::of(graph, &below, v::NODE_SHAPE, &[v::SHAPE_CLASS]),
            property_shapes: Instances::of(graph, &below, v::PROPERTY_SHAPE, &[]),
            classes: Instances::of(graph, &below, v::CLASS, &[v::SHAPE_CLASS]),
            components: Instances::of(graph, &below, v::COMPONENT, &[]),
        }
    }
    /// Every shape, without duplicates and in the order of the graph. Values of
    /// `sh:property` come after the subjects.
    pub fn shapes(&self, graph: &'g ShapesGraph) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let is_shape = |node: &Term| {
            self.node_shapes.has(node)
                || self.property_shapes.has(node)
                || graph.about(node).iter().any(|(property, _)| {
                    v::local(property.as_str())
                        // A path alone is no shape: node expressions have one, too.
                        .is_some_and(|name| {
                            name != "path"
                                && (v::SUPPORTED.contains(&name) || v::UNSUPPORTED.contains(&name))
                        })
                })
        };
        for node in graph.subjects().filter(|node| is_shape(node)) {
            seen.insert(node);
            found.push(node);
        }
        for value in graph
            .subjects()
            .flat_map(|node| graph.objects(node, v::PROPERTY))
        {
            if seen.insert(value) {
                found.push(value);
            }
        }
        found
    }
}
