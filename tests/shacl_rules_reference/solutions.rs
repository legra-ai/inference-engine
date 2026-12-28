//! Queries that become no other rules.
use super::{Choice, Parts};

/// `is_once` allows new nodes, which could go on for ever.
pub(super) fn query(choice: &mut Choice, this: &str, is_once: bool) -> String {
    let [a, b, c, d] = [(); 4].map(|()| choice.property());
    let (node, class) = (choice.node(), choice.class());
    let start = format!("{this} {b} ?y");
    // The order of blank nodes is another one in each engine.
    let known = format!("FILTER (!isBlank(?y) && !isBlank({this}))");
    match choice.below(if is_once { 19 } else { 16 }) {
        0 | 1 => format!(
            "{{ {this} {a} ?z . ?y {d} {this} }} WHERE {{ {start} OPTIONAL {{ ?y {c} ?z }} }}"
        ),
        2 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {start} OPTIONAL {{ ?y {c} ?z }} FILTER (!BOUND(?z)) }}"
        ),
        3 => format!(
            "{{ ?y {a} ?z }} WHERE {{ {start} OPTIONAL {{ ?y {c} ?z OPTIONAL {{ ?z {d} ?w }} }}
               FILTER (BOUND(?w) || ?y != {this}) }}"
        ),
        4 => format!(
            "{{ {this} {a} ?v }} WHERE {{ {start} OPTIONAL {{ ?y {c} ?z }}
               BIND (COALESCE(?z, {node}) AS ?v) }}"
        ),
        5 | 6 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {{ {start} }} UNION {{ ?y {c} {this} }} }}"
        ),
        7 => format!(
            "{{ {this} {a} ?y ; {d} ?z }} WHERE {{ {{ {start} }} UNION {{ {this} {c} ?z }} }}"
        ),
        8 | 9 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {start} {known} }} ORDER BY {this} DESC(?y) LIMIT 2"
        ),
        10 => format!(
            "{{ {this} {a} ?z }} WHERE {{
               {{ SELECT {this} ?y WHERE {{ {start} {known} }} ORDER BY {this} ?y LIMIT 1 }}
               ?y {c} ?z }}"
        ),
        11 => format!(
            "{{ {this} {a} ?y }} WHERE {{ {start} {known} }} ORDER BY {this} ?y OFFSET 1"
        ),
        12 => format!("{{ {this} {a} ?y }} WHERE {{ {start} FILTER EXISTS {{ ?y {c} ?z }} }}"),
        // Not with a value from outside.
        13 if this != "$this" => {
            format!("{{ {this} {a} ?y }} WHERE {{ {start} MINUS {{ {this} {c} ?y }} }}")
        }
        13 | 14 => format!(
            "{{ ?y a {class} }} WHERE {{ {start} FILTER NOT EXISTS {{
               {{ ?y {c} {this} }} UNION {{ ?y {d} {node} }} }} }}"
        ),
        15 => format!(
            "{{ {this} {a} ?n }} WHERE {{ {{ SELECT {this} (COUNT(?z) AS ?n)
               WHERE {{ {start} OPTIONAL {{ ?y {c} ?z }} }} GROUP BY {this} HAVING (COUNT(*) > 1) }} }}"
        ),
        16 => format!(
            "{{ {this} {a} _:new . _:new {c} ?z }} WHERE {{ {start} OPTIONAL {{ ?y {d} ?z }} }}"
        ),
        17 => format!(
            "{{ _:new {a} ?y ; {c} ?z }} WHERE {{ {{ {start} }} UNION {{ {this} {d} ?z }} }}"
        ),
        _ => format!(
            "{{ {this} {a} [ {c} 1 ] }} WHERE {{ {start} {known} }} ORDER BY {this} ?y LIMIT 2"
        ),
    }
}
