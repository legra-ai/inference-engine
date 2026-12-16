use super::NumericConfigurationError;
use xsd_datatypes::XsdNumericDatatype as D;

/// A finite set of explicitly selected native numeric value operations.
///
/// Integer, decimal, float and double are implemented. Selecting a datatype adds
/// its prescribed lexical-to-value mapping and value space to the datatype map;
/// encountering its IRI in a graph never selects it. Duplicates are idempotent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumericDatatypeSelection {
    // bounded: one flag per implemented datatype, indexed by `Self::IMPLEMENTED`.
    selected: [bool; 4],
}
impl NumericDatatypeSelection {
    const IMPLEMENTED: [D; 4] = [D::Integer, D::Decimal, D::Float, D::Double];

    /// Select implemented operations; any other numeric datatype is refused.
    ///
    /// # Errors
    /// Returns the first datatype without a native value operation.
    pub fn try_new(datatypes: &[D]) -> Result<Self, NumericConfigurationError> {
        let mut selected = [false; 4];
        for datatype in datatypes {
            let index = Self::index(*datatype)
                .ok_or(NumericConfigurationError::UnsupportedDatatype(*datatype))?;
            selected[index] = true;
        }
        Ok(Self { selected })
    }
    /// Whether this datatype's prescribed value mapping is selected.
    pub fn contains(self, datatype: D) -> bool {
        Self::index(datatype).is_some_and(|index| self.selected[index])
    }
    fn index(datatype: D) -> Option<usize> {
        Self::IMPLEMENTED.iter().position(|d| *d == datatype)
    }
}
