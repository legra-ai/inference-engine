use rdf_structural_model::{BaseDirection, Literal, LiteralFacets};
use std::fmt::{self, Write};

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// A literal in canonical N-Triples.
pub(crate) struct LiteralText<'a>(pub &'a Literal);
impl fmt::Display for LiteralText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.lexical().chars() {
            match character {
                '"' => f.write_str("\\\"")?,
                '\\' => f.write_str("\\\\")?,
                '\n' => f.write_str("\\n")?,
                '\r' => f.write_str("\\r")?,
                '\t' => f.write_str("\\t")?,
                '\u{8}' => f.write_str("\\b")?,
                '\u{C}' => f.write_str("\\f")?,
                '\0'..='\u{1F}' | '\u{7F}' => write!(f, "\\u{:04X}", u32::from(character))?,
                other => f.write_char(other)?,
            }
        }
        f.write_char('"')?;
        let metadata = self.0.metadata();
        match (metadata.facets(), metadata.datatype().as_str()) {
            (LiteralFacets::Language(language), _) => {
                write!(f, "@{}", language.as_str().to_ascii_lowercase())
            }
            (
                LiteralFacets::Directional {
                    language,
                    direction,
                },
                _,
            ) => {
                let direction = match direction {
                    BaseDirection::Ltr => "ltr",
                    BaseDirection::Rtl => "rtl",
                };
                write!(
                    f,
                    "@{}--{direction}",
                    language.as_str().to_ascii_lowercase()
                )
            }
            (LiteralFacets::None, XSD_STRING) => Ok(()),
            (LiteralFacets::None, datatype) => write!(f, "^^<{datatype}>"),
        }
    }
}
