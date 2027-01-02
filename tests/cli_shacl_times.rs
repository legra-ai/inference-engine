//! `MIN`, `MAX` and `ORDER BY` agree with `<` about `24:00:00`.
#![cfg(feature = "cli")]
#[allow(dead_code, reason = "no test here reads the results of a check")]
mod checked;
use checked::run;

/// The nodes that a construct query says something about, in one word.
fn found(data: &str, construct: &str) -> String {
    let rule = format!(
        ":G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] .
        :R a sh:SPARQLRule ; sh:construct \"CONSTRUCT {{ ?s :is :it }} WHERE {construct}\" ."
    );
    let args = "data.ttl --shapes shapes.ttl --rules none --emit inferred --no-metadata";
    let output = run(&rule, data, args);
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    let names = text.lines().map(|line| {
        let name = line.strip_prefix("<http://e.org/").unwrap();
        name.split_once('>').unwrap().0
    });
    let mut names: Vec<_> = names.collect();
    names.sort_unstable();
    names.concat()
}
/// `first` and `last` are the nodes with the least and the greatest value.
#[track_caller]
fn check(data: &str, first: &str, last: &str) {
    for (order, aggregate, smaller, expected) in [
        ("?t", "MIN", "?u < ?t", first),
        ("DESC(?t)", "MAX", "?u > ?t", last),
    ] {
        for construct in [
            format!("{{ ?s :at ?t }} ORDER BY {order} LIMIT 1"),
            format!("{{ ?s :at ?t {{ SELECT ({aggregate}(?u) AS ?t) {{ ?x :at ?u }} }} }}"),
            format!("{{ ?s :at ?t FILTER NOT EXISTS {{ ?x :at ?u FILTER ({smaller}) }} }}"),
        ] {
            assert_eq!(found(data, &construct), expected, "{construct}: {data}");
        }
    }
}

/// A time has no day, so there is no next one.
#[test]
fn a_time_of_24_hours_is_the_first_of_the_day() {
    for zone in ["", "Z", "+01:00", "-05:00"] {
        let at = |node: &str, time: &str| format!(":{node} :at \"{time}{zone}\"^^xsd:time . ");
        let others = at("b", "00:00:01") + &at("c", "23:59:59");
        check(&(at("a", "24:00:00") + &others), "a", "c");
        check(&(at("a", "00:00:00") + &others), "a", "c");
    }
}
#[test]
fn a_date_with_24_hours_is_the_next_day() {
    for zone in ["", "Z", "+01:00", "-05:00"] {
        let at = |node: &str, time: &str| {
            format!(":{node} :at \"2024-02-28T{time}{zone}\"^^xsd:dateTime . ")
        };
        let data = at("a", "24:00:00") + &at("b", "00:00:01") + &at("c", "23:59:59");
        check(&data, "b", "a");
    }
}
