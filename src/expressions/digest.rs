//! The hash functions of SPARQL 1.2, section 17.4.7.
use super::{function::Digest, term_value::Make};
use md5::Md5;
use rdf_structural_model::Term;
use sha1::Sha1;
use sha2::{Digest as Algorithm, Sha256, Sha384, Sha512};
use std::fmt::Write;

impl Digest {
    /// The digits of the hash of a text.
    pub(super) fn of(self, text: &str) -> Term {
        match self {
            Self::Md5 => Self::digits::<Md5>(text),
            Self::Sha1 => Self::digits::<Sha1>(text),
            Self::Sha256 => Self::digits::<Sha256>(text),
            Self::Sha384 => Self::digits::<Sha384>(text),
            Self::Sha512 => Self::digits::<Sha512>(text),
        }
    }
    fn digits<A: Algorithm>(text: &str) -> Term {
        let hash = A::digest(text.as_bytes());
        let mut digits = String::with_capacity(hash.len() * 2);
        for byte in &hash {
            // A `String` takes everything.
            let _ = write!(digits, "{byte:02x}");
        }
        Make::text(digits)
    }
}
