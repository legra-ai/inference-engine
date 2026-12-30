//! Numbers that are equal and written in different ways, for `shnex:sum`, `shnex:min` and
//! `shnex:max`. The result is one term, whatever the order of the numbers is.
#![cfg(feature = "cli")]
#[allow(dead_code, reason = "it also has the results of checks")]
mod checked;
use checked::run;
use std::collections::BTreeSet;

/// The results of a rule and of a check, with their datatypes.
fn results(expression: &str, data: &str) -> BTreeSet<String> {
    let rule = format!(
        ":S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {expression} ] ."
    );
    let check = format!(
        ":S sh:targetClass :T ; sh:property [ sh:path :none ; sh:values {expression} ; sh:in () ] ."
    );
    let infer = "data.ttl --shapes shapes.ttl --rules none --emit inferred --no-metadata";
    let mut all = BTreeSet::new();
    for (shapes, args, status, predicate) in [
        (&rule, infer, 0, "<http://e.org/r>"),
        (
            &check,
            "check data.ttl --shapes shapes.ttl",
            1,
            "<http://www.w3.org/ns/shacl#value>",
        ),
    ] {
        for workers in [1, 8] {
            let output = run(shapes, data, &format!("{args} --workers {workers}"));
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(status), "{expression}: {errors}");
            let text = String::from_utf8(output.stdout).unwrap();
            // In a report the graph comes after the value.
            let values: Vec<_> = text
                .lines()
                .filter_map(|line| line.split_once(&format!(" {predicate} ")))
                .map(|(_, value)| value.split(' ').next().unwrap().to_owned())
                .collect();
            assert_eq!(values.len(), 1, "{expression} {args}: {text}");
            all.extend(values);
        }
    }
    all
}
/// The three results for some numbers, in both orders, as a list and as values of a property.
#[track_caller]
fn assert_results(numbers: &[&str], sum: &str, smallest: &str, largest: &str) {
    let reversed: Vec<_> = numbers.iter().rev().copied().collect();
    for (function, expected) in [("sum", sum), ("min", smallest), ("max", largest)] {
        let (value, datatype) = expected.split_once(' ').unwrap();
        let expected = format!("\"{value}\"^^<http://www.w3.org/2001/XMLSchema#{datatype}>");
        for numbers in [numbers, &reversed] {
            let list = format!("[ shnex:{function} ( {} ) ]", numbers.join(" "));
            let data = format!(":a a :T ; :n {} .", numbers.join(" , "));
            let path = format!("[ shnex:{function} [ shnex:pathValues :n ] ]");
            let mut found = results(&list, ":a a :T .");
            found.append(&mut results(&path, &data));
            assert_eq!(found, [expected.clone()].into(), "{function} {numbers:?}");
        }
    }
}

#[test]
fn ones_in_four_ways() {
    let numbers = ["1", "1.0", "'01'^^xsd:integer", "1.0e0"];
    assert_results(&numbers, "4.0E0 double", "01 integer", "1.0e0 double");
}
/// The sum is a decimal, because one of the numbers is.
#[test]
fn twos_and_a_zero() {
    let numbers = ["'02'^^xsd:integer", "2", "2.0", "0"];
    assert_results(&numbers, "6 decimal", "0 integer", "2.0 decimal");
}
#[test]
fn zeros_with_and_without_a_sign() {
    let numbers = ["0", "-0.0e0", "0.0e0", "0.0"];
    assert_results(&numbers, "0.0E0 double", "-0.0e0 double", "0.0e0 double");
    let only = ["-0.0e0"];
    assert_results(&only, "0.0E0 double", "-0.0e0 double", "-0.0e0 double");
}
#[test]
fn what_is_no_number_is_the_largest() {
    let numbers = ["1", "'NaN'^^xsd:double", "2.0"];
    assert_results(&numbers, "NaN double", "1 integer", "NaN double");
    let twice = ["'NaN'^^xsd:double", "'NaN'^^xsd:float", "1"];
    assert_results(&twice, "NaN double", "1 integer", "NaN float");
}
#[test]
fn infinite_numbers() {
    let both = ["1", "'INF'^^xsd:double", "'-INF'^^xsd:double"];
    assert_results(&both, "NaN double", "-INF double", "INF double");
    let up = ["1", "'INF'^^xsd:double"];
    assert_results(&up, "INF double", "1 integer", "INF double");
}
