use super::{Number, Operation};
use std::cmp::Ordering;

/// A number as `type:text`.
fn number(text: &str) -> Number {
    let (datatype, lexical) = text.split_once(':').unwrap();
    let iri = format!("http://www.w3.org/2001/XMLSchema#{datatype}");
    Number::of(&iri, lexical).unwrap_or_else(|| panic!("{text}"))
}
fn text(number: &Number) -> String {
    let datatype = number.datatype().rsplit('#').next().unwrap();
    format!("{datatype}:{number}")
}
#[track_caller]
fn calculates(a: &str, operation: Operation, b: &str, expected: Option<&str>) {
    let result = operation.of(&number(a), &number(b));
    assert_eq!(
        result.as_ref().map(text).as_deref(),
        expected,
        "{a} {operation:?} {b}"
    );
}

#[test]
fn the_result_has_the_type_that_both_numbers_can_have() {
    use Operation::{Add, Divide, Multiply, Subtract};
    calculates("integer:1", Add, "byte:2", Some("integer:3"));
    calculates("integer:1", Add, "decimal:0.50", Some("decimal:1.5"));
    calculates("decimal:0.1", Add, "decimal:0.2", Some("decimal:0.3"));
    calculates("decimal:0.5", Add, "decimal:0.5", Some("decimal:1"));
    calculates("integer:1", Subtract, "integer:3", Some("integer:-2"));
    calculates(
        "decimal:1.5",
        Multiply,
        "decimal:-1.5",
        Some("decimal:-2.25"),
    );
    calculates("float:1.5", Multiply, "decimal:2", Some("float:3.0E0"));
    calculates("float:1.5", Multiply, "double:2", Some("double:3.0E0"));
    calculates(
        "double:0.1",
        Add,
        "double:0.2",
        Some("double:3.0000000000000004E-1"),
    );
    calculates("integer:6", Divide, "integer:3", Some("decimal:2"));
}
#[test]
fn only_floating_point_numbers_can_be_divided_by_zero() {
    use Operation::Divide;
    calculates("integer:1", Divide, "integer:0", None);
    calculates("decimal:1", Divide, "decimal:0.0", None);
    calculates("integer:1", Divide, "double:0", Some("double:INF"));
    calculates("float:-1", Divide, "integer:0", Some("float:-INF"));
    calculates("double:0", Divide, "double:0", Some("double:NaN"));
}
#[test]
fn a_quotient_has_eighteen_digits_and_the_last_is_rounded() {
    use Operation::Divide;
    calculates(
        "integer:1",
        Divide,
        "integer:3",
        Some("decimal:0.333333333333333333"),
    );
    calculates(
        "integer:-2",
        Divide,
        "integer:3",
        Some("decimal:-0.666666666666666667"),
    );
    calculates("integer:1", Divide, "decimal:0.004", Some("decimal:250"));
}
#[test]
fn integers_have_no_limit_until_they_are_too_long() {
    let large = format!("integer:{}", "9".repeat(4000));
    let square = Operation::Multiply.of(&number(&large), &number(&large));
    assert!(square.is_none());
    let sum = Operation::Add
        .of(&number(&large), &number("integer:1"))
        .unwrap();
    assert_eq!(sum.to_string(), format!("1{}", "0".repeat(4000)));
    let long = "9".repeat(5000);
    assert!(Number::of("http://www.w3.org/2001/XMLSchema#integer", &long).is_none());
    let zeros = format!("integer:{}7", "0".repeat(5000));
    assert_eq!(text(&number(&zeros)), "integer:7");
}
#[test]
fn texts_are_canonical() {
    for (given, canonical) in [
        ("integer:+007", "integer:7"),
        ("integer:-0", "integer:0"),
        ("decimal:-.50", "decimal:-0.5"),
        ("decimal:3.", "decimal:3"),
        ("decimal:0.0010", "decimal:0.001"),
        ("double:1", "double:1.0E0"),
        ("double:-1.5e3", "double:-1.5E3"),
        ("double:0.00012", "double:1.2E-4"),
        ("double:-0", "double:-0.0E0"),
        ("double:INF", "double:INF"),
        ("float:0.1", "float:1.0E-1"),
        ("float:NaN", "float:NaN"),
    ] {
        assert_eq!(text(&number(given)), canonical, "{given}");
    }
}
#[test]
fn invalid_texts_are_no_numbers() {
    for (datatype, lexical) in [
        ("integer", "1.0"),
        ("integer", ""),
        ("byte", "1200"),
        ("double", "inf"),
        ("double", "infinity"),
        ("decimal", "1e3"),
        ("string", "1"),
    ] {
        let iri = format!("http://www.w3.org/2001/XMLSchema#{datatype}");
        assert!(Number::of(&iri, lexical).is_none(), "{lexical}");
    }
}
#[test]
fn rounding_goes_up_from_the_middle() {
    let cases = [
        // The number, and its floor, ceiling, nearest integer and absolute value.
        ("decimal:2.5", ["2", "3", "3", "2.5"]),
        ("decimal:-2.5", ["-3", "-2", "-2", "2.5"]),
        ("decimal:-2.51", ["-3", "-2", "-3", "2.51"]),
        ("decimal:4", ["4", "4", "4", "4"]),
        ("integer:-4", ["-4", "-4", "-4", "4"]),
        ("double:2.4999", ["2.0E0", "3.0E0", "2.0E0", "2.4999E0"]),
        ("double:-0.2", ["-1.0E0", "-0.0E0", "-0.0E0", "2.0E-1"]),
        (
            "double:0.49999999999999994",
            ["0.0E0", "1.0E0", "0.0E0", "4.9999999999999994E-1"],
        ),
        ("double:-2.5", ["-3.0E0", "-2.0E0", "-2.0E0", "2.5E0"]),
        ("float:INF", ["INF", "INF", "INF", "INF"]),
    ];
    for (given, expected) in cases {
        let given = number(given);
        let results = [
            given.floor(),
            given.ceiling(),
            given.rounded(),
            given.absolute(),
        ];
        assert_eq!(
            results.map(|result| result.to_string()),
            expected,
            "{given}"
        );
    }
}
#[test]
fn comparisons_use_the_type_of_both() {
    let compare = |a, b| number(a).compare(&number(b));
    assert_eq!(compare("integer:2", "decimal:2.0"), Some(Ordering::Equal));
    assert_eq!(compare("decimal:0.1", "double:0.1"), Some(Ordering::Equal));
    assert_eq!(compare("float:0.1", "double:0.1"), Some(Ordering::Greater));
    assert_eq!(compare("double:0", "double:-0"), Some(Ordering::Equal));
    assert_eq!(compare("double:NaN", "double:NaN"), None);
    assert_eq!(compare("integer:-3", "decimal:-2.9"), Some(Ordering::Less));
}
#[test]
fn casts_keep_the_exact_value() {
    let exact = "0.1000000000000000055511151231257827021181583404541015625";
    let decimal = number("double:0.1").as_decimal().unwrap();
    assert_eq!(text(&decimal), format!("decimal:{exact}"));
    assert_eq!(
        text(&number("double:-2.9e0").as_integer().unwrap()),
        "integer:-2"
    );
    assert_eq!(
        text(&number("double:1e20").as_integer().unwrap()),
        "integer:100000000000000000000"
    );
    assert!(number("double:INF").as_integer().is_none());
    assert!(number("float:NaN").as_decimal().is_none());
}
