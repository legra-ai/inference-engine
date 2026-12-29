//! Which nodes of the shapes graph are shapes.
use super::{ShapesGraph, vocabulary as v};
use iri_rfc3987::Iri;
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
    /// Whether a class is the class or one of its subclasses.
    pub fn has_class(&self, class: &Term) -> bool {
        Self::names(&self.classes, class)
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
    pub rules: Instances<'g>,
    pub sparql_rules: Instances<'g>,
    pub triple_rules: Instances<'g>,
    pub templates: Instances<'g>,
    pub rule_sets: Instances<'g>,
    /// Functions made of node expressions.
    pub list_functions: Instances<'g>,
    pub named_functions: Instances<'g>,
    /// Graphs whose prefixes are for all queries.
    pub declaring: Instances<'g>,
    below: Below<'g>,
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
        let of = |class, known: &[&'static str]| Instances::of(graph, &below, class, known);
        Self {
            node_shapes: of(v::NODE_SHAPE, &[v::SHAPE_CLASS]),
            property_shapes: of(v::PROPERTY_SHAPE, &[]),
            classes: of(v::CLASS, &[v::SHAPE_CLASS]),
            components: of(v::COMPONENT, &[]),
            rules: of(v::RULE_CLASS, &[v::SPARQL_RULE, v::TRIPLE_RULE]),
            sparql_rules: of(v::SPARQL_RULE, &[]),
            triple_rules: of(v::TRIPLE_RULE, &[]),
            templates: of(v::TEMPLATE, &[]),
            rule_sets: of(v::RULE_SET, &[]),
            list_functions: of(v::LIST_FUNCTION, &[]),
            named_functions: of(v::NAMED_FUNCTION, &[]),
            declaring: of(v::DECLARING[0], &v::DECLARING[1..]),
            below,
        }
    }
    /// A class and all below it, as far as the shapes graph says.
    pub fn with_subclasses(&self, class: &Iri<String>) -> Vec<Iri<String>> {
        // bounded: by the statements of the shapes graph.
        let mut found = vec![class.as_str()];
        let mut seen = HashSet::from([class.as_str()]);
        let mut place = 0;
        while let Some(class) = found.get(place) {
            place += 1;
            let below = self.below.get(class).into_iter().flatten();
            let new: Vec<_> = below.filter(|class| seen.insert(class)).copied().collect();
            found.extend(new);
        }
        let iris = found
            .into_iter()
            .map(|iri| Iri::parse_owned(iri.to_owned()));
        iris.map(|iri| iri.expect("the graph has only IRIs"))
            .collect()
    }
    /// A class and all above it, the nearest first.
    pub fn above(&self, graph: &'g ShapesGraph, class: &'g Term) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found = vec![class];
        let mut seen = HashSet::from([class]);
        let mut place = 0;
        while let Some(class) = found.get(place).copied() {
            place += 1;
            let above = graph.objects(class, v::SUBCLASS);
            found.extend(above.filter(|class| seen.insert(class)));
        }
        found
    }
    /// The shapes that a node has to conform to for a condition. A shape that is a class stands for
    /// those above it, too.
    // bounded: by the statements of the shapes graph.
    pub fn of_condition(&self, graph: &'g ShapesGraph, shape: &'g Term) -> Vec<&'g Term> {
        let is_both = |shape: &Term| self.node_shapes.has(shape) && self.classes.has(shape);
        if !is_both(shape) {
            return vec![shape];
        }
        let mut all = self.above(graph, shape);
        all.retain(|shape| is_both(shape));
        all
    }
    /// The nodes that rules, templates, rule sets, functions and constraint components consist
    /// of. None of them is a shape.
    // bounded: by the statements of the shapes graph.
    fn other_parts(&self, graph: &'g ShapesGraph) -> HashSet<&'g Term> {
        let mut parts = HashSet::new();
        for node in graph.subjects() {
            let is_template = self.templates.has(node);
            if is_template || self.rules.has(node) || self.rule_sets.has(node) {
                parts.insert(node);
            }
            for property in [v::RULE, v::HAS_RULE, v::INCLUDES] {
                parts.extend(graph.objects(node, property));
            }
            let is_component = self.components.has(node);
            // Functions and types of targets have some, too.
            parts.extend(graph.objects(node, v::PARAMETER));
            if is_component {
                parts.insert(node);
                for property in v::VALIDATORS {
                    parts.extend(graph.objects(node, property));
                }
            }
        }
        parts
    }
    /// Every shape, without duplicates and in the order of the graph. Those that others only
    /// refer to come after the subjects.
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
        let others = self.other_parts(graph);
        let nodes = graph.subjects().filter(|node| !others.contains(node));
        for node in nodes.filter(|node| is_shape(node)) {
            seen.insert(node);
            found.push(node);
        }
        for value in graph
            .subjects()
            .filter(|node| !others.contains(node))
            .flat_map(|node| graph.referred_by(node))
        {
            if seen.insert(value) {
                found.push(value);
            }
        }
        found
    }
}
