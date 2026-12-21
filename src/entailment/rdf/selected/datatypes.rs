use rdf_reasoning::{
    Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype, RdfSelectedValue,
};

/// The datatypes that contain the value of one literal.
///
/// It is the answer for every datatype map at once: under a map that has the
/// literal's own datatype, the literal is in each datatype of the map that is also
/// here. A dictionary can keep it, so that a literal is interpreted once however
/// often it occurs; see [`ReasoningStore::type_literals`].
///
/// [`ReasoningStore::type_literals`]: crate::reasoning::ReasoningStore::type_literals
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiteralDatatypes {
    datatypes: RdfMappedDatatypeSet,
    certain: bool,
}
impl LiteralDatatypes {
    /// Interpret a lexical form under the literal's own datatype. A form longer than
    /// `maximum_bytes` is not interpreted, and then nothing is certain.
    #[must_use]
    pub fn of(datatype: RdfMappedDatatype, lexical: &str, maximum_bytes: usize) -> Self {
        let value = match datatype {
            RdfMappedDatatype::Default(own) if own.validate_lexical(lexical).is_err() => {
                return Self::NONE;
            }
            RdfMappedDatatype::Default(Rdf12Datatype::String) => {
                Self::value(lexical, maximum_bytes, RdfSelectedValue::interpret_string)
            }
            // Text in a language is in no other datatype.
            RdfMappedDatatype::Default(_) => {
                return Self {
                    datatypes: [datatype].into_iter().collect(),
                    certain: true,
                };
            }
            RdfMappedDatatype::Selected(own) => {
                Self::value(lexical, maximum_bytes, |lexical| own.interpret(lexical))
            }
        };
        match value {
            Some(value) => Self {
                datatypes: RdfMappedDatatypeSet::with_defaults(RdfSelectedDatatype::ALL)
                    .iter()
                    .filter(|other| value.is_member_of_mapped(*other))
                    .collect(),
                certain: true,
            },
            // Any text without forbidden characters is a string, whatever its length.
            None if datatype == RdfMappedDatatype::Default(Rdf12Datatype::String) => Self {
                datatypes: [datatype].into_iter().collect(),
                certain: false,
            },
            None => Self::NONE,
        }
    }
    const NONE: Self = Self {
        datatypes: RdfMappedDatatypeSet::EMPTY,
        certain: false,
    };
    fn value<E>(
        lexical: &str,
        maximum_bytes: usize,
        interpret: impl FnOnce(&str) -> Result<RdfSelectedValue, E>,
    ) -> Option<RdfSelectedValue> {
        (lexical.len() <= maximum_bytes)
            .then(|| interpret(lexical).ok())
            .flatten()
    }

    /// Datatypes that are known to contain the value.
    #[must_use]
    pub const fn datatypes(self) -> RdfMappedDatatypeSet {
        self.datatypes
    }
    /// Whether the literal has a value, and [`Self::datatypes`] are all of its
    /// datatypes. Otherwise it is ill-typed or was not interpreted.
    #[must_use]
    pub const fn is_certain(self) -> bool {
        self.certain
    }
}
