use super::{PatternProblem, TextPattern};

fn matches(pattern: &str, flags: &str, text: &str) -> bool {
    TextPattern::try_new(pattern, flags).unwrap().matches(text)
}
fn problem(pattern: &str) -> PatternProblem {
    let error = TextPattern::try_new(pattern, "").unwrap_err();
    error.problem().clone()
}

#[test]
fn a_pattern_matches_anywhere_unless_it_is_anchored() {
    assert!(matches("b", "", "abc"));
    assert!(!matches("^b", "", "abc"));
    assert!(matches(r"^[A-Z]{2}\d{4,}$", "", "NL12345"));
    assert!(!matches(r"^[A-Z]{2}\d{4,}$", "", "NL123"));
    assert!(matches("^(?:a|bc)+?$", "", "abca"));
}

#[test]
fn a_subtraction_is_no_union() {
    assert!(matches("^[a-z-[aeiou]]+$", "", "xyz"));
    assert!(!matches("^[a-z-[aeiou]]+$", "", "xaz"));
    assert!(matches("^[^0-9-[a]]$", "", "b"));
    assert!(!matches("^[^0-9-[a]]$", "", "a"));
    assert!(matches("^[a-z-[b-y-[m]]]+$", "", "amz"));
}

#[test]
fn operators_of_the_regex_crate_are_plain_characters() {
    for character in ["a", "&", "b"] {
        assert!(matches("^[a&&b]$", "", character), "{character}");
    }
    for character in ["a", "~", "-", "#"] {
        assert!(matches("^[a~~#-]$", "", character), "{character}");
    }
    assert!(matches("^#a$", "", "#a"));
}

#[test]
fn hyphens_that_make_no_range() {
    for pattern in ["^[-a]$", "^[a-]$", r"^[a\-z]$", r"^[\d-]$"] {
        assert!(matches(pattern, "", "-"), "{pattern}");
    }
    assert!(!matches(r"^[a\-z]$", "", "b"));
    assert!(matches(r"^[a-\d]$", "", "-"));
}

#[test]
fn named_sets_are_those_of_xpath() {
    assert!(!matches(r"^\w$", "", "_"));
    assert!(matches(r"^\w$", "", "é"));
    assert!(matches(r"^\d$", "", "٣"));
    assert!(!matches(r"^\s$", "", "\u{a0}"));
    assert!(matches(r"^\i\c*$", "", "a-b.c"));
    assert!(!matches(r"^\i\c*$", "", "1a"));
    assert!(matches(r"^[\p{Lu}\s]+$", "", "A B"));
    assert!(matches(r"^\P{L}$", "", "1"));
    assert!(matches(r"^https?:\/\/\S+$", "", "https://example.org"));
}

#[test]
fn a_dot_has_no_end_of_line() {
    for end in ["\n", "\r"] {
        assert!(!matches("^a.b$", "", &format!("a{end}b")));
        assert!(matches("^a.b$", "s", &format!("a{end}b")));
    }
}

#[test]
fn flags_change_the_match() {
    assert!(matches("^ab$", "i", "AB"));
    assert!(matches("^b$", "m", "a\nb"));
    assert!(!matches("^b$", "", "a\nb"));
    assert!(matches("^a b [ ] $", "x", "ab "));
    assert!(matches("a.b", "q", "xa.b"));
    assert!(!matches("a.b", "q", "acb"));
    assert!(matches("A.B", "qi", "a.b"));
    let error = TextPattern::try_new("a", "g").unwrap_err();
    assert_eq!(error.problem(), &PatternProblem::UnknownFlag('g'));
}

#[test]
fn what_xpath_does_not_have_is_refused() {
    assert_eq!(problem(r"(a)\1"), PatternProblem::BackReference);
    assert_eq!(problem("(?i)a"), PatternProblem::GroupExtension);
    assert_eq!(problem("a(?=b)"), PatternProblem::GroupExtension);
    assert_eq!(problem(r"\bword"), PatternProblem::UnknownEscape('b'));
    assert_eq!(
        problem(r"\p{Greek}"),
        PatternProblem::UnknownCategory("Greek".into())
    );
    assert_eq!(
        problem(r"\p{IsBasicLatin}"),
        PatternProblem::UnicodeBlock("IsBasicLatin".into())
    );
    assert_eq!(problem("a{,2}"), PatternProblem::Quantity);
    assert_eq!(problem("[[:alpha:]]"), PatternProblem::ClassInClass);
    assert_eq!(problem("[]"), PatternProblem::EmptyClass);
    assert_eq!(problem("[a"), PatternProblem::Unfinished);
    assert_eq!(problem("a\\"), PatternProblem::Unfinished);
    let deep = "[a-".repeat(40);
    assert_eq!(problem(&deep), PatternProblem::TooDeep);
}

#[test]
fn what_the_engine_refuses_has_a_reason() {
    for pattern in ["(a", "a)", "*", "[z-a]", "(?:(?:a{1000}){1000}){1000}"] {
        assert!(
            matches!(problem(pattern), PatternProblem::Refused(reason) if !reason.is_empty()),
            "{pattern}"
        );
    }
    let error = TextPattern::try_new(r"ab\1", "").unwrap_err();
    assert!(error.to_string().ends_with("(character 4)"), "{error}");
}
