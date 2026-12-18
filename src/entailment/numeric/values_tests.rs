use super::*;
use iri_rfc3987::Iri;
use rdf_reasoning::{
    RdfSelectedDatatype as Sd, RdfSelectedValue, RdfSelectedValueError, RdfXmlLiteralError,
    XsdDatatype as Xd,
};
use rdf_structural_model::{Literal, LiteralMetadata};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use xsd_datatypes::XsdNumericDatatype as D;
struct Reader {
    metadata: LiteralMetadata,
    bytes: Vec<u8>,
    offset: usize,
    late_error: bool,
    cancel_at_eof: bool,
    cancelled: Arc<AtomicBool>,
}
impl LiteralReader for Reader {
    type Error = io::Error;
    fn metadata(&self) -> LiteralMetadata<&str> {
        self.metadata.as_ref()
    }
    async fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.offset == self.bytes.len() {
            if self.late_error {
                return Err(io::Error::other("late payload EOF failure"));
            }
            if self.cancel_at_eof {
                self.cancelled.store(true, Ordering::Relaxed);
            }
            return Ok(0);
        }
        let n = out.len().min(1);
        out[..n].copy_from_slice(&self.bytes[self.offset..self.offset + n]);
        self.offset += n;
        Ok(n)
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}
fn reader(datatype: D, lexical: &str) -> Reader {
    iri_reader(datatype.iri(), lexical)
}
fn iri_reader(datatype: &str, lexical: &str) -> Reader {
    let literal = Literal::typed(
        String::new(),
        Iri::parse_owned(datatype.to_owned()).unwrap(),
    )
    .unwrap();
    Reader {
        metadata: literal.metadata().clone(),
        bytes: lexical.as_bytes().to_vec(),
        offset: 0,
        late_error: false,
        cancel_at_eof: false,
        cancelled: Arc::new(AtomicBool::new(false)),
    }
}
fn selected() -> LiteralRuleSelection {
    LiteralRuleSelection::new(&[Sd::Xsd(Xd::Integer), Sd::Xsd(Xd::Decimal)])
}
#[tokio::test]
async fn exact_numeric_values_compare_across_lexical_forms_and_datatypes() {
    let mut bytes = LexicalBudget {
        maximum_literal: 100,
        maximum_total: 100,
        bytes: 0,
    };
    let mut work = Work::new(1000);
    let integer = inspect(
        &mut reader(D::Integer, "+001"),
        selected(),
        Recognition::Selected,
        &mut bytes,
        &mut work,
    )
    .await
    .unwrap()
    .unwrap();
    let decimal = inspect(
        &mut reader(D::Decimal, "1.00"),
        selected(),
        Recognition::Selected,
        &mut bytes,
        &mut work,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(integer, decimal);
    assert_eq!(bytes.bytes, 8);
    let zero = inspect(
        &mut reader(D::Decimal, "-0.0"),
        selected(),
        Recognition::Selected,
        &mut bytes,
        &mut work,
    )
    .await
    .unwrap()
    .unwrap();
    let positive_zero = inspect(
        &mut reader(D::Integer, "0"),
        selected(),
        Recognition::Selected,
        &mut bytes,
        &mut work,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(zero, positive_zero);
}
#[tokio::test]
async fn invalid_numeric_lexical_forms_are_not_normalized_or_treated_as_opaque() {
    for (d, s) in [
        (D::Integer, " 1"),
        (D::Integer, "1.0"),
        (D::Decimal, "1e0"),
        (D::Decimal, "Ⅹ"),
    ] {
        assert!(matches!(
            inspect(
                &mut reader(d, s),
                selected(),
                Recognition::Selected,
                &mut LexicalBudget {
                    maximum_literal: 100,
                    maximum_total: 100,
                    bytes: 0
                },
                &mut Work::new(1000)
            )
            .await,
            Err(ValueError::Lexical(_))
        ));
    }
}
#[tokio::test]
async fn pending_values_require_successful_payload_eof_and_final_cancellation_check() {
    for cancel in [false, true] {
        let mut r = reader(D::Integer, "1");
        r.late_error = !cancel;
        r.cancel_at_eof = cancel;
        let result = inspect(
            &mut r,
            selected(),
            Recognition::Selected,
            &mut LexicalBudget {
                maximum_literal: 100,
                maximum_total: 100,
                bytes: 0,
            },
            &mut Work::new(1000),
        )
        .await;
        if cancel {
            assert!(matches!(result, Err(ValueError::Cancelled)))
        } else {
            assert!(matches!(result, Err(ValueError::Storage(_))))
        }
    }
}
#[tokio::test]
async fn aggregate_and_per_literal_and_work_limits_abort() {
    for (per, total, steps) in [(1, 100, 100), (100, 1, 100), (100, 100, 1)] {
        let result = inspect(
            &mut reader(D::Integer, "123"),
            selected(),
            Recognition::Selected,
            &mut LexicalBudget {
                maximum_literal: per,
                maximum_total: total,
                bytes: 0,
            },
            &mut Work::new(steps),
        )
        .await;
        assert!(matches!(result, Err(ValueError::Bytes | ValueError::Steps)));
    }
    let mut budget = LexicalBudget {
        maximum_literal: 10,
        maximum_total: 2,
        bytes: 0,
    };
    inspect(
        &mut reader(D::Integer, "01"),
        selected(),
        Recognition::Selected,
        &mut budget,
        &mut Work::new(100),
    )
    .await
    .unwrap();
    assert!(matches!(
        inspect(
            &mut reader(D::Integer, "1"),
            selected(),
            Recognition::Selected,
            &mut budget,
            &mut Work::new(100)
        )
        .await,
        Err(ValueError::Bytes)
    ));
}
#[tokio::test]
async fn unselected_datatypes_never_silently_acquire_numeric_meaning() {
    let mut r = reader(D::Integer, "flargh");
    r.late_error = true;
    let result = inspect(
        &mut r,
        LiteralRuleSelection::default(),
        Recognition::Selected,
        &mut LexicalBudget {
            maximum_literal: 0,
            maximum_total: 0,
            bytes: 0,
        },
        &mut Work::new(100),
    )
    .await
    .unwrap();
    assert_eq!(result, None);
    assert_eq!(r.offset, 0);
}

#[test]
fn interpreter_capacity_failures_are_not_ill_typed_evidence() {
    for error in [
        RdfSelectedValueError::Xsd(rdf_reasoning::XsdInterpretationError::Numeric(
            rdf_reasoning::NumericLexicalError::RepresentationOverflow,
        )),
        RdfSelectedValueError::XmlLiteral(RdfXmlLiteralError::TooDeep),
    ] {
        assert!(matches!(
            value_error::<io::Error>(error),
            ValueError::Interpretation(_)
        ));
    }
}

#[tokio::test]
async fn selected_floating_values_keep_signed_zero_and_width_identities() {
    async fn value(datatype: D, lexical: &str) -> Option<RdfSelectedValue> {
        inspect(
            &mut reader(datatype, lexical),
            LiteralRuleSelection::new(&[Sd::Xsd(Xd::Float), Sd::Xsd(Xd::Double)]),
            Recognition::Selected,
            &mut LexicalBudget {
                maximum_literal: 100,
                maximum_total: 100,
                bytes: 0,
            },
            &mut Work::new(100),
        )
        .await
        .unwrap()
    }
    assert_eq!(
        value(D::Float, "-0").await,
        Some(Sd::Xsd(Xd::Float).interpret("-0.0").unwrap())
    );
    assert_ne!(value(D::Float, "0").await, value(D::Float, "-0").await);
    assert_ne!(value(D::Float, "1").await, value(D::Double, "1").await);
    assert_eq!(value(D::Double, "NaN").await, value(D::Double, "NaN").await);
    assert_eq!(value(D::Integer, "1").await, None);
}

#[tokio::test]
async fn selected_xml_literal_values_compare_by_dom_identity() {
    const XML: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";
    async fn value(
        lexical: &str,
        selection: LiteralRuleSelection,
    ) -> Result<Option<RdfSelectedValue>, ValueError<io::Error>> {
        inspect(
            &mut iri_reader(XML, lexical),
            selection,
            Recognition::Selected,
            &mut LexicalBudget {
                maximum_literal: 100,
                maximum_total: 1000,
                bytes: 0,
            },
            &mut Work::new(100),
        )
        .await
    }
    let xml = LiteralRuleSelection::new(&[Sd::Xsd(Xd::Integer), Sd::XmlLiteral]);
    let a = value("<a b='1' c=\"2\"/>", xml).await.unwrap();
    assert!(a.is_some());
    assert_eq!(a, value("<a c='2' b='1'></a>", xml).await.unwrap());
    assert_ne!(a, value("<a b='1'/>", xml).await.unwrap());
    // rdfs-entailment-test001: "<" is ill-typed, not a resource refusal.
    assert!(matches!(
        value("<", xml).await,
        Err(ValueError::Lexical(RdfSelectedValueError::XmlLiteral(
            RdfXmlLiteralError::InvalidLexical
        )))
    ));
    let deep = format!("{}{}", "<a>".repeat(70), "</a>".repeat(70));
    let mut budget = LexicalBudget {
        maximum_literal: 1000,
        maximum_total: 1000,
        bytes: 0,
    };
    assert!(matches!(
        inspect(
            &mut iri_reader(XML, &deep),
            xml,
            Recognition::Selected,
            &mut budget,
            &mut Work::new(1000)
        )
        .await,
        Err(ValueError::Interpretation(
            RdfSelectedValueError::XmlLiteral(RdfXmlLiteralError::TooDeep)
        ))
    ));
    // Unselected, the same literal has no value operation and stays opaque.
    assert_eq!(
        value("<", LiteralRuleSelection::new(&[Sd::Xsd(Xd::Integer)]))
            .await
            .unwrap(),
        None
    );
}
