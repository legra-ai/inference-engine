use super::{PatternError, PatternProblem, TextPattern};

fn matches(pattern: &str, flags: &str, text: &str) -> bool {
    TextPattern::try_new(pattern, flags).unwrap().matches(text)
}

#[test]
fn a_category_does_not_ignore_case() {
    assert!(matches(r"^\p{Lu}b$", "i", "AB"));
    assert!(!matches(r"^\p{Lu}b$", "i", "ab"));
}

#[test]
fn what_xpath_does_not_have_is_refused() {
    for pattern in ["a++", "a**", "a{2}{3}"] {
        let Err(PatternError::Invalid(invalid)) = TextPattern::try_new(pattern, "") else {
            panic!("{pattern}")
        };
        assert_eq!(invalid.problem(), &PatternProblem::NothingToRepeat);
    }
    assert!(TextPattern::try_new("a]", "").is_err());
}

#[test]
fn a_needless_escape_is_accepted() {
    assert!(matches(
        r"^https?:\/\/\S+\@\S+$",
        "",
        "https://a@example.org"
    ));
}

#[test]
fn a_back_reference_is_refused_as_its_time_has_no_bound() {
    let error = TextPattern::try_new(r"(a)\1", "").unwrap_err();
    assert_eq!(error, PatternError::BackReference);
}
