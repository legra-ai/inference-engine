//! Small graphs with the OWL vocabulary that the relational core reads.
#![allow(dead_code, reason = "each test uses some of the generators")]
use std::fmt::Write;

pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
pub const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// A graph as IRIs, one triple at a time.
#[derive(Default)]
pub struct Graph(pub Vec<[String; 3]>);
impl Graph {
    pub fn add(&mut self, s: &str, p: &str, o: &str) {
        self.0.push([s, p, o].map(Self::expand));
    }
    /// `rdf:`, `rdfs:` and `owl:` names, and `urn:` IRIs as they are.
    pub fn expand(name: &str) -> String {
        for (prefix, namespace) in [("rdf:", RDF), ("rdfs:", RDFS), ("owl:", OWL)] {
            if let Some(local) = name.strip_prefix(prefix) {
                return format!("{namespace}{local}");
            }
        }
        name.to_owned()
    }
    pub fn n_triples(&self) -> String {
        let mut text = String::new();
        for [s, p, o] in &self.0 {
            writeln!(text, "<{s}> <{p}> <{o}> .").unwrap();
        }
        text
    }
}

/// Small numbers with a fixed sequence.
pub struct Numbers(pub u64);
impl Numbers {
    pub fn below(&mut self, limit: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % limit
    }
    fn pick(&mut self, kind: &str, count: u64) -> String {
        format!("urn:{kind}{}", self.below(count))
    }
}

/// Inverse, transitive, symmetric and functional properties, equivalences,
/// restrictions with hasValue, someValuesFrom and allValuesFrom, and data that uses
/// them. `statements` bounds the size.
pub fn ontology(seed: u64, statements: usize) -> Graph {
    let mut n = Numbers(seed);
    let mut g = Graph::default();
    let kinds = [
        "owl:TransitiveProperty",
        "owl:SymmetricProperty",
        "owl:FunctionalProperty",
        "owl:InverseFunctionalProperty",
    ];
    // Names grow with the graph; the schema stays smaller than the data.
    let scale = (statements as u64 / 40).max(1);
    while g.0.len() < statements {
        let (p, q) = (
            n.pick("p", 5 * scale.isqrt()),
            n.pick("p", 5 * scale.isqrt()),
        );
        let (c, d) = (
            n.pick("c", 5 * scale.isqrt()),
            n.pick("c", 5 * scale.isqrt()),
        );
        let (x, y) = (n.pick("x", 8 * scale), n.pick("x", 8 * scale));
        let r = n.pick("r", 3 * scale.isqrt());
        match n.below(16) {
            0 => g.add(&p, "rdf:type", kinds[n.below(4) as usize]),
            1 => g.add(&p, "owl:inverseOf", &q),
            2 => g.add(&p, "owl:equivalentProperty", &q),
            3 => g.add(&c, "owl:equivalentClass", &d),
            4 => g.add(&c, "rdfs:subClassOf", &d),
            5 => g.add(&p, "rdfs:subPropertyOf", &q),
            6 => g.add(&p, ["rdfs:domain", "rdfs:range"][n.below(2) as usize], &c),
            7 => {
                g.add(&r, "owl:onProperty", &p);
                let value = ["owl:hasValue", "owl:someValuesFrom", "owl:allValuesFrom"];
                let (property, object) = match n.below(4) {
                    0 => (value[0], y.clone()),
                    1 => (value[1], c.clone()),
                    2 => (value[1], "owl:Thing".to_owned()),
                    _ => (value[2], c.clone()),
                };
                g.add(&r, property, &object);
            }
            8 => g.add(&r, "rdfs:subClassOf", &c),
            9 => g.add(&c, "rdf:type", "owl:Class"),
            10 => g.add(&x, "rdf:type", &r),
            11 | 12 => g.add(&x, "rdf:type", &c),
            _ => g.add(&x, &p, &y),
        }
    }
    g
}

/// A functional property with `values` values for each of `subjects` subjects: all
/// values of a subject are the same, so `owl:sameAs` relates each pair of them and
/// every fact about one is copied to the others.
pub fn equal_values(subjects: usize, values: usize) -> Graph {
    let mut g = Graph::default();
    g.add("urn:f", "rdf:type", "owl:FunctionalProperty");
    for s in 0..subjects {
        for v in 0..values {
            let value = format!("urn:v{s}-{v}");
            g.add(&format!("urn:s{s}"), "urn:f", &value);
            g.add(&value, "urn:label", &format!("urn:l{s}-{v}"));
        }
    }
    g
}
