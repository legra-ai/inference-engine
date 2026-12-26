//! Lists that are longer than those of the random graphs.
use super::check;
use std::{collections::BTreeSet, fmt::Write as _};

/// A list of `length` numbers with a name for each cell. Its last cell is followed by `end`.
fn list(name: &str, length: usize, member: impl Fn(usize) -> String, end: &str) -> String {
    let mut turtle = format!(":x :p :{name}0 .\n");
    for cell in 0..length {
        let next = match cell + 1 {
            next if next == length => end.to_owned(),
            next => format!(":{name}{next}"),
        };
        let member = member(cell);
        writeln!(
            turtle,
            ":{name}{cell} rdf:first {member} ; rdf:rest {next} ."
        )
        .unwrap();
    }
    turtle
}

#[tokio::test]
async fn long_lists_are_read_to_their_end() {
    const LENGTH: usize = 5_000;
    let number = |cell: usize| cell.to_string();
    let data = [
        list("good", LENGTH, number, "()"),
        // The last member is the first one again.
        list(
            "twice",
            LENGTH,
            |cell| (cell % (LENGTH - 1)).to_string(),
            "()",
        ),
        // All members are equal.
        list("same", LENGTH, |_| "7".to_owned(), "()"),
        list(
            "other",
            LENGTH,
            |cell| match cell {
                4_321 => ":iri".to_owned(),
                cell => cell.to_string(),
            },
            "()",
        ),
        list("open", LENGTH, number, ":nothing"),
        list("circle", LENGTH, number, ":circle77"),
    ]
    .concat();
    let malformed = ["open", "circle"];
    for (constraint, wrong) in [
        ("sh:minListLength 5000", &[][..]),
        ("sh:minListLength 5001", &["good", "twice", "same", "other"]),
        ("sh:maxListLength 4999", &["good", "twice", "same", "other"]),
        ("sh:maxListLength 5000", &[]),
        ("sh:uniqueMembers true", &["twice", "same"]),
        ("sh:uniqueMembers false", &[]),
        ("sh:memberShape [ sh:nodeKind sh:Literal ]", &["other"]),
        (
            "sh:memberShape [ sh:minCount 1 ; sh:path :q ; sh:deactivated true ]",
            &[],
        ),
    ] {
        let shape = format!(":S sh:targetNode :x ; sh:path :p ; {constraint} .");
        let expected = malformed.iter().chain(wrong);
        let expected: BTreeSet<_> = expected.map(|name| format!("<x> <{name}0>")).collect();
        let found: BTreeSet<_> = check(&shape, &data).await.into_iter().collect();
        assert_eq!(found, expected, "{constraint}");
    }
}

#[tokio::test]
async fn no_list_is_complete_if_nil_has_a_member() {
    let shape = ":S sh:targetNode :x ; sh:path :p ; sh:maxListLength 2 .";
    let data = ":x :p (), ( 1 ) .";
    assert!(check(shape, data).await.is_empty());
    let data = format!("{data} rdf:nil rdf:first 1 .");
    assert_eq!(check(shape, &data).await.len(), 2);
}
