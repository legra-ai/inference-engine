use super::TermOrder;
use crate::shacl::OrderedValue;
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use std::cmp::Ordering;

/// Values whose order SPARQL or XML Schema fixes, some of them equal.
const VALUES: [(&str, &[&str]); 12] = [
    (
        "decimal",
        &[
            "-100", "-20.5", "-20.45", "-0.01", "0", "-0.0", "0.001", "0.1", "0.10", "9", "10",
            "1000",
        ],
    ),
    (
        "integer",
        &["-3", "0", "3", "9", "10", "12345678901234567890", "012"],
    ),
    ("byte", &["-7", "7"]),
    (
        "double",
        &[
            "-INF", "-1e300", "-0.5", "0", "1e-300", "0.1", "9.5", "1e300", "INF",
        ],
    ),
    ("float", &["-INF", "0.1", "16777216", "3e38", "INF"]),
    ("string", &["", "a", "a b", "ab", "b", "é", "漢", "10", "9"]),
    ("boolean", &["false", "true", "0", "1"]),
    (
        "dateTime",
        &[
            "-0044-03-15T12:00:00Z",
            "0001-01-01T00:00:00Z",
            "1999-12-31T24:00:00Z",
            "2000-01-01T00:00:00Z",
            "2000-01-01T00:00:00.5Z",
            "2000-02-29T12:00:00+14:00",
            "2000-02-28T23:00:00-05:00",
            "2000-03-01T00:00:00",
            "2000-03-01T12:00:00Z",
            "2000-02-28T00:00:00",
            "12000-01-01T00:00:00Z",
        ],
    ),
    (
        "date",
        &[
            "2000-02-29",
            "2000-03-01",
            "2000-03-01Z",
            "1900-02-28Z",
            "1900-03-01Z",
        ],
    ),
    (
        "time",
        // 24:00:00 is the start of the same day, as a time has no next day.
        &[
            "00:00:00",
            "24:00:00",
            "00:00:00.5",
            "00:00:00Z",
            "24:00:00Z",
            "24:00:00.0Z",
            "00:00:01Z",
            "24:00:00+01:00",
            "00:00:01+01:00",
            "24:00:00-05:00",
            "12:30:00.25Z",
            "12:30:01+01:00",
            "23:59:59",
            "23:59:59Z",
            "23:59:59-05:00",
        ],
    ),
    ("gYear", &["-0002", "0010", "1999Z", "2000+01:00"]),
    (
        "duration",
        &[
            "P1M", "P1Y", "PT0S", "PT1.5S", "-P1D", "P1DT2H", "-P2M", "P1M1D",
        ],
    ),
];

#[test]
fn the_order_of_terms_is_that_of_their_values() {
    let mut terms = Vec::new();
    for (datatype, values) in VALUES {
        for value in values {
            let iri = format!("http://www.w3.org/2001/XMLSchema#{datatype}");
            let iri = Iri::parse_owned(iri).unwrap();
            terms.push(Literal::typed((*value).to_owned(), iri).unwrap());
        }
    }
    let mut decided = 0;
    for a in &terms {
        for b in &terms {
            let values = [a, b].map(|literal| OrderedValue::of(&literal.as_ref()).unwrap());
            let orders = [a, b].map(|literal| TermOrder::of(&Term::Literal(literal.clone())));
            assert_eq!(orders[0] == orders[1], a == b, "{a:?} {b:?}");
            // Numbers of two types are compared after a conversion, which can make them equal.
            let order = values[0].compare(&values[1]);
            if let Some(order) = order.filter(|order| *order != Ordering::Equal) {
                assert_eq!(orders[0].cmp(&orders[1]), order, "{a:?} {b:?}");
                decided += 1;
            }
        }
    }
    assert!(decided > 1000, "{decided}");
}
#[test]
fn months_of_one_year_are_in_order() {
    for (datatype, values) in [
        (
            "gYearMonth",
            &["1999-12", "2000-01", "2000-02", "2000-11"][..],
        ),
        ("gMonth", &["--01", "--02", "--12"]),
        ("gDay", &["---01", "---09", "---31"]),
        ("gMonthDay", &["--01-31", "--02-29", "--03-01", "--12-31"]),
    ] {
        let order = |value: &&str| {
            let iri = format!("http://www.w3.org/2001/XMLSchema#{datatype}");
            let iri = Iri::parse_owned(iri).unwrap();
            let literal = Literal::typed((*value).to_owned(), iri).unwrap();
            assert!(OrderedValue::of(&literal.as_ref()).is_some(), "{value}");
            TermOrder::of(&Term::Literal(literal))
        };
        assert!(values.iter().map(order).is_sorted(), "{datatype}");
    }
}
