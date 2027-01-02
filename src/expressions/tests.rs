//! Expressions as SPARQL has them, through the parser and the translation.
use super::{Evaluator, Expression, Translator};
use crate::{
    reasoning::RuleConstant,
    sparql_rl::{ParseOptions, RuleLimits, RuleSet},
    sparql_syntax::LiteralText,
};
use datalog_structural_model::{Literal, Term as DatalogTerm};
use iri_rfc3987::Iri;
use oxigraph::{
    sparql::{QueryResults, SparqlEvaluator},
    store::Store,
};
use rdf_structural_model::{Subject, Term, Triple};
use std::convert::Infallible;

fn term(constant: &RuleConstant) -> Term {
    match constant {
        RuleConstant::Iri(iri) => Term::Iri(Iri::parse(iri.as_str()).unwrap().to_owned()),
        RuleConstant::Literal(literal) => Term::Literal(literal.clone()),
        RuleConstant::Triple(parts) => {
            let [subject, predicate, object] = parts.each_ref().map(term);
            let (Term::Iri(subject), Term::Iri(predicate)) = (subject, predicate) else {
                panic!("tests have IRIs there");
            };
            Term::Triple(Box::new(Triple::new(
                Subject::Iri(subject),
                predicate,
                object,
            )))
        }
        RuleConstant::BlankNode(_) => panic!("no expression can have a blank node"),
    }
}
fn shown(term: &Term) -> String {
    match term {
        Term::Iri(iri) => format!("<{}>", iri.as_str()),
        Term::Literal(literal) => short(LiteralText(literal).to_string()),
        _ => panic!("no test shows this"),
    }
}
/// A term in N-Triples, with a short name for a datatype of XML Schema.
fn short(text: String) -> String {
    match text.split_once("^^<http://www.w3.org/2001/XMLSchema#") {
        Some((text, datatype)) => {
            format!(
                "{}:{}",
                datatype.trim_end_matches('>'),
                text.trim_matches('"')
            )
        }
        None => text,
    }
}
/// The value that another SPARQL engine has for an expression, or `none`.
fn reference(expression: &str) -> String {
    let query = format!(
        "PREFIX : <http://e/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
         SELECT ({expression} AS ?v) {{}}"
    );
    let parsed = SparqlEvaluator::new().parse_query(&query);
    let parsed = parsed.unwrap_or_else(|error| panic!("{expression}: {error}"));
    let store = Store::new().unwrap();
    let QueryResults::Solutions(mut found) = parsed.on_store(&store).execute().unwrap() else {
        panic!("a SELECT")
    };
    let solution = found.next().unwrap().unwrap();
    let value = solution.get("v");
    value.map_or_else(|| "none".to_owned(), |term| short(term.to_string()))
}
/// An expression of SPARQL as the engine calculates it.
fn translated(expression: &str) -> Expression<Term> {
    let text = format!(
        "PREFIX : <http://e/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
         RULE {{ :s :p ?v }} WHERE {{ :s :q :o SET(?v := {expression}) }}"
    );
    let limits = RuleLimits::standard();
    let rules = RuleSet::parse(&text, &ParseOptions::default(), &limits);
    let rules = rules.unwrap_or_else(|error| panic!("{expression}: {error}"));
    let lowered = rules.check(&limits).unwrap().lower(&limits).unwrap();
    let rule = &lowered.layers()[0].once.program().rules[0];
    let bound = rule.body.iter().find_map(|part| match part {
        Literal::Bind { expr, .. } => Some(expr),
        _ => None,
    });
    let mut translator = Translator(|operand: &DatalogTerm| {
        let constant = match operand {
            DatalogTerm::Constant(symbol) => RuleConstant::of(symbol).unwrap(),
            DatalogTerm::TripleTerm(atom) => RuleConstant::quoted(atom).unwrap().unwrap(),
            _ => panic!("no test has a variable"),
        };
        Ok::<_, Infallible>(term(&constant))
    });
    let translated = translator.value(bound.unwrap());
    translated.unwrap_or_else(|_| panic!("{expression} is not supported"))
}
/// The value of an expression of SPARQL, or `none`.
fn value(expression: &str) -> String {
    let translated = translated(expression);
    let found = Evaluator::default().value(&translated, &|term| {
        // The operands live as long as the test.
        Some(Box::leak(Box::new(term.clone())))
    });
    found.map_or_else(|| "none".to_owned(), |term| shown(&term))
}
#[track_caller]
fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|(expression, expected)| (expression, value(expression), expected))
        .filter(|(_, found, expected)| found != *expected)
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
const TRUE: &str = "boolean:true";
const FALSE: &str = "boolean:false";
const NONE: &str = "none";

#[test]
fn a_condition_can_do_without_a_part_that_has_no_value() {
    check(&[
        ("1/0 = 1 || true", TRUE),
        ("true || 1/0 = 1", TRUE),
        ("1/0 = 1 || false", NONE),
        ("1/0 = 1 && false", FALSE),
        ("false && 1/0 = 1", FALSE),
        ("1/0 = 1 && true", NONE),
        ("!(1/0 = 1)", NONE),
        ("1 IN (1/0, 1.0)", TRUE),
        ("2 IN (1/0, 1)", NONE),
        ("2 IN ()", FALSE),
        ("1/0 IN ()", FALSE),
        ("2 NOT IN (1, 3)", TRUE),
        ("IF(true, 1, 1/0)", "integer:1"),
        ("IF(1/0, 1, 2)", NONE),
        ("IF('', 1, 2)", "integer:2"),
    ]);
}
#[test]
fn a_value_can_be_a_condition() {
    check(&[
        ("!''", TRUE),
        ("!'a'", FALSE),
        ("!0.0", TRUE),
        ("!'NaN'^^xsd:double", TRUE),
        ("!7", FALSE),
        ("!'a'@en", NONE),
        ("!:iri", NONE),
        ("!'abc'^^xsd:integer", NONE),
        ("!'1'^^xsd:boolean", FALSE),
    ]);
}
#[test]
fn equality_is_about_values() {
    check(&[
        ("1 = 1.0", TRUE),
        ("1 = 1e0", TRUE),
        ("1 != 2", TRUE),
        ("'NaN'^^xsd:double = 'NaN'^^xsd:double", FALSE),
        ("'a' = 'a'", TRUE),
        ("'a' = 'b'", FALSE),
        ("'a' = 'a'@en", FALSE),
        ("'a'@en = 'a'@EN", TRUE),
        ("'a' = 1", FALSE),
        (":a = :b", FALSE),
        (":a = 'a'", FALSE),
        ("'x'^^:unknown = 'x'^^:unknown", TRUE),
        ("'x'^^:unknown = 'y'^^:unknown", NONE),
        ("'x'^^xsd:integer = 1", NONE),
        ("'1'^^xsd:boolean = true", TRUE),
        (
            "'2020-01-01T00:00:00Z'^^xsd:dateTime = '2020-01-01T01:00:00+01:00'^^xsd:dateTime",
            TRUE,
        ),
        ("'2020-01-01'^^xsd:date = '2020'^^xsd:gYear", FALSE),
        ("'P1Y'^^xsd:duration = 'P12M'^^xsd:duration", TRUE),
        ("<<( :a :b 1 )>> = <<( :a :b 1.0 )>>", TRUE),
        ("<<( :a :b 1 )>> = <<( :a :b 2 )>>", FALSE),
        (
            "<<( :a :b 'NaN'^^xsd:double )>> = <<( :a :b 'NaN'^^xsd:double )>>",
            TRUE,
        ),
        ("sameTerm(1, 1.0)", FALSE),
        ("sameTerm(1, 1)", TRUE),
    ]);
}
#[test]
fn order_is_about_values_of_one_kind() {
    check(&[
        ("1 < 1.5", TRUE),
        ("2 <= 2e0", TRUE),
        ("'NaN'^^xsd:double <= 'NaN'^^xsd:double", FALSE),
        ("'a' < 'b'", TRUE),
        // `false` is less than `true` (SPARQL 1.2, 17.3).
        ("false < true", TRUE),
        ("true < false", FALSE),
        ("true < true", FALSE),
        ("true > false", TRUE),
        ("false > true", FALSE),
        ("false <= true", TRUE),
        ("false <= false", TRUE),
        ("true <= false", FALSE),
        ("true >= false", TRUE),
        ("true >= '1'^^xsd:boolean", TRUE),
        ("false >= true", FALSE),
        ("false < 1", NONE),
        ("true > 'a'", NONE),
        ("'a'@en < 'b'@en", NONE),
        ("1 < 'a'", NONE),
        (":a < :b", NONE),
        ("'2020-01-01'^^xsd:date > '2019-12-31'^^xsd:date", TRUE),
        (
            "'2020-01-01T00:00:00'^^xsd:dateTime < '2020-01-01T00:00:00Z'^^xsd:dateTime",
            NONE,
        ),
    ]);
}
#[test]
fn functions_on_terms() {
    check(&[
        ("STR(:a)", "\"http://e/a\""),
        ("STR(01)", "\"01\""),
        ("LANG('a'@en)", "\"en\""),
        ("LANG('a')", "\"\""),
        ("LANG(:a)", NONE),
        ("DATATYPE(1)", "<http://www.w3.org/2001/XMLSchema#integer>"),
        (
            "DATATYPE('a'@en)",
            "<http://www.w3.org/1999/02/22-rdf-syntax-ns#langString>",
        ),
        ("IRI('http://e/x')", "<http://e/x>"),
        ("IRI(1)", NONE),
        ("STRDT('1', xsd:integer)", "integer:1"),
        ("STRDT(1, xsd:integer)", NONE),
        ("STRLANG('a', 'fr')", "\"a\"@fr"),
        ("STRLANG('a', '')", NONE),
        ("isIRI(:a)", TRUE),
        ("isLiteral(:a)", FALSE),
        ("isNumeric('x'^^xsd:integer)", FALSE),
        ("isNumeric(1.5)", TRUE),
        ("isTRIPLE(<<( :a :b 1 )>>)", TRUE),
        ("SUBJECT(<<( :a :b 1 )>>)", "<http://e/a>"),
        ("PREDICATE(<<( :a :b 1 )>>)", "<http://e/b>"),
        ("OBJECT(<<( :a :b 1 )>>)", "integer:1"),
        ("OBJECT(1)", NONE),
        ("OBJECT(TRIPLE(:a, :b, 1 + 1))", "integer:2"),
        ("OBJECT(TRIPLE(1, :b, 1))", NONE),
        ("OBJECT(TRIPLE(:a, 1, 1))", NONE),
    ]);
}
/// Arithmetic has a limit for the digits of a number. Whether a literal is a number has none.
#[test]
fn a_number_can_be_too_long_to_calculate_with() {
    let digits = "9".repeat(5_000);
    let typed = |lexical: &str, datatype: &str| format!("'{lexical}'^^xsd:{datatype}");
    for (lexical, datatype, expected) in [
        (digits.clone(), "integer", TRUE),
        (format!("-{digits}"), "negativeInteger", TRUE),
        (format!("1.{digits}"), "decimal", TRUE),
        (digits.clone(), "double", TRUE),
        ("NaN".to_owned(), "double", TRUE),
        ("-INF".to_owned(), "float", TRUE),
        ("127".to_owned(), "byte", TRUE),
        ("300".to_owned(), "byte", FALSE),
        (digits.clone(), "byte", FALSE),
        (digits.clone(), "negativeInteger", FALSE),
        (format!("{digits}x"), "integer", FALSE),
        (format!("1.{digits}"), "integer", FALSE),
        (format!(" {digits}"), "integer", FALSE),
        (String::new(), "decimal", FALSE),
        ("nan".to_owned(), "double", FALSE),
        (digits.clone(), "string", FALSE),
        (digits.clone(), "gYear", FALSE),
    ] {
        let question = format!("isNumeric({})", typed(&lexical, datatype));
        let start: String = lexical.chars().take(10).collect();
        assert_eq!(value(&question), expected, "{start} {datatype}");
    }
    let sum = format!("{} + 1", typed(&digits, "integer"));
    assert_eq!(value(&sum), NONE);
}
/// SPARQL 1.2, 17.4.3.11.
#[test]
fn languages_match_ranges() {
    let cases = [
        ("langMatches('', '*')", FALSE),
        ("langMatches('en', '')", FALSE),
        ("langMatches('en', '*')", TRUE),
        ("langMatches('en-GB', 'en')", TRUE),
        ("langMatches('en', 'en-GB')", FALSE),
        ("langMatches('eng', 'en')", FALSE),
        ("langMatches('en-GB', 'EN')", TRUE),
        ("langMatches('EN-gb', 'en-GB')", TRUE),
        ("langMatches('en'@en, 'en')", NONE),
        ("langMatches(:en, 'en')", NONE),
    ];
    check(&cases);
    for (expression, expected) in cases {
        assert_eq!(reference(expression), expected, "{expression}");
    }
    // "If language-tag, language-range, or both are empty [...], the function returns false."
    // The other engine says that nothing matches nothing.
    check(&[("langMatches('', '')", FALSE)]);
}
/// A run learns from this that a rule can make a boolean.
#[test]
fn questions_about_languages_are_conditions() {
    for call in ["hasLANG('a')", "hasLANGDIR('a')", "langMatches('a', 'a')"] {
        let call = translated(call);
        assert!(call.is_condition(), "{call:?}");
        assert_eq!(call.datatypes().collect::<Vec<_>>(), ["boolean"]);
    }
    let call = translated("LANGDIR('a')");
    assert!(!call.is_condition());
    assert_eq!(call.datatypes().count(), 0);
}
/// The examples of SPARQL 1.2, 17.4.2, and more.
#[test]
fn functions_on_languages_and_directions() {
    let datatype = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#dirLangString>";
    let cases = [
        ("LANG('a'@en--ltr)", "\"en\""),
        ("LANGDIR('a'@en--ltr)", "\"ltr\""),
        ("LANGDIR('a'@ar--rtl)", "\"rtl\""),
        ("LANGDIR('a'@en)", "\"\""),
        ("LANGDIR('a')", "\"\""),
        ("LANGDIR(1)", "\"\""),
        ("LANGDIR(:a)", NONE),
        ("LANGDIR(<<( :a :b 'a'@en--ltr )>>)", NONE),
        ("LANGDIR(1/0)", NONE),
        ("hasLANG('a'@en)", TRUE),
        ("hasLANG('a'@en--ltr)", TRUE),
        ("hasLANG('a')", FALSE),
        ("hasLANG(1)", FALSE),
        ("hasLANG(:a)", FALSE),
        ("hasLANG(<<( :a :b 'a'@en )>>)", FALSE),
        ("hasLANG(1/0)", NONE),
        ("hasLANGDIR('a'@ar--rtl)", TRUE),
        ("hasLANGDIR('a'@en)", FALSE),
        ("hasLANGDIR('a')", FALSE),
        ("hasLANGDIR(1)", FALSE),
        ("hasLANGDIR(:a)", FALSE),
        ("hasLANGDIR(<<( :a :b 'a'@en--ltr )>>)", FALSE),
        ("hasLANGDIR(1/0)", NONE),
        ("STRLANGDIR('a', 'en', 'ltr')", "\"a\"@en--ltr"),
        ("STRLANGDIR('a', 'ar', 'rtl')", "\"a\"@ar--rtl"),
        ("STRLANGDIR('a', 'EN', 'ltr')", "\"a\"@en--ltr"),
        ("STRLANGDIR('', 'en', 'ltr')", "\"\"@en--ltr"),
        ("STRLANGDIR('a', 'en', 'LTR')", NONE),
        ("STRLANGDIR('a', 'en', 'Rtl')", NONE),
        ("STRLANGDIR('a', 'en', 'auto')", NONE),
        ("STRLANGDIR('a', 'en', '')", NONE),
        ("STRLANGDIR('a', '', 'ltr')", NONE),
        ("STRLANGDIR('a', 'e n', 'ltr')", NONE),
        ("STRLANGDIR(1, 'en', 'ltr')", NONE),
        ("STRLANGDIR(:a, 'en', 'ltr')", NONE),
        ("STRLANGDIR('a'@en, 'en', 'ltr')", NONE),
        ("STRLANGDIR('a', 'en'@en, 'ltr')", NONE),
        ("STRLANGDIR('a', 'en', 'ltr'@en)", NONE),
        ("DATATYPE(STRLANGDIR('a', 'en', 'ltr'))", datatype),
        ("LANGDIR(STRLANGDIR('a', 'en', 'rtl'))", "\"rtl\""),
        ("hasLANGDIR(STRLANG('a', 'en'))", FALSE),
    ];
    check(&cases);
    for (expression, expected) in cases {
        assert_eq!(reference(expression), expected, "{expression}");
    }
    // The case of a tag means nothing. Only `LANG` shows it.
    check(&[
        ("STRLANGDIR('a', 'EN', 'ltr') = 'a'@en--ltr", TRUE),
        ("sameTerm(STRLANGDIR('a', 'EN', 'ltr'), 'a'@en--ltr)", TRUE),
        ("LANG(STRLANGDIR('a', 'en-GB', 'ltr'))", "\"en-GB\""),
        ("STRLANGDIR('a', 'en', 'ltr') = 'a'@en--rtl", FALSE),
        ("STRLANGDIR('a', 'en', 'ltr') = 'a'@en", FALSE),
    ]);
}
#[test]
fn functions_on_numbers() {
    check(&[
        ("1/2", "decimal:0.5"),
        ("1 + 2 * 3", "integer:7"),
        ("-(1.50)", "decimal:-1.5"),
        ("ABS(-3)", "integer:3"),
        ("CEIL(1.2)", "decimal:2"),
        ("FLOOR(-1.2)", "decimal:-2"),
        ("ROUND(2.5)", "decimal:3"),
        ("ROUND(-2.5)", "decimal:-2"),
        ("ABS('a')", NONE),
        ("1 + 'a'", NONE),
    ]);
}
#[test]
fn functions_on_texts() {
    check(&[
        ("CONCAT('a', 'b')", "\"ab\""),
        ("CONCAT('a'@en, 'b'@en)", "\"ab\"@en"),
        ("CONCAT('a'@en, 'b')", "\"ab\""),
        ("CONCAT()", "\"\""),
        ("CONCAT('a', 1)", NONE),
        ("SUBSTR('foobar', 4)", "\"bar\""),
        ("SUBSTR('foobar'@en, 4, 1)", "\"b\"@en"),
        ("SUBSTR('12345', 1.5, 2.6)", "\"234\""),
        ("SUBSTR('12345', 0, 3)", "\"12\""),
        ("SUBSTR('12345', 'NaN'^^xsd:double)", "\"\""),
        ("SUBSTR('é𝒳z', 2, 1)", "\"𝒳\""),
        ("STRLEN('é𝒳z')", "integer:3"),
        ("UCASE('straße'@de)", "\"STRASSE\"@de"),
        ("LCASE('ABC')", "\"abc\""),
        ("ENCODE_FOR_URI('a b/é')", "\"a%20b%2F%C3%A9\""),
        ("CONTAINS('foobar'@en, 'bar')", TRUE),
        ("CONTAINS('foobar', 'bar'@en)", NONE),
        ("CONTAINS('foobar'@fr, 'bar'@en)", NONE),
        ("STRSTARTS('foobar', 'foo')", TRUE),
        ("STRENDS('foobar', 'foo')", FALSE),
        ("STRBEFORE('abc'@en, 'bc')", "\"a\"@en"),
        ("STRBEFORE('abc'@en, 'xyz')", "\"\""),
        ("STRBEFORE('abc'@en, '')", "\"\"@en"),
        ("STRAFTER('abc'@en, 'ab')", "\"c\"@en"),
        ("STRAFTER('abc', '')", "\"abc\""),
    ]);
}
#[test]
fn regular_expressions() {
    check(&[
        ("REGEX('Alice', '^ali', 'i')", TRUE),
        ("REGEX('Alice', '^ali')", FALSE),
        ("REGEX('a.b', '.b', 'q')", TRUE),
        ("REGEX('axb', '.b', 'q')", FALSE),
        ("REGEX(1, '1')", NONE),
        ("REPLACE('abcd'@en, 'b', 'Z')", "\"aZcd\"@en"),
        ("REPLACE('abab', '(a)(b)', '$2$1')", "\"baba\""),
        ("REPLACE('ab', '(a)', '$12')", "\"a2b\""),
        ("REPLACE('ab', 'a', '[$0]')", "\"[a]b\""),
        ("REPLACE('ab', '(x)?a', '<$1>')", "\"<>b\""),
        ("REPLACE('a', 'a', '\\\\$')", "\"$\""),
        ("REPLACE('a', 'a', '$')", NONE),
        ("REPLACE('a', 'x*', 'b')", NONE),
        ("REPLACE('a.b', '.', '$1', 'q')", "\"a$1b\""),
    ]);
}
#[test]
fn parts_of_dates() {
    let date = "'2011-01-10T14:45:13.815-05:00'^^xsd:dateTime";
    check(&[
        (&format!("YEAR({date})"), "integer:2011"),
        (&format!("MONTH({date})"), "integer:1"),
        (&format!("DAY({date})"), "integer:10"),
        (&format!("HOURS({date})"), "integer:14"),
        (&format!("MINUTES({date})"), "integer:45"),
        (&format!("SECONDS({date})"), "decimal:13.815"),
        (&format!("TZ({date})"), "\"-05:00\""),
        (&format!("TIMEZONE({date})"), "dayTimeDuration:-PT5H"),
        ("TZ('2011-01-10T14:45:13'^^xsd:dateTime)", "\"\""),
        ("TIMEZONE('2011-01-10T14:45:13'^^xsd:dateTime)", NONE),
        (
            "TIMEZONE('2011-01-10T14:45:13Z'^^xsd:dateTime)",
            "dayTimeDuration:PT0S",
        ),
        ("DAY('2024-02-28T24:00:00'^^xsd:dateTime)", "integer:29"),
        ("YEAR('2023-12-31T24:00:00'^^xsd:dateTime)", "integer:2024"),
        ("HOURS('2023-12-31T24:00:00'^^xsd:dateTime)", "integer:0"),
        ("YEAR('-0044-03-15'^^xsd:date)", "integer:-44"),
        ("HOURS('2011-01-10'^^xsd:date)", NONE),
        ("YEAR('2011'^^xsd:gYear)", NONE),
        ("YEAR('2011-02-30'^^xsd:date)", NONE),
    ]);
}
#[test]
fn casts() {
    check(&[
        ("xsd:integer('07')", "integer:7"),
        ("xsd:integer(' 7 ')", "integer:7"),
        ("xsd:integer('7.5')", NONE),
        ("xsd:integer(7.9)", "integer:7"),
        ("xsd:integer(-7.9)", "integer:-7"),
        ("xsd:integer(true)", "integer:1"),
        ("xsd:integer('INF'^^xsd:double)", NONE),
        ("xsd:integer(:a)", NONE),
        ("xsd:decimal('1.50')", "decimal:1.5"),
        ("xsd:double('1')", "double:1.0E0"),
        ("xsd:boolean('1')", TRUE),
        ("xsd:boolean(0)", FALSE),
        ("xsd:boolean('yes')", NONE),
        ("xsd:string(:a)", "\"http://e/a\""),
        ("xsd:string(01)", "\"01\""),
        (
            "xsd:dateTime('2020-01-01T00:00:00')",
            "dateTime:2020-01-01T00:00:00",
        ),
        (
            "xsd:dateTime('2020-01-01Z'^^xsd:date)",
            "dateTime:2020-01-01T00:00:00Z",
        ),
        ("xsd:dateTime('2020-01-01')", NONE),
        ("xsd:dateTime(1)", NONE),
    ]);
}
#[test]
fn a_pattern_that_never_changes_is_checked_before_a_run() {
    let call = |pattern: &str| {
        let texts = ["text", pattern].map(|text| Expression::Operand(text.to_owned()));
        Expression::Call(super::Function::Regex, texts.into())
    };
    let known = |text: &'static str| call(text).check_patterns(&|text| Some(text));
    assert!(known("a+").is_ok());
    assert!(known("(").is_err());
    assert!(call("(").check_patterns(&|_| None).is_ok());
}
