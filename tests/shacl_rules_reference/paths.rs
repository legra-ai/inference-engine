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

/// A node that has a statement in each case. Other terms that a query names have none in some: the
/// other engine does not lead from those to themselves, as SPARQL does. The tests of the command
/// have them.
const KNOWN: &str = "<urn:n0>";
pub(super) fn known() -> String {
    format!("{KNOWN} <urn:known> {KNOWN} .\n")
}
/// A step with one of two properties. A solution comes twice if there are both.
pub fn either(this: &str) -> String {
    format!("{this} (<urn:p>|<urn:q>) ?v .")
}
/// A step with any property but two. A solution comes once, whatever properties there are.
pub const OTHER: &str = "?v !(a|<urn:p>)/";
pub(super) fn query(choice: &mut Choice, this: &str) -> String {
    let [a, b, c] = [(); 3].map(|()| choice.property());
    let path = repeated(choice, 2);
    let node = choice.any_node();
    let base = format!("GRAPH <{BASE}>");
    match choice.below(21) {
        0 => format!("{{ {this} {a} ?y }} WHERE {{ {this} {path} ?y }}"),
        1 => format!("{{ {this} {a} ?y }} WHERE {{ ?y {path} {this} }}"),
        2 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {b}/{path}/{c} ?z }}"),
        3 => format!("{{ {this} {a} ?z }} WHERE {{ ?z {path} ?y . {this} {b} ?y }}"),
        4 => format!("{{ {this} a <urn:C> }} WHERE {{ {this} {path} {KNOWN} }}"),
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
            "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?y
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
                    {this} {} ?z }} GROUP BY {this} }}
               {this} {c} ?v FILTER (?n < 4) }}",
            choice.of(&["?z", "*"]),
            match choice.below(2) {
                0 => format!("!{b}/{path}"),
                _ => format!("{b} _:b . _:b {path}"),
            }
        ),
        // A value that is there already does not make a node of a term.
        17 => format!("{{ {this} {a} ?z }} WHERE {{ {this} {b} ?v BIND ({node} AS ?y) ?y {path} ?z }}"),
        18 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {this} {b} ?v BIND ({node} AS ?y)
               FILTER NOT EXISTS {{ ?y {path} ?z }} }}"
        ),
        19 => format!("{{ {this} {a} ?y }} WHERE {{ {base} {{ {this} {path} ?y }} }}"),
        15 => format!(
            "{{ {this} {a} ?n }} WHERE {{
               {{ SELECT {this} (COUNT(?z) AS ?n) WHERE {{
                    {} {OTHER}{path} ?z }}
                  GROUP BY {this} }} }}",
            either(this)
        ),
        20 => format!(
            "{{ {this} {a} ?n }} WHERE {{
               {{ SELECT {this} (COUNT(?v) AS ?n) WHERE {{ {this} {b} ?v }} GROUP BY {this} }}
               FILTER NOT EXISTS {{ {} }} }}",
            match choice.below(6) {
                0 => format!("{{ {this} {path} ?z . ?z {c} {node} }} UNION {{ {this} {b} ?z . ?z {path} {node} }}"),
                1 => format!("{this} {path} ?z FILTER NOT EXISTS {{ ?z {path} {node} }}"),
                2 => format!("{this} {path} ?z OPTIONAL {{ ?z {c} ?u }} FILTER (!BOUND(?u))"),
                3 => format!("{{ SELECT {this} ?z WHERE {{ {this} {path} ?z . ?z {c} ?u }} }} ?z {path} {node}"),
                _ => format!("{this} {path} ?z . ?z {c} {node}"),
            }
        ),
        _ => format!(
            "{{ {this} {a} ?y }} WHERE {{ {base} {{ {this} {b} ?v . {this} {path} ?y }} }}"
        ),
    }
}
