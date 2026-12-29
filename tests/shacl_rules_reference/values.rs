//! Queries with a `BIND` that has no value for some solutions, and that go on without it.
use super::{Choice, Parts};

/// An expression that fails for some values of `variable`. The data has nodes and numbers.
pub(super) fn expression(choice: &mut Choice, variable: &str) -> String {
    match choice.below(8) {
        0 | 1 => format!("{variable} * 0"),
        2 => format!("IF({variable} < 2, 1, 2)"),
        3 => format!("1 - {variable} * 0"),
        // Only a node has it.
        4 => format!("IRI(CONCAT(STR(IF(isIRI({variable}), {variable}, 1/0)), ''))"),
        5 => format!("COALESCE({variable} * 0, {variable})"),
        6 => format!("IF(MD5(STR({variable} * 0)) = 'cfcd208495d565ef66e7dff9f98764da', 1, 2)"),
        _ => format!("IF({variable} > 0, <urn:n1>, {variable})"),
    }
}

/// `is_once` allows new nodes, which could go on for ever.
pub(super) fn query(choice: &mut Choice, this: &str, is_once: bool) -> String {
    let [a, b, c, d] = [(); 4].map(|()| choice.property());
    let [first, second] = ["?y", choice.of(&["?y", "?v"])].map(|one| expression(choice, one));
    let start = format!("{this} {b} ?y BIND ({first} AS ?v)");
    match choice.below(if is_once { 14 } else { 11 }) {
        0 | 1 => format!("{{ {this} {a} ?v ; {c} ?y }} WHERE {{ {start} }}"),
        2 => format!("{{ {this} {a} ?v ; {c} ?y }} WHERE {{ {start} {this} {d} ?v }}"),
        3 => format!("{{ {this} {a} ?y }} WHERE {{ {start} FILTER (!BOUND(?v)) }}"),
        4 => {
            format!("{{ {this} {a} ?v ; {c} ?y }} WHERE {{ {start} FILTER (isIRI(?y) || ?v < 1) }}")
        }
        5 => format!(
            "{{ {this} {a} ?y ; {c} ?v }} WHERE {{ {start} FILTER (COALESCE(?v, 0) != 1) }}"
        ),
        6 => format!(
            "{{ {this} {a} ?v ; {c} ?y }} WHERE {{ {start} FILTER NOT EXISTS {{ {this} {d} ?v }} }}"
        ),
        7 => format!(
            "{{ {this} {a} ?v ; {c} ?y }} WHERE {{ {start}
               FILTER NOT EXISTS {{ {this} {d} ?z FILTER (?z != ?v) }} }}"
        ),
        8 | 9 => format!(
            "{{ {this} {a} ?v ; {c} ?w ; {d} ?y }} WHERE {{ {start} BIND ({second} AS ?w) }}"
        ),
        10 => format!(
            "{{ {this} {a} ?v ; {c} ?n }} WHERE {{ {start}
               {{ SELECT {this} (COUNT(?z) AS ?n) WHERE {{ {this} {d} ?z }} GROUP BY {this} }} }}"
        ),
        _ => format!("{{ {this} {a} _:new . _:new {c} ?v ; {d} ?y }} WHERE {{ {start} }}"),
    }
}
