//! Queries with property paths that are repeated.
//!
//! The other engine does not follow SPARQL 1.1, section 18.4, in three places, so the queries go
//! around these:
//!
//! - A path without steps from a term that is no node of the graph has no result there. The
//!   standard says: "eval(Path(X:term, ZeroOrMorePath(path), vy:var)) = { { (vy, n) } | n in
//!   ALP(X, path) }", and ALP starts with "add x to V", whatever the graph has.
//! - A solution that both sides of `|` have comes once there. The standard says: "eval(Path(X,
//!   alt(P,Q), Y)) = Union(eval(Path(X, P, Y)), eval(Path(X, Q, Y)))", and a union keeps both.
//! - A solution of `!` comes there once for each property that leads from one node to the other. The
//!   standard has a set: "{ (x, o) | ∃ an IRI p such that p ∉ S and the triple (x, p, o) is in G }".
use super::{BASE, Choice, Parts};

/// A path without `*`, `+` or `?` of its own, or with some if `depth` allows it.
fn inside(choice: &mut Choice, depth: usize) -> String {
    let property = choice.property();
    if depth == 0 {
        return property.to_owned();
    }
    match choice.below(9) {
        0..=2 => property.to_owned(),
        3 => format!("(^{property})"),
        4 => format!("({}/{})", inside(choice, 0), inside(choice, depth - 1)),
        5 => format!(
            "({}|{})",
            inside(choice, depth - 1),
            inside(choice, depth - 1)
        ),
        6 => format!("(^({}/{}))", inside(choice, depth - 1), inside(choice, 0)),
        7 => choice
            .of(&["!<urn:p>", "!(<urn:p>|^a)", "!^a", "!(<urn:q>|a)"])
            .to_owned(),
        _ => repeated(choice, depth - 1),
    }
}
/// A path with `*`, `+` or `?` around it.
fn repeated(choice: &mut Choice, depth: usize) -> String {
    let path = inside(choice, depth);
    format!("({path}{})", choice.of(&["*", "+", "?", "*", "+"]))
}

/// Each node has a statement with this property, so that none is missing in the graph. The tests of
/// the command have terms without a statement.
const KNOWN: &str = "<urn:known>";
pub(super) fn known() -> String {
    let nodes = (0..5).map(|node| format!("<urn:n{node}> {KNOWN} <urn:n{node}> .\n"));
    nodes.collect()
}
/// A step with one of two properties. A solution comes twice if there are both.
fn either(this: &str) -> String {
    format!("{this} (<urn:p>|<urn:q>) ?v .")
}
/// A step with any property but two. A solution comes once, whatever properties there are.
const OTHER: &str = "?v !(a|<urn:p>)/";
/// The same query, with other words for these two steps that say the same by the standard.
pub(super) fn for_reference(query: &str) -> String {
    let set = "{ SELECT DISTINCT ?v ?other { ?v !(a|<urn:p>) ?other } } ?other ";
    let query = query.replace(OTHER, set);
    ["$this", "?x"].iter().fold(query, |query, this| {
        let both = format!("{{ {this} <urn:p> ?v }} UNION {{ {this} <urn:q> ?v }}");
        query.replace(&either(this), &both)
    })
}

pub(super) fn query(choice: &mut Choice, this: &str) -> String {
    let [a, b, c] = [(); 3].map(|()| choice.property());
    let path = repeated(choice, 2);
    let node = choice.node();
    let base = format!("GRAPH <{BASE}>");
    match choice.below(17) {
        0 => format!("{{ {this} {a} ?y }} WHERE {{ {this} {path} ?y }}"),
        1 => format!("{{ {this} {a} ?y }} WHERE {{ ?y {path} {this} }}"),
        2 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {b}/{path}/{c} ?z }}"),
        3 => format!("{{ {this} {a} ?z }} WHERE {{ ?z {path} ?y . {this} {b} ?y }}"),
        4 => format!("{{ {this} a <urn:C> }} WHERE {{ {this} {path} {node} }}"),
        5 => format!("{{ {this} a <urn:D> }} WHERE {{ {this} {path} {this} }}"),
        // Neither end has a value.
        6 => format!("{{ ?y {a} {this} }} WHERE {{ {this} {b} ?v . ?y {path} ?z . ?z {c} ?v }}"),
        7 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {b} ?v . ?y {path} ?z FILTER (?y = ?z) }}"),
        // The other solutions of a path can come from the rule itself.
        8 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {path} ?y . ?y {} ?z }}", repeated(choice, 1)),
        9 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y
               FILTER NOT EXISTS {{ {this} {path} ?z . ?z {c} {node} }} }}"
        ),
        10 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y
               FILTER NOT EXISTS {{ ?y {path} {this} }} }}"
        ),
        11 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y ; {KNOWN} ?k
               FILTER NOT EXISTS {{ {base} {{ {this} {path} ?z FILTER (?z != ?y) }} }} }}"
        ),
        // How often each solution comes counts.
        12 => format!(
            "{{ {this} {a} ?n }} WHERE {{
               {{ SELECT {this} (COUNT(?z) AS ?n) WHERE {{ {this} {path}/{b} ?z }} GROUP BY {this} }} }}"
        ),
        13 => format!(
            "{{ {this} {a} ?n }} WHERE {{
               {{ SELECT {this} (COUNT(*) AS ?n) WHERE {{ {this} {b}/{path} ?z }} GROUP BY {this} }} }}"
        ),
        14 => format!(
            "{{ {this} {a} <urn:few> }} WHERE {{
               {{ SELECT {this} (COUNT(DISTINCT {}) AS ?n) WHERE {{
                    {this} !{b}/{path} ?z }} GROUP BY {this} }}
               {this} {c} ?v FILTER (?n < 4) }}",
            choice.of(&["?z", "*"])
        ),
        15 => format!(
            "{{ {this} {a} ?n }} WHERE {{
               {{ SELECT {this} (COUNT(?z) AS ?n) WHERE {{
                    {} {OTHER}{path} ?z }}
                  GROUP BY {this} }} }}",
            either(this)
        ),
        _ => format!(
            "{{ {this} {a} ?y }} WHERE {{ {base} {{ {this} {b} ?v . {this} {path} ?y }} }}"
        ),
    }
}
