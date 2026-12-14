//! The engine's shared foundation preserves numeric identity across OWL policy.
//! This boundary test does not enable datatype-map or OWL rule execution.

use rdf_reasoning::{OwlNumericDatatype as D, OwlNumericValue as V};

#[test]
fn shared_standard_values_retain_owl_membership_policy_and_checked_transport() {
    for value in [
        D::UnsignedByte.parse_lexical("+0255").unwrap(),
        V::from_float(-0.0),
        V::from_double(f64::NAN),
    ] {
        let standard = value.standard_value();
        let restored = V::from_standard(standard.clone());
        assert_eq!(restored, value);
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            serde_json::to_string(standard).unwrap()
        );
        let bytes = postcard::to_allocvec(standard).unwrap();
        assert_eq!(postcard::from_bytes::<V>(&bytes).unwrap(), value);
    }
    let integer = D::UnsignedByte.parse_lexical("+0255").unwrap();
    assert!(integer.is_member_of(D::Real));
    assert!(integer.is_member_of(D::Rational));
    assert!(!V::from_float(1.0).is_member_of(D::Real));
    assert_ne!(V::from_float(-0.0), V::from_float(0.0));
    assert!(D::UnsignedByte.parse_lexical("256").is_err());
    assert!(D::Rational.parse_lexical("1").is_err());
}
