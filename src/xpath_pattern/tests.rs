use super::{Edition, PatternError, PatternOptions, PatternProblem as Problem, XPathPattern};

fn matches(pattern: &str, flags: &str, text: &str) -> bool {
    let read = XPathPattern::try_new(pattern, flags);
    read.unwrap_or_else(|error| panic!("{pattern}: {error}"))
        .matches(text)
        .unwrap()
}
fn all(pattern: &str, flags: &str, right: &[&str], wrong: &[&str]) {
    for text in right {
        assert!(matches(pattern, flags, text), "{pattern} {flags} {text:?}");
    }
    for text in wrong {
        assert!(!matches(pattern, flags, text), "{pattern} {flags} {text:?}");
    }
}
fn problem(pattern: &str) -> Problem {
    match XPathPattern::try_new(pattern, "") {
        Err(PatternError::Invalid(invalid)) => invalid.problem().clone(),
        other => panic!("{pattern}: {other:?}"),
    }
}

#[test]
fn a_pattern_matches_anywhere_unless_it_is_anchored() {
    all("b", "", &["abc"], &["ac"]);
    all("^b", "", &["bc"], &["abc"]);
    all(
        r"^[A-Z]{2}\d{4,}$",
        "",
        &["NL12345"],
        &["NL123", "NL1234\n"],
    );
    all("^(?:a|bc)+?$", "", &["abca"], &["ab"]);
    all("^(a|)$|^*x", "", &["", "a", "yx"], &["b"]);
}

#[test]
fn a_subtraction_is_no_union() {
    all("^[a-z-[aeiou]]+$", "", &["xyz"], &["xaz"]);
    all("^[^0-9-[a]]$", "", &["b"], &["a", "1"]);
    all("^[a-z-[b-y-[m]]]+$", "", &["amz"], &["b"]);
}

#[test]
fn operators_of_other_languages_are_plain_characters() {
    all("^[a&&b]$", "", &["a", "&", "b"], &["c"]);
    all("^[a~~#-]$", "", &["a", "~", "-", "#"], &["b"]);
    all("^#a$", "", &["#a"], &["a"]);
    all("^[{(*.^]$", "", &["{", "(", "*", ".", "^"], &["a"]);
}

#[test]
fn hyphens_in_a_class() {
    for pattern in ["^[-a]$", "^[a-]$", r"^[a\-z]$", r"^[\d-]$", "^[^b-]$|^-$"] {
        all(pattern, "", &["-"], &["b"]);
    }
    all("^[a--[b]]$", "", &["a", "-"], &["b"]);
    all("^[a-c-e]$", "", &["b", "-", "e"], &["d"]);
    all(r"^[\d-z]$", "", &["1", "-", "z"], &["a"]);
    for pattern in [r"[a-\d]", "[z-a]", "[--z]", "[+--]", "[a--]"] {
        assert_eq!(problem(pattern), Problem::Range, "{pattern}");
    }
}

#[test]
fn named_sets_are_those_of_xpath() {
    all(r"^\w$", "", &["é", "+", "€"], &["_", "-", " "]);
    all(r"^\d$", "", &["٣"], &["²"]);
    all(r"^\s$", "", &[" ", "\r"], &["\u{a0}", "\u{b}"]);
    all(r"^\i\c*$", "", &["a-b.c", "_:1"], &["1a"]);
    all(r"^[\p{Lu}\s]+$", "", &["A B"], &["a"]);
    all(r"^\P{L}$", "", &["1"], &["a"]);
    all(r"^[^\W\d]$", "", &["a"], &["1", "_"]);
}

#[test]
fn blocks_have_their_names_without_spaces() {
    all(r"^\p{IsBasicLatin}+$", "", &["abc~"], &["é"]);
    all(r"^\P{IsBasicLatin}$", "", &["é"], &["a"]);
    all(
        r"^[\p{IsLatin-1Supplement}a-[é]]$",
        "",
        &["a", "è"],
        &["é", "b"],
    );
    // Names of Unicode 3.1.
    all(r"^\p{IsGreek}$", "", &["α"], &["a"]);
    all(
        r"^\p{IsPrivateUse}$",
        "",
        &["\u{e000}", "\u{10fffd}"],
        &["a"],
    );
    // Half characters are no characters.
    all(r"^\P{IsHighSurrogates}$", "", &["a"], &[""]);
    all(r"\p{IsHighSurrogates}", "", &[], &["a"]);
    assert_eq!(
        problem(r"\p{Isbasiclatin}"),
        Problem::UnknownBlock("basiclatin".into())
    );
}

#[test]
fn a_dot_and_the_end_of_a_line() {
    all("^a.b$", "", &["a-b"], &["a\nb", "a\rb"]);
    all("^a.b$", "s", &["a\nb", "a\rb"], &[]);
    let earlier = PatternOptions::new().edition(Edition::V20);
    let pattern = earlier.read("^a.b$", "").unwrap();
    assert_eq!(pattern.matches("a\rb"), Ok(true));
    assert_eq!(pattern.matches("a\nb"), Ok(false));
    let PatternError::Invalid(invalid) = earlier.read("a", "q").unwrap_err() else {
        panic!("the flag came with XPath 3.0")
    };
    assert_eq!(invalid.problem(), &Problem::UnknownFlag('q'));
}

#[test]
fn flags_change_the_match() {
    all("^b$", "m", &["a\nb", "b\na"], &["ab"]);
    all("^b$", "", &[], &["a\nb"]);
    // A line end at the end of the text starts no line.
    all("^$", "m", &["", "\n", "a\n\n", "\na"], &["a\n", "a"]);
    all(r"^\s*$", "m", &["a\n \nb"], &["a\n", "a\nb\n"]);
    all("a$", "m", &["a\n", "a"], &["ab\n"]);
    all("^a b [ ] $", "x", &["ab "], &["ab"]);
    all(r"^a\ d{2, 3}(  ?: \p{ L u})$", "x", &["a12B"], &["a1B"]);
    all("a.b", "q", &["xa.b"], &["acb"]);
    all("A. (", "qimsx", &["xa. ("], &["a.("]);
    let error = XPathPattern::try_new("a", "g").unwrap_err();
    assert_eq!(error.to_string(), "'g' is no flag of XPath");
}

#[test]
fn a_start_of_a_line_after_the_last_line_end() {
    all(r"a\n^", "m", &["a\nb", "a\n\n"], &["a\n"]);
    all(r"\n^", "m", &["\né", "\n-", "\n\r"], &["\n", "é\n"]);
    all(r"\n^$", "m", &["\n\n"], &["\n", "a\n", "\na"]);
    all("^", "m", &["", "\n", "a\n"], &[]);
    let pattern = XPathPattern::try_new(r"\n^", "m").unwrap();
    assert_eq!(pattern.replace("a\né\n", "-"), Ok("a-é\n".to_owned()));
    // Without a line at the end, the match starts later.
    let pattern = XPathPattern::try_new(r"a\n^|\n", "m").unwrap();
    assert_eq!(pattern.replace("a\na\n", "-"), Ok("-a-".to_owned()));
}

/// The matcher that can look ahead does so, and the other one has to find the same.
#[test]
#[cfg(feature = "xpath-back-references")]
fn lines_are_the_same_for_both_matchers() {
    let parts = [
        "^",
        "$",
        "a",
        "é",
        r"\n",
        r"\s",
        "^?",
        "(^|a)",
        "(a|^)",
        r"\n*",
        r"\n*?",
        r"([\s\S]*?)",
        "|",
    ];
    let of = |parts: &[&str], length: u32| {
        let all = (0..=length).flat_map(|length| {
            let count = parts.len().pow(length);
            (0..count).map(move |number| (length, number))
        });
        let text = |(length, mut number): (u32, usize)| {
            let mut text = String::new();
            for _ in 0..length {
                text.push_str(parts[number % parts.len()]);
                number /= parts.len();
            }
            text
        };
        all.map(text).collect::<Vec<_>>()
    };
    let texts = of(&["a", "é", "\n"], 3);
    for pattern in of(&parts, 3) {
        // `()\1` matches the empty text, and only this matcher can compare with a group.
        let linear = XPathPattern::try_new(&pattern, "m").unwrap();
        let other = XPathPattern::try_new(&format!(r"()\1(?:{pattern})"), "m").unwrap();
        for text in &texts {
            let found = [&linear, &other].map(|one| one.matches(text).unwrap());
            assert_eq!(found[0], found[1], "{pattern} {text:?}");
            let places = |one: &XPathPattern| {
                let mut all = Vec::new();
                one.matcher.each(text, |found| all.push(found)).unwrap();
                all
            };
            let mut others = places(&other);
            for found in &mut others {
                found.remove(1);
            }
            assert_eq!(places(&linear), others, "{pattern} {text:?}");
        }
    }
}

#[test]
fn only_characters_and_ranges_ignore_case() {
    all("^aé$", "i", &["AÉ", "aé"], &["bé"]);
    // The Kelvin sign has a small k.
    all("^[A-Z]$", "i", &["a", "Z", "\u{212a}", "\u{131}"], &["İ"]);
    all(r"^\p{Lu}$", "i", &["A"], &["a"]);
    all(r"^[\p{Lu}b]$", "i", &["A", "b", "B"], &["a"]);
    all("^[^Q]$", "i", &["a"], &["q", "Q"]);
    all("^[A-Z-[IO]]$", "i", &["a", "B"], &["i", "O"]);
    all("^[A-Z-[io]]$", "i", &["a", "B"], &["i", "O"]);
}

#[test]
#[cfg(feature = "xpath-back-references")]
fn a_back_reference_has_what_the_group_matched() {
    all(r#"^(['"])a\1$"#, "", &["'a'", "\"a\""], &["'a\"", "'a"]);
    all(r"^(a)(b)\11$", "", &["aba1"], &["abaa", "ab11"]);
    all(
        r"^(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)\11$",
        "",
        &["abcdefghijkk"],
        &["abcdefghijka1"],
    );
    all(r"^(?:a)(b)\1{2}$", "", &["abbb"], &["abb", "aba"]);
    // XPath gives the empty text for a group that matched nothing.
    all(r"^(?:(a)|b)\1$", "", &["aa", "b"], &["a", "bb"]);
    all(r"^([md])[aeiou]\1$", "i", &["Mum", "DUD"], &["Mud"]);
    all(r"^(a) \1$", "x", &["aa"], &["a a"]);
    all(r"(a)\1\n^", "m", &["aa\nb"], &["aa\n"]);
    all(r"^(a?)\1$", "m", &["", "aa\n", "b\n\n"], &["b\n"]);
}

#[test]
fn a_back_reference_needs_a_complete_group() {
    for pattern in [r"\1(a)", r"(a\1)", r"(a)\2", r"(?:a)\1"] {
        assert_eq!(problem(pattern), Problem::NoSuchGroup, "{pattern}");
    }
    assert_eq!(problem(r"(a)[\1]"), Problem::UnknownEscape('1'));
    assert_eq!(problem(r"(a)\0"), Problem::UnknownEscape('0'));
    let read = PatternOptions::new().only_linear().read(r"(a)\1", "");
    assert_eq!(read.unwrap_err(), PatternError::BackReference);
}

#[test]
fn no_pattern_runs_forever() {
    let text = format!("{}!", "a".repeat(5000));
    all("^(a+)+$", "", &[], &[&text]);
    #[cfg(feature = "xpath-back-references")]
    {
        let pattern = XPathPattern::try_new(r"^(a|a)*\1$", "").unwrap();
        let error = pattern.matches(&text[4960..]).unwrap_err();
        assert_eq!(error, super::MatchError::TooManySteps);
        let error = pattern.replace(&text[4960..], "").unwrap_err();
        assert_eq!(error, super::ReplaceError::MatchesNothing);
    }
}

#[test]
fn what_xpath_does_not_have_is_refused() {
    for (pattern, expected) in [
        ("(?i)a", Problem::GroupExtension),
        ("a(?=b)", Problem::GroupExtension),
        ("(?P<n>a)", Problem::GroupExtension),
        (r"\bword", Problem::UnknownEscape('b')),
        (r"\/", Problem::UnknownEscape('/')),
        (r"\p{Greek}", Problem::UnknownCategory("Greek".into())),
        (r"\pL", Problem::UnknownCategory(String::new())),
        ("a{,2}", Problem::Quantity),
        ("a{3,2}", Problem::Quantity),
        ("a{2", Problem::Quantity),
        ("a++", Problem::NothingToRepeat),
        ("a**", Problem::NothingToRepeat),
        ("a???", Problem::NothingToRepeat),
        ("a{2}{3}", Problem::NothingToRepeat),
        ("*", Problem::NothingToRepeat),
        ("(+)", Problem::NothingToRepeat),
        ("a|?", Problem::NothingToRepeat),
        ("(a", Problem::OpenGroup),
        ("a)", Problem::Unopened(')')),
        ("a]", Problem::Unopened(']')),
        ("a}", Problem::Unopened('}')),
        ("[[:alpha:]]", Problem::ClassInClass),
        ("[a-[b]c]", Problem::ClassInClass),
        ("[]", Problem::EmptyClass),
        ("[^]", Problem::EmptyClass),
        ("[a", Problem::Unfinished),
        ("a\\", Problem::Unfinished),
    ] {
        assert_eq!(problem(pattern), expected, "{pattern}");
    }
    assert_eq!(problem(&"[a-".repeat(40)), Problem::TooDeep);
}

#[test]
fn an_error_has_the_place_in_the_text() {
    for (pattern, flags, place) in [(r"ab\y", "", 3), (r"a b \y", "x", 5), (r"a\p{X}", "", 3)] {
        let error = XPathPattern::try_new(pattern, flags).unwrap_err();
        let PatternError::Invalid(invalid) = &error else {
            panic!("{pattern}")
        };
        assert_eq!(invalid.at(), Some(place), "{pattern}");
        assert!(
            error
                .to_string()
                .ends_with(&format!("(character {})", place + 1))
        );
    }
}

#[test]
fn a_valid_pattern_can_be_too_large() {
    for pattern in ["(?:(?:a{1000}){1000}){1000}", "a{99999999999}"] {
        let error = XPathPattern::try_new(pattern, "").unwrap_err();
        assert_eq!(error, PatternError::TooLarge, "{pattern}");
    }
}

#[test]
fn harmless_deviations_are_an_option() {
    let options = PatternOptions::new().allow_harmless_deviations();
    let pattern = options.read(r"^https?:\/\/[\w\@]+$", "").unwrap();
    assert_eq!(pattern.matches("https://a@b"), Ok(true));
    let pattern = options.read(r"^{{1}a]{2}}$", "");
    assert!(pattern.is_err(), "a brace still starts a quantity");
    let pattern = options.read(r"^\{a]{2}}+$", "i").unwrap();
    assert_eq!(pattern.matches("{A]]}}"), Ok(true));
    assert_eq!(pattern.matches("{A]}"), Ok(false));
    // These mean something else in other languages.
    for pattern in [
        r"\b", "a++", "a{2}{3}", r"[a-\d]", "[--z]", "[a]b]c)", "a{2",
    ] {
        assert!(options.read(pattern, "").is_err(), "{pattern}");
    }
}

#[test]
fn a_replacement_has_groups() {
    use super::ReplaceError::{MatchesNothing, Replacement};
    let replace = |text: &str, pattern: &str, flags: &str, replacement: &str| {
        let read = XPathPattern::try_new(pattern, flags).unwrap();
        read.replace(text, replacement)
    };
    // The examples of fn:replace.
    for (text, pattern, replacement, expected) in [
        ("abracadabra", "bra", "*", "a*cada*"),
        ("abracadabra", "a.*a", "*", "*"),
        ("abracadabra", "a.*?a", "*", "*c*bra"),
        ("abracadabra", "a", "", "brcdbr"),
        ("abracadabra", "a(.)", "a$1$1", "abbraccaddabbra"),
        ("AAAA", "A+", "b", "b"),
        ("AAAA", "A+?", "b", "bbbb"),
        ("darted", "^(.*?)d(.*)$", "$1c$2", "carted"),
        ("abcd", "(ab)|(a)", "[1=$1][2=$2]", "[1=ab][2=]cd"),
        ("abc", "(b)", "<$0$12$2$01>", "a<bb2b>c"),
        ("abc", "b", r"\$\\", r"a$\c"),
    ] {
        assert_eq!(
            replace(text, pattern, "", replacement).unwrap(),
            expected,
            "{pattern}"
        );
    }
    assert_eq!(replace(r"a\b\c", r"\", "q", r"\\").unwrap(), r"a\\b\\c");
    assert_eq!(replace("a/b/c", "/", "q", "$").unwrap(), "a$b$c");
    assert_eq!(replace("abracadabra", ".*?", "", "$1"), Err(MatchesNothing));
    for replacement in ["$", "$a", r"\", r"\1"] {
        assert_eq!(
            replace("a", "a", "", replacement),
            Err(Replacement),
            "{replacement}"
        );
    }
    #[cfg(feature = "xpath-back-references")]
    assert_eq!(replace("xaabbc", r"(.)\1", "", "$1").unwrap(), "xabc");
}
