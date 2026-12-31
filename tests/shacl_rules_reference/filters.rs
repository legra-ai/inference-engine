//! Queries with several patterns, and filters at any place among them.
use super::{Choice, Parts, values};

/// A condition for some of these variables. `?none` never has a value.
fn condition(choice: &mut Choice) -> String {
    let [first, second] = [(); 2].map(|()| choice.of(&["?y", "?z", "?w", "?v"]));
    match choice.below(36) {
        0 => format!("{first} != {second}"),
        1 => format!("{first} = {second}"),
        2 => format!("isIRI({first})"),
        3 => format!("{first} < 2"),
        4 => format!("{first} + 1 = 2"),
        5 => format!("isIRI({first}) || {second} < 1"),
        6 => format!("COALESCE({first} * 0, 1) = 1"),
        7 => format!("{first} != {}", choice.node()),
        8 => "!BOUND(?v)".to_owned(),
        9 => "COALESCE(?none, 1) = 1".to_owned(),
        10 => "!BOUND(?none)".to_owned(),
        11 => "?none = 1".to_owned(),
        // This holds for most rows, so that something is left to compare.
        _ => format!("{first} != {second} || isIRI({first})"),
    }
}

pub(super) fn query(choice: &mut Choice, this: &str) -> String {
    let [a, b, c, d, e] = [(); 5].map(|()| choice.property());
    let value = values::expression(choice, "?y");
    // Patterns that find more, so that something is left to compare.
    let start = if choice.below(2) == 0 { "?y" } else { this };
    let d = if choice.below(2) == 0 { "?any" } else { d };
    let mut parts = vec![
        format!("{this} {b} ?y ."),
        format!("{start} {c} ?z ."),
        format!("{this} {d} ?w ."),
        format!("BIND ({value} AS ?v)"),
    ];
    if choice.below(4) == 0 {
        // The filter sees the variables of its own group only.
        parts[1] = format!("{{ {start} {c} ?z FILTER ({}) }}", condition(choice));
    }
    for _ in 0..1 + usize::from(choice.below(3) == 0) {
        let filter = format!("FILTER ({})", condition(choice));
        parts.insert(choice.below(parts.len() + 1), filter);
    }
    let body = parts.join(" ");
    match choice.below(3) {
        0 => format!("{{ {this} {a} ?z }} WHERE {{ {body} }}"),
        1 => format!("{{ ?y {a} ?w ; {e} ?v }} WHERE {{ {body} }}"),
        _ => format!("{{ {this} {a} ?v ; {e} ?z }} WHERE {{ {body} }}"),
    }
}
